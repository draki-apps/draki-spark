use super::*;

#[test]
fn missing_partial_and_corrupt_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = BrowserSourceStore::new(dir.path());
    assert!(store.list().iter().all(|card| card.enabled));
    assert!(!dir.path().join(FILE_NAME).exists());

    std::fs::write(dir.path().join(FILE_NAME), r#"{"edge":false,"extra":1}"#).unwrap();
    let store = BrowserSourceStore::new(dir.path());
    let cards = store.list();
    assert!(cards.iter().any(|card| card.id == "edge" && !card.enabled));
    assert!(cards.iter().any(|card| card.id == "chrome" && card.enabled));
    assert_eq!(
        cards
            .iter()
            .map(|card| card.id.as_str())
            .collect::<Vec<_>>(),
        [
            "chrome", "arc", "brave", "edge", "vivaldi", "safari", "firefox"
        ]
    );

    for corrupt in [b"{".as_slice(), b"[]".as_slice(), br#"{"chrome":"no"}"#] {
        std::fs::write(dir.path().join(FILE_NAME), corrupt).unwrap();
        let store = BrowserSourceStore::new(dir.path());
        assert!(
            store.list().iter().all(|card| card.enabled),
            "corrupt payload should fall back to all enabled: {corrupt:?}"
        );
    }
}

#[test]
fn set_enabled_round_trips_and_rejects_unknown_ids() {
    let dir = tempfile::tempdir().unwrap();
    let store = BrowserSourceStore::new(dir.path());
    let err = store.set_enabled("opera", false).unwrap_err();
    assert!(err.to_string().contains("unknown browser source"));
    assert!(!dir.path().join(FILE_NAME).exists());

    let updated = store.set_enabled("  SaFaRi ", false).unwrap();
    assert!(
        updated
            .iter()
            .any(|card| card.id == "safari" && !card.enabled)
    );
    assert!(
        updated
            .iter()
            .any(|card| card.id == "firefox" && card.enabled)
    );
    let reloaded = BrowserSourceStore::new(dir.path());
    assert!(!reloaded.snapshot().allows("safari"));
    assert!(reloaded.snapshot().allows("chrome"));
    assert_eq!(store.set_enabled("safari", false).unwrap(), store.list());
}

#[test]
fn failed_write_keeps_the_previous_switches() {
    let dir = tempfile::tempdir().unwrap();
    let store = BrowserSourceStore::new(dir.path());
    std::fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
    let err = store.set_enabled("chrome", false).unwrap_err();
    assert!(!err.to_string().is_empty());
    assert!(store.list().iter().all(|card| card.enabled));
    assert_eq!(store.snapshot().generation, 0);
}

#[test]
fn listeners_fire_only_after_a_real_change() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(BrowserSourceStore::new(dir.path()));
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&hits);
    store.subscribe(Arc::new(move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    store.set_enabled("chrome", true).unwrap();
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    store.set_enabled("chrome", false).unwrap();
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(store.snapshot().generation, 1);
}
