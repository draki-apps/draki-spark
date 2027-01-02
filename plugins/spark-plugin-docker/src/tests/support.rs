use spark_plugin_guest::{ActiveContext, ExecRequest, ExecResponse, HostApi, QueryInput};

use crate::model::ContainerRow;

pub(crate) struct ScriptedHost {
    pub os: String,
    pub canceled: bool,
    pub calls: std::cell::RefCell<Vec<ExecRequest>>,
    pub version_ok: &'static [&'static str],
    pub cli_installed: &'static [&'static str],
    pub listing: Result<(i32, &'static str, &'static str), String>,
    pub mutation_ok: bool,
    pub mutation_stderr: &'static str,
    pub spawn: std::cell::RefCell<Vec<ExecRequest>>,
    pub available: &'static [&'static str],
    pub now_ms: std::cell::Cell<u64>,
    pub kv: std::cell::RefCell<std::collections::HashMap<String, String>>,
}

impl ScriptedHost {
    pub(crate) fn docker() -> Self {
        Self {
            os: "macos".to_owned(),
            canceled: false,
            calls: std::cell::RefCell::new(Vec::new()),
            version_ok: &["docker"],
            cli_installed: &[],
            listing: Ok((0, "", "")),
            mutation_ok: true,
            mutation_stderr: "",
            spawn: std::cell::RefCell::new(Vec::new()),
            available: &[],
            now_ms: std::cell::Cell::new(1_000),
            kv: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }
}

impl HostApi for ScriptedHost {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn now_unix_ms(&self) -> u64 {
        self.now_ms.get()
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        self.kv.borrow().get(key).cloned()
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        self.kv
            .borrow_mut()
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
            config_dir: String::new(),
            cache_dir: String::new(),
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        self.calls.borrow_mut().push(req.clone());
        if req.program == "cmd"
            && req.args.len() == 3
            && req.args[0] == "/C"
            && req.args[1] == "where"
        {
            let ok = self.available.contains(&req.args[2].as_str());
            return Ok(ExecResponse {
                exit_code: if ok { 0 } else { 1 },
                stdout: Vec::new(),
                stderr: Vec::new(),
            });
        }
        if req.args.first().is_some_and(|arg| arg == "version") {
            let ok = self.version_ok.contains(&req.program.as_str());
            return Ok(ExecResponse {
                exit_code: if ok { 0 } else { 1 },
                stdout: Vec::new(),
                stderr: Vec::new(),
            });
        }
        if req.args.first().is_some_and(|arg| arg == "--version") {
            let ok = self.version_ok.contains(&req.program.as_str())
                || self.cli_installed.contains(&req.program.as_str())
                || self.available.contains(&req.program.as_str());
            return Ok(ExecResponse {
                exit_code: if ok { 0 } else { 1 },
                stdout: Vec::new(),
                stderr: Vec::new(),
            });
        }
        if req
            .args
            .first()
            .is_some_and(|arg| arg == "ps" || arg == "images")
        {
            return match &self.listing {
                Ok((code, stdout, stderr)) => Ok(ExecResponse {
                    exit_code: *code,
                    stdout: stdout.as_bytes().to_vec(),
                    stderr: stderr.as_bytes().to_vec(),
                }),
                Err(err) => Err(err.clone()),
            };
        }
        Ok(ExecResponse {
            exit_code: if self.mutation_ok { 0 } else { 1 },
            stdout: Vec::new(),
            stderr: self.mutation_stderr.as_bytes().to_vec(),
        })
    }

    fn spawn_detached(&self, req: &ExecRequest) -> Result<(), String> {
        self.spawn.borrow_mut().push(req.clone());
        Ok(())
    }
}

pub(crate) fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

pub(crate) fn container(
    id: &str,
    name: &str,
    image: &str,
    state: &str,
    status: &str,
    ports: &str,
) -> ContainerRow {
    ContainerRow {
        id: id.to_owned(),
        name: name.to_owned(),
        image: image.to_owned(),
        state: state.to_owned(),
        status: status.to_owned(),
        ports: ports.to_owned(),
    }
}

pub(crate) fn input(trigger: Option<&str>, terms: &str, raw: &str) -> QueryInput {
    QueryInput {
        raw_query: raw.to_owned(),
        trigger: trigger.map(str::to_owned),
        terms: terms.to_owned(),
        limit: 20,
    }
}

pub(crate) const CONTAINERS: &str = "\
ffffdeadbeef\tbatch\tpython:3.12\texited\tExited (1) 4 days ago\t\n\
cccccccccccc\tpg\tpostgres:16\tpaused\tUp 10 minutes (Paused)\t0.0.0.0:5432->5432/tcp\n\
aaaaaaaaaaaa\tweb\tnginx:1.27\trunning\tUp 3 hours\t0.0.0.0:8080->80/tcp, :::8080->80/tcp, 0.0.0.0:8443->443/tcp, 80/tcp\n\
dddddddddddd\tretry\tredis:7\trestarting\tRestarting (1) 2 seconds ago\t\n";

pub(crate) const IMAGES: &str = "\
sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\talpine\t3.19\t7.6MB\t2 weeks ago\n\
sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\t<none>\t<none>\t1.1MB\t3 days ago\n\
sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\tmyapp\t<none>\t142MB\t1 hour ago\n\
sha256:cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc\tghcr.io/acme/api\tv1.2.3\t88MB\t5 days ago\n";
