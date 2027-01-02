//! Zero-syscall in-memory full-duplex stream transport fallback for CDP tests when running inside
//! network-denied OS sandboxes (`TcpListener::bind("127.0.0.1:0")` -> `PermissionDenied`).

use std::collections::{HashMap, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::http::http_get_over_stream;

struct PipeState {
    buf: VecDeque<u8>,
    closed: bool,
}

struct HalfPipe {
    state: Mutex<PipeState>,
    cv: Condvar,
}

impl HalfPipe {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(PipeState {
                buf: VecDeque::new(),
                closed: false,
            }),
            cv: Condvar::new(),
        })
    }

    fn write_bytes(&self, data: &[u8]) -> std::io::Result<usize> {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if g.closed {
            return Err(std::io::Error::new(ErrorKind::BrokenPipe, "closed"));
        }
        g.buf.extend(data);
        self.cv.notify_all();
        Ok(data.len())
    }

    fn close_write(&self) {
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        g.closed = true;
        self.cv.notify_all();
    }

    fn read_bytes(&self, dst: &mut [u8], timeout: Option<Duration>) -> std::io::Result<usize> {
        if dst.is_empty() {
            return Ok(0);
        }
        let deadline = timeout.map(|d| Instant::now() + d);
        let mut g = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if !g.buf.is_empty() {
                let n = dst.len().min(g.buf.len());
                for slot in dst.iter_mut().take(n) {
                    *slot = g.buf.pop_front().unwrap_or(0);
                }
                return Ok(n);
            }
            if g.closed {
                return Ok(0);
            }
            if let Some(dl) = deadline {
                let Some(rem) = dl.checked_duration_since(Instant::now()) else {
                    return Err(std::io::Error::new(ErrorKind::TimedOut, "read timed out"));
                };
                if rem.is_zero() {
                    return Err(std::io::Error::new(ErrorKind::TimedOut, "read timed out"));
                }
                let (next_g, res) = self
                    .cv
                    .wait_timeout(g, rem)
                    .unwrap_or_else(|e| e.into_inner());
                g = next_g;
                if res.timed_out() && g.buf.is_empty() && !g.closed {
                    return Err(std::io::Error::new(ErrorKind::TimedOut, "read timed out"));
                }
            } else {
                g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner());
            }
        }
    }
}

pub(super) struct MemStream {
    rx: Arc<HalfPipe>,
    tx: Arc<HalfPipe>,
    read_timeout: Option<Duration>,
}

impl MemStream {
    fn pair() -> (Self, Self) {
        let a_to_b = HalfPipe::new();
        let b_to_a = HalfPipe::new();
        (
            Self {
                rx: Arc::clone(&b_to_a),
                tx: Arc::clone(&a_to_b),
                read_timeout: None,
            },
            Self {
                rx: a_to_b,
                tx: b_to_a,
                read_timeout: None,
            },
        )
    }

    pub(super) fn set_read_timeout(&mut self, timeout: Option<Duration>) -> std::io::Result<()> {
        self.read_timeout = timeout;
        Ok(())
    }

    pub(super) fn shutdown_write(&self) {
        self.tx.close_write();
    }
}

impl Drop for MemStream {
    fn drop(&mut self) {
        self.tx.close_write();
    }
}

impl Read for MemStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.rx.read_bytes(buf, self.read_timeout)
    }
}

impl Write for MemStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.tx.write_bytes(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn mem_registry() -> &'static Mutex<HashMap<u16, SyncSender<MemStream>>> {
    static REG: OnceLock<Mutex<HashMap<u16, SyncSender<MemStream>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) struct MemListener {
    pub(super) port: u16,
    rx: Receiver<MemStream>,
}

impl MemListener {
    pub(super) fn bind() -> Self {
        static NEXT: AtomicU16 = AtomicU16::new(45_000);
        let port = NEXT.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = sync_channel(16);
        mem_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(port, tx);
        Self { port, rx }
    }

    pub(super) fn accept(&self) -> Option<MemStream> {
        self.rx.recv().ok()
    }
}

impl Drop for MemListener {
    fn drop(&mut self) {
        mem_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.port);
    }
}

pub(super) fn try_mem_loopback_fallback(
    port: u16,
    path: &str,
    deadline: Instant,
) -> Option<Option<String>> {
    let sender = mem_registry()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&port)
        .cloned()?;
    let (mut client, server) = MemStream::pair();
    if sender.try_send(server).is_err() {
        return Some(None);
    }
    let body = http_get_over_stream(
        &mut client,
        port,
        path,
        deadline,
        |_, _| Ok(()),
        |s, d| s.set_read_timeout(Some(d)),
    );
    Some(body)
}
