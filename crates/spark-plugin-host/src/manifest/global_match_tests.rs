use std::path::{Path, PathBuf};

use crate::manifest::discover_plugins;

use super::{CompiledGlobalMatch, GlobalMatchManifest, MatchEnv, PreparedQuery};

fn env<'a>(files: &'a [PathBuf], browser: bool) -> MatchEnv<'a> {
    MatchEnv {
        active_dir: None,
        selected_files: files,
        browser,
        window: false,
    }
}

fn jwt() -> GlobalMatchManifest {
    GlobalMatchManifest {
        prefixes: vec!["eyJ".into(), "-----BEGIN".into()],
        keywords: vec!["jwt".into(), "cert".into(), "x509".into(), "证书".into()],
        require_context: vec!["selection".into()],
        extensions: vec!["pem".into(), "crt".into(), "cer".into(), "der".into()],
        ..GlobalMatchManifest::default()
    }
}

fn archive() -> GlobalMatchManifest {
    GlobalMatchManifest {
        keywords: vec!["zip".into(), "unzip".into(), "压缩".into()],
        require_context: vec!["selection".into()],
        ..GlobalMatchManifest::default()
    }
}

#[test]
fn empty_and_short_queries_never_wake() {
    let bookmarks = GlobalMatchManifest {
        min_chars: 2,
        ..GlobalMatchManifest::default()
    };
    let blank = env(&[], false);
    assert!(!bookmarks.matches("", &blank));
    assert!(!bookmarks.matches("   ", &blank));
    assert!(!bookmarks.matches("a", &blank));
    assert!(bookmarks.matches("ab", &blank));
    assert!(!jwt().matches("", &blank));
}

#[test]
fn require_context_strictly_gates_selection_and_extensions() {
    let matcher = jwt();
    let blank = env(&[], false);
    let header = ["ey", "JhbGci"].concat();
    let pem = vec![PathBuf::from("/tmp/id.PEM")];
    let txt = vec![PathBuf::from("/tmp/notes.txt")];

    assert!(!matcher.matches(&header, &blank));
    assert!(!matcher.matches("decode this jwt", &blank));
    assert!(!matcher.matches("decode this jwt", &env(&txt, false)));

    assert!(!matcher.matches("safari", &env(&pem, false)));
    assert!(!matcher.matches("x", &env(&pem, false)));
    assert!(matcher.matches(&header, &env(&pem, false)));
    assert!(matcher.matches("-----begin certificate", &env(&pem, false)));
    assert!(matcher.matches("decode this jwt", &env(&pem, false)));
    assert!(matcher.matches("校验证书", &env(&pem, false)));
}

#[test]
fn archive_and_browser_require_both_context_and_keyword() {
    let matcher = archive();
    let blank = env(&[], false);
    let file = vec![PathBuf::from("/tmp/report.bin")];
    assert!(!matcher.matches("unzip", &blank));
    assert!(matcher.matches("unzip", &env(&file, false)));
    assert!(matcher.matches("请压缩", &env(&file, false)));
    assert!(!matcher.matches("safari", &env(&file, false)));
    assert!(!matcher.matches("spark nomatch xyzzy!", &env(&file, false)));
    assert!(!matcher.matches("", &env(&file, false)));

    let vault = GlobalMatchManifest {
        prefixes: vec!["otpauth://".into()],
        exact_keywords: vec!["otp".into(), "totp".into(), "pw".into()],
        require_context: vec!["browser".into()],
        ..GlobalMatchManifest::default()
    };
    assert!(!vault.matches("otp", &env(&[], false)));
    assert!(vault.matches("otp", &env(&[], true)));
    assert!(vault.matches("pw", &env(&[], true)));
    assert!(!vault.matches("pwd", &env(&[], true)));
    assert!(!vault.matches("safari", &env(&[], true)));
    assert!(!vault.matches("OTP please", &env(&[], true)));

    let context_only = GlobalMatchManifest {
        require_context: vec!["directory".into(), "window".into()],
        ..GlobalMatchManifest::default()
    };
    let active_env = MatchEnv {
        active_dir: Some(Path::new("/tmp")),
        selected_files: &[],
        browser: false,
        window: true,
    };
    assert!(context_only.matches("any", &active_env));
    assert!(!context_only.matches("any", &blank));
}

#[test]
fn active_browser_and_selection_do_not_wake_heavy_plugins_on_unrelated_keystrokes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let records = discover_plugins(&[root]);
    let files = vec![
        PathBuf::from("/tmp/doc.pdf"),
        PathBuf::from("/tmp/photo.png"),
        PathBuf::from("/tmp/cert.pem"),
        PathBuf::from("/tmp/archive.zip"),
    ];
    let rich_env = MatchEnv {
        active_dir: Some(Path::new("/tmp")),
        selected_files: &files,
        browser: true,
        window: true,
    };
    let gated = [
        "bitwarden",
        "totp-vault",
        "archive-compress",
        "hash-tools",
        "image-tools",
        "pdf-tools",
        "ocr-qr",
        "jwt-cert",
    ];
    for query in ["s", "safari", "spark nomatch xyzzy!", "pwd", "pwsh", "pwc"] {
        let prepared = PreparedQuery::new(query, rich_env.selected_files);
        let awake: Vec<_> = records
            .iter()
            .filter(|record| record.manifest.global)
            .filter(|record| {
                record
                    .manifest
                    .global_match
                    .as_ref()
                    .is_some_and(|matcher| {
                        let direct = matcher.matches(query, &rich_env);
                        let compiled = CompiledGlobalMatch::compile(matcher)
                            .matches_prepared(&prepared, &rich_env);
                        assert_eq!(direct, compiled, "compiled mismatch on `{query}`");
                        direct
                    })
            })
            .map(|record| record.manifest.id.as_str())
            .collect();
        assert!(
            awake.iter().all(|id| !gated.contains(id)),
            "query `{query}` unexpectedly woke {awake:?}"
        );
    }
}

#[test]
fn exact_keywords_hex_and_word_boundaries_hold() {
    let matcher = GlobalMatchManifest {
        exact_keywords: vec!["top".into(), "cpu".into(), "进程".into()],
        keywords: vec!["port".into(), "dark".into(), "wi-fi".into(), "左半".into()],
        hex_lengths: vec![32, 40, 64, 128],
        base64_min_len: Some(16),
        ..GlobalMatchManifest::default()
    };
    let compiled = CompiledGlobalMatch::compile(&matcher);
    let blank = env(&[], false);
    let cases = [
        ("CPU", true),
        ("进程", true),
        ("desktop", false),
        ("top cpu", false),
        ("port 3000", true),
        ("portrait", false),
        ("dark mode", true),
        ("darkmode", false),
        ("toggle wi-fi now", true),
        ("窗口左半", true),
        ("sha256", false),
        ("   top   ", true),
        ("QQ===", false),
        ("QQ=", false),
    ];
    for (input, expected) in cases {
        let prepared = PreparedQuery::new(input, blank.selected_files);
        assert_eq!(matcher.matches(input, &blank), expected, "{input}");
        assert_eq!(
            compiled.matches_prepared(&prepared, &blank),
            expected,
            "compiled `{input}`"
        );
    }
    let hex32 = "aB".repeat(16);
    let hex_spaced = format!("{} {}", "ab".repeat(8), "cd".repeat(8));
    let b64 = "QQ==".repeat(4);
    for hit in [hex32.as_str(), hex_spaced.as_str(), b64.as_str()] {
        let prepared = PreparedQuery::new(hit, blank.selected_files);
        assert!(matcher.matches(hit, &blank), "{hit}");
        assert!(compiled.matches_prepared(&prepared, &blank), "{hit}");
    }
}

#[test]
fn compiled_matcher_handles_unknown_context_dot_extensions_and_unicode_whitespace() {
    let unknown_ctx = GlobalMatchManifest {
        require_context: vec!["bluetooth".into()],
        ..GlobalMatchManifest::default()
    };
    let files = vec![PathBuf::from("/tmp/cert.PEM")];
    let rich = MatchEnv {
        active_dir: Some(Path::new("/tmp")),
        selected_files: &files,
        browser: true,
        window: true,
    };
    let q = PreparedQuery::new("anything", rich.selected_files);
    assert!(!unknown_ctx.matches("anything", &rich));
    assert!(!CompiledGlobalMatch::compile(&unknown_ctx).matches_prepared(&q, &rich));

    let dot_ext = GlobalMatchManifest {
        exact_keywords: vec!["scan qr".into()],
        require_context: vec![" SELECTION ".into()],
        extensions: vec![".pem".into(), "  ".into()],
        ..GlobalMatchManifest::default()
    };
    let multi_space = "  SCAN\t\nQR  ";
    let q_scan = PreparedQuery::new(multi_space, rich.selected_files);
    assert!(dot_ext.matches(multi_space, &rich));
    assert!(CompiledGlobalMatch::compile(&dot_ext).matches_prepared(&q_scan, &rich));
}
