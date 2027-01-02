use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput};

#[derive(Debug)]
pub(crate) struct MockHost {
    pub config: Option<Vec<u8>>,
    pub canceled: bool,
    pub exec_ok: bool,
    pub stdout_override: Option<String>,
    pub fail_exec: Option<String>,
    pub os: String,
    pub now_ms: AtomicU64,
    pub kv: Mutex<HashMap<String, String>>,
    pub reads: Mutex<Vec<String>>,
    pub commands: Mutex<Vec<ExecRequest>>,
    pub spawned: Mutex<Vec<ExecRequest>>,
}

impl Default for MockHost {
    fn default() -> Self {
        Self {
            config: None,
            canceled: false,
            exec_ok: false,
            stdout_override: None,
            fail_exec: None,
            os: "linux".to_owned(),
            now_ms: AtomicU64::new(1_000),
            kv: Mutex::new(HashMap::new()),
            reads: Mutex::new(Vec::new()),
            commands: Mutex::new(Vec::new()),
            spawned: Mutex::new(Vec::new()),
        }
    }
}

impl MockHost {
    pub(crate) fn with_config(text: &str) -> Self {
        Self {
            config: Some(text.as_bytes().to_vec()),
            ..Self::default()
        }
    }
}

impl HostApi for MockHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn now_unix_ms(&self) -> u64 {
        self.now_ms.load(Ordering::Relaxed)
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.lock().expect("kv").get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv
            .lock()
            .expect("kv")
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/workspace/dev/.config/spark".to_owned(),
            cache_dir: "/workspace/dev/.cache/spark".to_owned(),
            home_dir: Some("/workspace/dev".to_owned()),
            desktop_dir: None,
        })
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.reads.lock().expect("reads").push(path.to_owned());
        self.config
            .clone()
            .ok_or_else(|| format!("unreadable kubeconfig: {path}"))
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.commands.lock().expect("commands").push(req.clone());
        if let Some(err) = &self.fail_exec {
            return Err(err.clone());
        }
        if req.program != "kubectl" {
            return Err(format!("command not found: {}", req.program));
        }
        if self.exec_ok {
            let stdout = self
                .stdout_override
                .as_deref()
                .unwrap_or("ok\n")
                .as_bytes()
                .to_vec();
            return Ok(ExecResponse {
                exit_code: 0,
                stdout,
                stderr: Vec::new(),
            });
        }
        Ok(ExecResponse {
            exit_code: 1,
            stdout: Vec::new(),
            stderr: b"connection refused".to_vec(),
        })
    }

    fn spawn_detached(&self, req: &ExecRequest) -> Result<(), String> {
        self.spawned.lock().expect("spawned").push(req.clone());
        Ok(())
    }
}

pub(crate) fn query(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: format!("k8s {terms}").trim().to_owned(),
        trigger: Some("k8s".to_owned()),
        terms: terms.to_owned(),
        limit: 20,
    }
}
