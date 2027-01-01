use std::sync::Mutex;

use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput};

#[derive(Debug)]
pub(crate) struct MockHost {
    pub config: Option<Vec<u8>>,
    pub canceled: bool,
    pub exec_ok: bool,
    pub fail_exec: Option<String>,
    pub os: String,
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
            fail_exec: None,
            os: "linux".to_owned(),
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
            config_dir: "/Users/dev/.config/spark".to_owned(),
            cache_dir: "/Users/dev/.cache/spark".to_owned(),
            home_dir: Some("/Users/dev".to_owned()),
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
            return Ok(ExecResponse {
                exit_code: 0,
                stdout: b"ok\n".to_vec(),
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
