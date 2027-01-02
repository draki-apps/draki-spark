use super::*;

#[test]
fn missing_partial_bom_oversized_and_corrupt_files() {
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

    // UTF-8 BOM-prefixed config written by Windows editors must parse cleanly.
    let mut with_bom = UTF8_BOM.to_vec();
    with_bom.extend_from_slice(br#"{"firefox":false}"#);
    std::fs::write(dir.path().join(FILE_NAME), &with_bom).unwrap();
    let bom_store = BrowserSourceStore::new(dir.path());
    assert!(!bom_store.snapshot().allows("firefox"));
    assert!(!bom_store.snapshot().allows("  FiReFoX "));
    assert!(bom_store.snapshot().allows("Chrome"));
    assert!(!bom_store.snapshot().allows("unknown"));

    // Oversized file (> MAX_CONFIG_BYTES) falls back without unbound allocation.
    let oversized = vec![b' '; MAX_CONFIG_BYTES + 128];
    std::fs::write(dir.path().join(FILE_NAME), &oversized).unwrap();
    assert!(
        BrowserSourceStore::new(dir.path())
            .list()
            .iter()
            .all(|card| card.enabled)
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
fn set_enabled_round_trips_serializes_cards_and_rejects_unknown_ids() {
    let dir = tempfile::tempdir().unwrap();
    let store = BrowserSourceStore::new(dir.path());
    let err = store.set_enabled("opera-浏览器🚀", false).unwrap_err();
    assert!(err.to_string().contains("unknown browser source"));
    assert!(store.set_enabled("   ", true).is_err());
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

    let json = serde_json::to_string(&updated).unwrap();
    let round_trip: Vec<BrowserSourceCard> = serde_json::from_str(&json).unwrap();
    assert_eq!(round_trip, updated);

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
