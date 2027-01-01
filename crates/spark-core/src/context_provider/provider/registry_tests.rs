use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::super::paths::make_context;
use super::super::support::{app_ref, finder_app};
use super::{ActiveContext, ContextProvider, ContextProviderRegistry, FrontmostAppRef};

struct FixedProvider {
    ident: &'static str,
    bundle: &'static str,
    available: bool,
}

impl ContextProvider for FixedProvider {
    fn id(&self) -> &'static str {
        self.ident
    }

    fn matches(&self, app: &FrontmostAppRef) -> bool {
        app.bundle_id.as_deref() == Some(self.bundle)
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        self.available
            .then(|| make_context(self.ident, app, Some(PathBuf::from("/tmp")), Vec::new()))
    }
}

struct SlowProvider {
    entered: Arc<AtomicBool>,
    finished: Arc<AtomicBool>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

struct ReleaseOnDrop(Option<std::sync::mpsc::Sender<()>>);

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

impl ContextProvider for SlowProvider {
    fn id(&self) -> &'static str {
        "slow"
    }

    fn matches(&self, _app: &FrontmostAppRef) -> bool {
        true
    }

    fn probe(&self, app: &FrontmostAppRef) -> Option<ActiveContext> {
        self.entered.store(true, Ordering::SeqCst);
        let _ = self
            .release
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .recv();
        self.finished.store(true, Ordering::SeqCst);
        Some(make_context(
            self.id(),
            app,
            Some(PathBuf::from("/tmp")),
            Vec::new(),
        ))
    }
}

#[test]
fn matches_bundle_ids_exe_paths_and_fallback_names() {
    let registry = ContextProviderRegistry::with_defaults();
    let cases = [
        (Some("com.apple.finder"), None, Some("finder")),
        (None, Some("Finder"), Some("finder")),
        (Some(""), Some("finder"), Some("finder")),
        (Some("org.gnome.Nautilus"), None, Some("finder")),
        (Some("org.gnome.Nautilus.desktop"), None, Some("finder")),
        (Some("/usr/bin/nautilus"), None, Some("finder")),
        (Some(r"C:\Windows\explorer.exe"), None, Some("finder")),
        (None, Some("File Explorer"), Some("finder")),
        (None, Some("Files"), Some("finder")),
        (Some("com.mitchellh.ghostty"), None, Some("terminal")),
        (None, Some("Ghostty"), Some("terminal")),
        (
            Some("com.googlecode.iterm2"),
            Some("iTerm2"),
            Some("terminal"),
        ),
        (Some("com.apple.Terminal"), None, Some("terminal")),
        (None, Some("Terminal"), Some("terminal")),
        (Some("dev.warp.Warp-Stable"), None, Some("terminal")),
        (Some("dev.warp.Warp"), None, Some("terminal")),
        (Some("com.github.wez.wezterm"), None, Some("terminal")),
        (Some("org.alacritty"), None, Some("terminal")),
        (Some("net.kovidgoyal.kitty"), None, Some("terminal")),
        (None, Some("kitty"), Some("terminal")),
        (Some("org.gnome.Console"), None, Some("terminal")),
        (Some("/usr/bin/kgx"), None, Some("terminal")),
        (Some("app.devsuite.Ptyxis"), None, Some("terminal")),
        (Some("org.gnome.Ptyxis"), None, Some("terminal")),
        (Some("/usr/bin/ptyxis"), None, Some("terminal")),
        (
            Some(
                r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.21\WindowsTerminal.exe",
            ),
            None,
            Some("terminal"),
        ),
        (
            Some(r"C:\Program Files\PowerShell\7\pwsh.exe"),
            None,
            Some("terminal"),
        ),
        (Some(r"C:\Windows\System32\cmd.exe"), None, Some("terminal")),
        (Some("org.tabby"), None, Some("terminal")),
        (Some("co.zeit.hyper"), None, Some("terminal")),
        (Some("com.microsoft.VSCode"), None, Some("editor")),
        (
            Some(r"C:\Program Files\Microsoft VS Code\Code.exe"),
            None,
            Some("editor"),
        ),
        (Some("com.microsoft.VSCodeInsiders"), None, Some("editor")),
        (None, Some("Code"), Some("editor")),
        (Some("com.todesktop.230313mzl4w4u92"), None, Some("editor")),
        (None, Some("Cursor"), Some("editor")),
        (Some("dev.zed.Zed"), None, Some("editor")),
        (None, Some("Zed"), Some("editor")),
        (Some("com.exafunction.windsurf"), None, Some("editor")),
        (Some("com.sublimetext.4"), None, Some("editor")),
        (Some("com.apple.dt.Xcode"), None, Some("editor")),
        (Some("com.jetbrains.intellij"), None, Some("editor")),
        (Some("com.cocoatech.PathFinder"), None, Some("file-manager")),
        (None, Some("Path Finder"), Some("file-manager")),
        (
            Some("com.binarynights.ForkLift-3"),
            None,
            Some("file-manager"),
        ),
        (
            Some("com.binarynights.ForkLift"),
            None,
            Some("file-manager"),
        ),
        (Some("com.aone.qspace"), None, Some("file-manager")),
        (Some("com.aone.qspacepro"), None, Some("file-manager")),
        (Some("com.eltima.cmd1"), None, Some("file-manager")),
        (Some("com.apple.Safari"), Some("Safari"), None),
        (Some("com.apple.Notes"), Some("Notes"), None),
        (None, Some("Safari"), None),
        (None, Some("Notes"), None),
        (Some("com.apple.Safari"), Some("Finder"), None),
        (Some("com.jetbrains"), None, None),
    ];
    for (bundle, name, expected) in cases {
        let app = app_ref(bundle, name);
        assert_eq!(
            registry.matching_provider_id(&app),
            expected,
            "bundle={bundle:?} name={name:?}"
        );
    }
}

#[test]
fn registry_registration_priority_and_override() {
    let defaults = ContextProviderRegistry::with_defaults();
    let ids: Vec<_> = defaults
        .providers
        .iter()
        .map(|provider| provider.id())
        .collect();
    assert_eq!(ids, vec!["finder", "terminal", "editor", "file-manager"]);

    let mut registry = ContextProviderRegistry::default();
    registry.register(Arc::new(FixedProvider {
        ident: "low",
        bundle: "com.example.custom",
        available: true,
    }));
    registry.register(Arc::new(FixedProvider {
        ident: "high",
        bundle: "com.example.custom",
        available: true,
    }));
    let custom = app_ref(Some("com.example.custom"), Some("Custom"));
    assert_eq!(registry.matching_provider_id(&custom), Some("high"));
    assert_eq!(registry.probe(&custom).unwrap().provider_id, "high");

    registry.register(Arc::new(FixedProvider {
        ident: "blocker",
        bundle: "com.example.custom",
        available: false,
    }));
    assert_eq!(registry.matching_provider_id(&custom), Some("blocker"));
    assert!(registry.probe(&custom).is_none());

    let mut registry = ContextProviderRegistry::with_defaults();
    registry.register(Arc::new(FixedProvider {
        ident: "plugin-finder",
        bundle: "com.apple.finder",
        available: true,
    }));
    assert_eq!(
        registry.matching_provider_id(&finder_app()),
        Some("plugin-finder")
    );
    assert_eq!(
        registry.probe(&finder_app()).unwrap().provider_id,
        "plugin-finder"
    );
    assert_eq!(
        registry.matching_provider_id(&app_ref(Some("com.mitchellh.ghostty"), None)),
        Some("terminal")
    );
    assert!(
        registry
            .matching_provider_id(&app_ref(Some("com.apple.Safari"), None))
            .is_none()
    );
}

#[tokio::test]
async fn probe_async_returns_before_a_slow_provider_finishes() {
    let entered = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let _unblock = ReleaseOnDrop(Some(release_tx));
    let registry = Arc::new({
        let mut registry = ContextProviderRegistry::default();
        registry.register(Arc::new(SlowProvider {
            entered: Arc::clone(&entered),
            finished: Arc::clone(&finished),
            release: Mutex::new(release_rx),
        }));
        registry
    });
    let probe = tokio::spawn({
        let registry = Arc::clone(&registry);
        async move {
            registry
                .probe_async(finder_app(), Duration::from_millis(200))
                .await
        }
    });
    let started = tokio::time::timeout(Duration::from_secs(2), async {
        while !entered.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(started.is_ok(), "slow provider did not start");
    assert!(
        !finished.load(Ordering::SeqCst),
        "slow provider finished before it was released"
    );
    let result = tokio::time::timeout(Duration::from_secs(2), probe)
        .await
        .expect("probe_async hung past the slow provider")
        .expect("probe task panicked");
    assert!(result.is_none());
    assert!(!finished.load(Ordering::SeqCst));
    drop(_unblock);
    let released = tokio::time::timeout(Duration::from_secs(2), async {
        while !finished.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
    })
    .await;
    assert!(released.is_ok(), "slow provider did not exit after release");

    let fast = Arc::new({
        let mut registry = ContextProviderRegistry::default();
        registry.register(Arc::new(FixedProvider {
            ident: "fast",
            bundle: "com.apple.finder",
            available: true,
        }));
        registry
    });
    let result = fast
        .probe_async(finder_app(), Duration::from_secs(2))
        .await
        .expect("fast probe");
    assert_eq!(result.provider_id, "fast");
    assert_eq!(result.active_dir.as_deref(), Some(Path::new("/tmp")));
}
