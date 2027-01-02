use std::path::PathBuf;

use super::{PermissionError, PermissionGuard, PluginPermissions};

fn allow(domains: &[&str]) -> PermissionGuard {
    PermissionGuard::new(domains.iter().copied())
}

#[test]
fn allows_exact_and_wildcard_https_domains() {
    let exact = allow(&["api.github.com"]);
    assert!(
        exact
            .check_http_url("https://api.github.com/search/repositories?q=rust")
            .is_ok()
    );
    assert!(
        exact
            .check_http_url("https://API.GitHub.com./search")
            .is_ok()
    );
    assert!(matches!(
        exact.check_http_url("https://evil.com/"),
        Err(PermissionError::DomainDenied { .. })
    ));
    assert!(
        exact
            .check_http_url("https://api.github.com.evil.com/")
            .is_err()
    );
    assert!(exact.check_http_url("https://notgithub.com/").is_err());

    let wild = allow(&["*.github.com"]);
    assert!(wild.check_http_url("https://api.github.com/x").is_ok());
    assert!(wild.check_http_url("https://github.com/x").is_ok());
    assert!(wild.check_http_url("https://foo.api.github.com/x").is_ok());
    assert!(
        wild.check_http_url("https://github.com.evil.com/x")
            .is_err()
    );

    let star = allow(&["*"]);
    assert!(star.check_http_url("https://api.github.com/x").is_ok());
    assert!(matches!(
        star.check_http_url("https://1.1.1.1/"),
        Err(PermissionError::DomainDenied { .. })
    ));
    assert!(matches!(
        star.check_http_url("https://localhost/"),
        Err(PermissionError::SsrfBlocked { .. })
    ));
    assert!(matches!(
        star.check_http_url("https://metadata.google.internal/computeMetadata/v1/"),
        Err(PermissionError::SsrfBlocked { .. })
    ));
}

#[test]
fn rejects_dangerous_schemes_plain_remote_http_and_userinfo() {
    let guard = allow(&["api.github.com", "127.0.0.1"]);
    for url in [
        "http://api.github.com/x",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/plain,hi",
        "ftp://api.github.com/x",
    ] {
        assert!(
            matches!(
                guard.check_http_url(url),
                Err(PermissionError::SchemeDenied { .. })
            ),
            "{url} -> {:?}",
            guard.check_http_url(url)
        );
    }
    for url in [
        "not a url",
        "",
        "https://user:pass@api.github.com/x",
        "https://api.github.com@169.254.169.254/",
        "https://api.github.com/\nnewline",
    ] {
        assert!(
            matches!(guard.check_http_url(url), Err(PermissionError::InvalidUrl)),
            "{url} -> {:?}",
            guard.check_http_url(url)
        );
    }
}

#[test]
fn blocks_ssrf_and_cloud_metadata_targets_even_when_allowlisted() {
    let guard = allow(&[
        "*",
        "api.github.com",
        "0.0.0.0",
        "10.1.2.3",
        "172.16.5.5",
        "192.168.1.9",
        "169.254.169.254",
        "metadata.google.internal",
        "metadata.goog",
        "metadata",
        "instance-data.ec2.internal",
        "::",
        "fc00::1",
        "fd00:ec2::254",
        "fe80::1",
    ]);
    for url in [
        "https://127.0.0.1/",
        "https://127.0.0.2/",
        "https://localhost/",
        "https://foo.localhost/a",
        "https://0.0.0.0/",
        "https://10.1.2.3/",
        "https://172.16.5.5/x",
        "https://192.168.1.9/",
        "https://169.254.169.254/latest/meta-data",
        "https://metadata.google.internal/computeMetadata/v1/",
        "https://sub.metadata.google.internal/",
        "https://metadata.goog/",
        "https://metadata/",
        "https://instance-data.ec2.internal/",
        "https://[::1]/",
        "https://[::]/",
        "https://[fc00::1]/",
        "https://[fd00:ec2::254]/",
        "https://[fd12:3456::1]/",
        "https://[fe80::1]/",
        "https://[::ffff:127.0.0.1]/",
        "https://[::ffff:10.0.0.1]/",
        "https://[::ffff:169.254.169.254]/",
        "https://[::7f00:1]/",
        "https://[::a00:1]/",
        "https://[::a9fe:a9fe]/",
        "https://2130706433/",
        "https://0x7f000001/",
        "https://0177.0.0.1/",
    ] {
        assert!(
            matches!(
                guard.check_http_url(url),
                Err(PermissionError::SsrfBlocked { .. })
            ),
            "{url} -> {:?}",
            guard.check_http_url(url)
        );
    }
    for host in [
        "100.64.0.1",
        "100.100.100.200",
        "100.127.255.254",
        "224.0.0.1",
        "239.255.255.250",
        "255.255.255.255",
        "[ff00::1]",
        "[ff02::1]",
        "[64:ff9b::127.0.0.1]",
        "[64:ff9b::1.1.1.1]",
        "[64:ff9b:1::1]",
    ] {
        let url = format!("{}://{host}/", "https");
        assert!(
            matches!(
                guard.check_http_url(&url),
                Err(PermissionError::SsrfBlocked { .. })
            ),
            "{url} -> {:?}",
            guard.check_http_url(&url)
        );
    }
    assert!(!super::is_blocked_ip("1.1.1.1".parse().unwrap()));
    assert!(!super::is_blocked_ip("100.63.255.255".parse().unwrap()));
    assert!(!super::is_blocked_ip("100.128.0.1".parse().unwrap()));
    assert!(super::is_blocked_ip("100.64.0.1".parse().unwrap()));
    assert!(super::is_blocked_ip("224.0.0.251".parse().unwrap()));
    assert!(super::is_blocked_ip("255.255.255.255".parse().unwrap()));
    assert!(super::is_blocked_ip("ff02::fb".parse().unwrap()));
    assert!(super::is_blocked_ip("64:ff9b::808:808".parse().unwrap()));
    assert!(super::is_blocked_ip("::ffff:100.64.1.1".parse().unwrap()));
}

#[test]
fn empty_allowlist_denies_public_https() {
    let guard = allow(&[]);
    assert!(matches!(
        guard.check_http_url("https://example.com/"),
        Err(PermissionError::DomainDenied { .. })
    ));
    let public_ip = allow(&["1.1.1.1"]);
    assert!(
        public_ip
            .check_http_url("https://1.1.1.1/dns-query")
            .is_ok()
    );
    assert!(public_ip.check_http_url("https://1.0.0.1/").is_err());
}

#[test]
fn explicit_manifest_loopback_allows_canonical_localhost_only() {
    let guard = PermissionGuard::from_manifest(&PluginPermissions {
        capabilities: vec!["http".to_string()],
        allowed_domains: vec![
            "127.0.0.1".to_string(),
            "localhost".to_string(),
            "::1".to_string(),
            "api.github.com".to_string(),
        ],
        ..PluginPermissions::default()
    });
    assert!(guard.check_http_url("http://127.0.0.1:8080/v1").is_ok());
    assert!(guard.check_http_url("https://127.0.0.1:8443/v1").is_ok());
    assert!(guard.check_http_url("http://localhost:11434/api").is_ok());
    assert!(guard.check_http_url("https://localhost:8443/api").is_ok());
    assert!(guard.check_http_url("http://[::1]:3000/health").is_ok());

    // Remote hosts still strictly require HTTPS; obscure/unlisted loopback and private LAN fail.
    assert!(matches!(
        guard.check_http_url("http://api.github.com/"),
        Err(PermissionError::SchemeDenied { .. })
    ));
    for blocked in [
        "http://2130706433:8080/",
        "http://0x7f000001:8080/",
        "http://0177.0.0.1:8080/",
        "http://[::ffff:127.0.0.1]:8080/",
        "https://127.0.0.2/",
        "https://foo.localhost/",
        "http://10.0.0.1/",
        "http://169.254.169.254/",
    ] {
        assert!(guard.check_http_url(blocked).is_err(), "{blocked}");
    }

    let unlisted = allow(&["api.github.com"]);
    assert!(matches!(
        unlisted.check_http_url("http://127.0.0.1/"),
        Err(PermissionError::SchemeDenied { .. })
    ));
    assert!(matches!(
        unlisted.check_http_url("https://127.0.0.1/"),
        Err(PermissionError::SsrfBlocked { .. })
    ));
}

#[test]
fn manifest_without_http_is_default_deny() {
    let guard = PermissionGuard::from_manifest(&PluginPermissions::default());
    assert!(matches!(
        guard.require_capability("fs:read"),
        Err(PermissionError::CapabilityDenied { capability }) if capability == "fs:read"
    ));
    assert!(matches!(
        guard.check_http_url("https://example.com/"),
        Err(PermissionError::CapabilityDenied { capability }) if capability == "http"
    ));
    assert!(matches!(
        guard.check_http_url("file:///etc/passwd"),
        Err(PermissionError::SchemeDenied { .. })
    ));
}

#[test]
fn domains_imply_http_and_explicit_caps_gate_fs_and_exec() {
    let guard = PermissionGuard::from_manifest(&PluginPermissions {
        capabilities: vec!["FS:read".to_string(), "exec".to_string()],
        allowed_domains: vec!["api.github.com".to_string()],
        allowed_commands: vec!["docker".to_string()],
        allowed_paths: vec!["$ACTIVE_CONTEXT".to_string()],
        ..PluginPermissions::default()
    });
    assert!(guard.require_capability("fs:read").is_ok());
    assert!(guard.require_capability("exec").is_ok());
    assert!(guard.require_capability("http").is_ok());
    assert!(guard.check_http_url("https://api.github.com/repos").is_ok());
    assert_eq!(guard.exec_policy().allowed_commands, vec!["docker"]);
}

#[test]
fn fs_scope_honors_allowed_paths_and_active_context() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("note.txt");
    std::fs::write(&file, b"hi").unwrap();
    let config = root.path().join("config");
    let cache = root.path().join("cache");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(&cache).unwrap();
    let selected = root.path().join("picked.txt");
    std::fs::write(&selected, b"pick").unwrap();
    let guard = PermissionGuard::from_manifest(&PluginPermissions {
        capabilities: vec!["fs:read".to_string()],
        allowed_paths: vec![
            root.path().display().to_string(),
            "$ACTIVE_CONTEXT".to_string(),
        ],
        ..PluginPermissions::default()
    });
    let scope = guard.build_fs_scope(
        Some(root.path()),
        std::slice::from_ref(&selected),
        &config,
        &cache,
    );
    let stat = spark_cap_fs::fs_stat(&scope, &file).unwrap();
    assert!(stat.is_file);
    assert_eq!(stat.size, 2);
    let outside = tempfile::tempdir().unwrap();
    let foreign = outside.path().join("secret.txt");
    std::fs::write(&foreign, b"no").unwrap();
    assert!(spark_cap_fs::fs_stat(&scope, &foreign).is_err());
    assert_eq!(scope.active_files, vec![PathBuf::from(&selected)]);
    assert_eq!(scope.config_dir, config);
    assert_eq!(scope.cache_dir, cache);
}
