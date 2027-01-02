use std::sync::{Arc, Mutex};

use anyhow::anyhow;

use super::super::client::run_with_client_and_record;
use super::super::dav::DavTransport;
use super::super::endpoint::Endpoint;
use super::super::http::{DavCall, DavResponse, enforce_transport_security};
use super::super::*;
use crate::notes::NotesStore;

#[derive(Clone, Debug)]
struct RecordedDavCall {
    method: String,
    if_match: Option<String>,
}

struct InMemoryDavServer {
    calls: Mutex<Vec<RecordedDavCall>>,
    blob: Mutex<Option<(Vec<u8>, String)>>,
    next_flap: Mutex<Option<(&'static str, &'static str)>>,
    emit_weak_etag: Mutex<bool>,
}

impl InMemoryDavServer {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: Mutex::new(Vec::new()),
            blob: Mutex::new(None),
            next_flap: Mutex::new(None),
            emit_weak_etag: Mutex::new(false),
        })
    }

    fn fail_next(&self, method: &'static str, msg: &'static str) {
        *self.next_flap.lock().unwrap() = Some((method, msg));
    }

    fn delete_remote_blob(&self) {
        *self.blob.lock().unwrap() = None;
    }

    fn set_weak_etag_mode(&self, weak: bool) {
        *self.emit_weak_etag.lock().unwrap() = weak;
    }

    fn calls(&self) -> Vec<RecordedDavCall> {
        self.calls.lock().unwrap().clone()
    }
}

struct ArcTransport(Arc<InMemoryDavServer>);

impl DavTransport for ArcTransport {
    fn send(&self, endpoint: &Endpoint, call: DavCall<'_>) -> anyhow::Result<DavResponse> {
        enforce_transport_security(call.url, endpoint.allow_insecure_http)?;
        let method = call.method.as_str().to_owned();
        let if_match = call
            .extra_headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("if-match"))
            .map(|(_, v)| (*v).to_owned());
        self.0.calls.lock().unwrap().push(RecordedDavCall {
            method: method.clone(),
            if_match: if_match.clone(),
        });

        let maybe_flap = {
            let mut guard = self.0.next_flap.lock().unwrap();
            if guard.is_some_and(|(m, _)| m == method) {
                guard.take()
            } else {
                None
            }
        };
        if let Some((_, msg)) = maybe_flap {
            return Err(anyhow!("{msg}"));
        }

        match method.as_str() {
            "MKCOL" => Ok(DavResponse {
                status: 201,
                etag: None,
                body: Vec::new(),
            }),
            "PUT" => {
                let mut guard = self.0.blob.lock().unwrap();
                match (guard.as_ref(), if_match.as_deref()) {
                    (Some((_, cur_etag)), Some(tag)) if tag != cur_etag => {
                        return Ok(DavResponse {
                            status: 412,
                            etag: None,
                            body: Vec::new(),
                        });
                    }
                    // RFC 9110 §13.1.1: If-Match against a non-existent resource MUST fail with 412.
                    (None, Some(_)) => {
                        return Ok(DavResponse {
                            status: 412,
                            etag: None,
                            body: Vec::new(),
                        });
                    }
                    _ => {}
                }
                let seq = self.0.calls.lock().unwrap().len();
                let weak = *self.0.emit_weak_etag.lock().unwrap();
                let etag = if weak {
                    format!("W/\"weak-{seq}\"")
                } else {
                    format!("\"etag-{seq}\"")
                };
                *guard = Some((call.body.unwrap_or_default(), etag.clone()));
                Ok(DavResponse {
                    status: 200,
                    etag: Some(etag),
                    body: Vec::new(),
                })
            }
            "GET" => {
                let guard = self.0.blob.lock().unwrap();
                match guard.as_ref() {
                    Some((bytes, etag)) => Ok(DavResponse {
                        status: 200,
                        etag: Some(etag.clone()),
                        body: bytes.clone(),
                    }),
                    None => Ok(DavResponse {
                        status: 404,
                        etag: None,
                        body: Vec::new(),
                    }),
                }
            }
            _ => Ok(DavResponse {
                status: 405,
                etag: None,
                body: Vec::new(),
            }),
        }
    }
}

fn mock_config() -> WebDavConfig {
    WebDavConfig {
        enabled: true,
        server_url: "https://dav.example.test/dav/".to_string(),
        username: "tester".to_string(),
        password: "secret".to_string(),
        remote_path: "spark/spark-config.json".to_string(),
        ..WebDavConfig::default()
    }
}

fn mock_client(cfg: &WebDavConfig, srv: &Arc<InMemoryDavServer>) -> WebDavClient {
    WebDavClient::with_transport(cfg.clone(), Box::new(ArcTransport(Arc::clone(srv))))
}

#[test]
fn mock_transport_412_retry_flap_preserves_merged_notes_and_converges_after_backoff() {
    let srv = InMemoryDavServer::new();
    let dev_a = tempfile::tempdir().unwrap();
    let dev_b = tempfile::tempdir().unwrap();
    let sec_a = MemoryWebDavSecretStore::new();
    let sec_b = MemoryWebDavSecretStore::new();

    mock_config()
        .save_with_secrets(dev_a.path(), &sec_a)
        .unwrap();
    mock_config()
        .save_with_secrets(dev_b.path(), &sec_b)
        .unwrap();

    let notes_a = NotesStore::new(dev_a.path());
    notes_a.save_note("plan.md", "# Plan\nv1\n").unwrap();
    let pushed_v1 = run_with_client_and_record(
        dev_a.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dev_a.path(), &sec_a), &srv),
        WebDavClient::push_config,
    )
    .unwrap();
    let etag_v1 = pushed_v1.etag.unwrap();

    run_with_client_and_record(
        dev_b.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dev_b.path(), &sec_b), &srv),
        WebDavClient::pull_config,
    )
    .unwrap();

    notes_a.save_note("plan.md", "# Plan\nA-v2\n").unwrap();
    let etag_v2 = run_with_client_and_record(
        dev_a.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dev_a.path(), &sec_a), &srv),
        WebDavClient::push_config,
    )
    .unwrap()
    .etag
    .unwrap();
    assert_ne!(etag_v1, etag_v2);

    let notes_b = NotesStore::new(dev_b.path());
    notes_b.save_note("plan.md", "# Plan\nB-v2\n").unwrap();

    let mut coord = AutoSyncCoordinator::new(WebDavConfig::load_with_secrets(dev_b.path(), &sec_b));
    coord.mark_dirty_at(10_000);
    assert!(coord.should_push(25_000));

    struct FlapSecondPut(Arc<InMemoryDavServer>, std::sync::atomic::AtomicUsize);
    impl DavTransport for FlapSecondPut {
        fn send(&self, endpoint: &Endpoint, call: DavCall<'_>) -> anyhow::Result<DavResponse> {
            if call.method.as_str() == "PUT"
                && self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1
            {
                return Err(anyhow!("Timed out while uploading the config snapshot"));
            }
            ArcTransport(Arc::clone(&self.0)).send(endpoint, call)
        }
    }
    let flapping_client = WebDavClient::with_transport(
        WebDavConfig::load_with_secrets(dev_b.path(), &sec_b),
        Box::new(FlapSecondPut(
            Arc::clone(&srv),
            std::sync::atomic::AtomicUsize::new(0),
        )),
    );
    let err = run_with_client_and_record(dev_b.path(), &flapping_client, WebDavClient::push_config)
        .unwrap_err();
    assert!(err.to_string().contains("Timed out"), "{err}");
    coord.record_sync_failed(25_000);
    assert_eq!(coord.consecutive_failures(), 1);
    assert_eq!(coord.next_retry_after_ms(), Some(55_000));
    assert!(!coord.should_push(54_999));
    assert!(coord.should_push(55_000));

    // Merged local notes & conflict copy survived the retry-PUT flap, and state tracks etag_v2.
    assert_eq!(
        notes_b.get_note("plan.md").unwrap().content,
        "# Plan\nB-v2\n"
    );
    assert_eq!(notes_b.note_counts(), (1, 1));
    assert_eq!(
        WebDavConfig::load_with_secrets(dev_b.path(), &sec_b)
            .last_etag
            .as_deref(),
        Some(etag_v2.as_str())
    );

    let retry_outcome = run_with_client_and_record(
        dev_b.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dev_b.path(), &sec_b), &srv),
        WebDavClient::push_config,
    )
    .unwrap();
    coord.record_push_succeeded(55_000);
    assert_eq!(coord.consecutive_failures(), 0);
    assert_eq!(retry_outcome.note_count, 2);
    assert_eq!(notes_b.note_counts(), (1, 1));
}

#[test]
fn mock_transport_recovers_from_412_then_404_deleted_remote_and_omits_weak_etags_in_if_match() {
    let srv = InMemoryDavServer::new();
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemoryWebDavSecretStore::new();
    std::fs::write(dir.path().join("hotkey.json"), "{\"v\":1}\n").unwrap();
    mock_config()
        .save_with_secrets(dir.path(), &secrets)
        .unwrap();

    let first = run_with_client_and_record(
        dir.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dir.path(), &secrets), &srv),
        WebDavClient::push_config,
    )
    .unwrap();
    assert!(first.etag.is_some());
    srv.delete_remote_blob();

    let recreated = run_with_client_and_record(
        dir.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dir.path(), &secrets), &srv),
        WebDavClient::push_config,
    )
    .unwrap();
    assert!(recreated.etag.is_some());

    srv.set_weak_etag_mode(true);
    let weak_out = run_with_client_and_record(
        dir.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dir.path(), &secrets), &srv),
        WebDavClient::push_config,
    )
    .unwrap();
    assert!(weak_out.etag.as_deref().unwrap().starts_with("W/"));

    let _ = run_with_client_and_record(
        dir.path(),
        &mock_client(&WebDavConfig::load_with_secrets(dir.path(), &secrets), &srv),
        WebDavClient::push_config,
    )
    .unwrap();
    let last_put = srv
        .calls()
        .into_iter()
        .rfind(|c| c.method == "PUT")
        .expect("PUT recorded");
    assert_eq!(
        last_put.if_match, None,
        "RFC 9110 §13.1.1 forbids weak ETags in If-Match"
    );

    srv.fail_next("MKCOL", "connection reset by peer");
    assert!(
        mock_client(&WebDavConfig::load_with_secrets(dir.path(), &secrets), &srv)
            .push_config(dir.path())
            .is_err()
    );
}
