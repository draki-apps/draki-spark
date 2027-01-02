use super::super::protocol::LineFramer;
use super::super::*;

#[test]
fn url_guard_enforces_remote_https_allows_loopback_ollama_and_blocks_metadata_ssrf() {
    for provider in AiProviderKind::ALL {
        if provider.allows_loopback_http() {
            continue;
        }
        let parsed = validate_base_url(provider, provider.default_base_url())
            .expect("default remote https URL must pass");
        assert_eq!(parsed.scheme(), "https");
    }

    for local_url in [
        "http://localhost:11434",
        "http://127.0.0.1:11434",
        "http://[::1]:11434",
    ] {
        assert!(validate_base_url(AiProviderKind::Ollama, local_url).is_ok());
        assert!(validate_base_url(AiProviderKind::OpenAiCompatible, local_url).is_ok());
    }

    for (provider, url_str, expected_reason) in [
        (
            AiProviderKind::OpenAi,
            "http://api.openai.com/v1",
            "only allowed for localhost",
        ),
        (
            AiProviderKind::OpenAi,
            "http://127.0.0.1:8080/v1",
            "requires https://",
        ),
        (
            AiProviderKind::Anthropic,
            "http://localhost:8080/v1",
            "requires https://",
        ),
        (
            AiProviderKind::Gemini,
            "http://[::1]:8080/v1beta",
            "requires https://",
        ),
        (
            AiProviderKind::OpenRouter,
            "http://openrouter.ai/api/v1",
            "only allowed for localhost",
        ),
        (
            AiProviderKind::Ollama,
            "http://192.168.1.50:11434",
            "only allowed for localhost",
        ),
        (
            AiProviderKind::OpenAiCompatible,
            "http://10.0.0.8:8000/v1",
            "only allowed for localhost",
        ),
    ] {
        let err = validate_base_url(provider, url_str).expect_err(url_str);
        assert!(
            matches!(err, AiError::UnsafeUrl { ref reason } if reason.contains(expected_reason)),
            "expected `{expected_reason}` for {url_str}, got {err:?}"
        );
    }

    for (ssrf_url, expected_reason) in [
        ("http://169.254.169.254/latest/meta-data/", "blocked"),
        ("https://169.254.169.254/latest/meta-data/", "blocked"),
        ("http://2852039166/latest/meta-data/", "blocked"),
        ("http://0xa9fea9fe/latest/meta-data/", "blocked"),
        ("https://169.254.170.2/v2/credentials", "blocked"),
        ("https://[::ffff:169.254.169.254]/v1", "blocked"),
        ("https://[fe80::1]:8443/v1", "blocked"),
        ("https://[fd00:ec2::254]/latest/meta-data", "blocked"),
        ("https://100.100.100.200/latest/meta-data", "blocked"),
        (
            "https://metadata.google.internal/computeMetadata/v1",
            "blocked",
        ),
        ("https://0.0.0.0:443/v1", "blocked"),
        ("https://[::]:443/v1", "blocked"),
        ("https://user:sk-secret@api.openai.com/v1", "credentials"),
        ("https://api.openai.com/v1/../admin", "'..'"),
        (
            "https://api.openai.com/v1?api_key=leak",
            "query string or fragment",
        ),
        ("file:///etc/passwd", "scheme `file` is not permitted"),
    ] {
        for provider in [AiProviderKind::OpenAi, AiProviderKind::Ollama] {
            let err = validate_base_url(provider, ssrf_url).expect_err(ssrf_url);
            assert!(
                matches!(err, AiError::UnsafeUrl { ref reason } if reason.contains(expected_reason)),
                "expected `{expected_reason}` for {ssrf_url}, got {err:?}"
            );
        }
    }
}

#[test]
fn ai_json_never_serializes_secrets_and_secret_store_namespaces_by_provider() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = InMemorySecretStore::new();

    for provider in AiProviderKind::ALL {
        let key_val = format!("secret-token-for-{}", provider.as_str());
        set_provider_api_key(&store, provider, &key_val).expect("set secret");
        assert!(has_provider_api_key(&store, provider).expect("has secret"));
        assert!(store.contains_slot_key(&format!("dev.draki.spark.ai:{}", provider.as_str())));
        assert_eq!(
            get_provider_api_key(&store, provider)
                .expect("get secret")
                .as_deref(),
            Some(key_val.as_str())
        );
    }

    let debug_repr = format!("{store:?}");
    assert!(!debug_repr.contains("secret-token-for-openai"));
    assert_eq!(mask_api_key("   "), "");
    assert_eq!(mask_api_key("12345678"), "••••••••");
    assert_eq!(mask_api_key("123456789"), "1234••••6789");
    assert_eq!(mask_api_key("密钥123456789"), "密钥12••••6789");
    assert!(set_provider_api_key(&store, AiProviderKind::OpenAi, "   ").is_err());
    assert!(set_provider_api_key(&store, AiProviderKind::OpenAi, "sk-bad\nkey").is_err());

    let raw_with_leaked_field = r#"{
        "provider": "anthropic",
        "base_url": "https://api.anthropic.com/v1",
        "model": "claude-sonnet-4-20250514",
        "temperature": 0.4,
        "max_tokens": 1024,
        "api_key": "sk-ant-MUST-NEVER-SURVIVE",
        "custom_commands": [
            {
                "id": "changelog",
                "name": "Draft Changelog",
                "keyword": "changelog",
                "system_prompt": "Write release notes.",
                "user_prompt_template": "Commits:\n{input}"
            }
        ]
    }"#;
    std::fs::write(dir.path().join(AI_CONFIG_FILE), raw_with_leaked_field).expect("seed ai.json");

    let loaded = AiConfig::load_or_default(dir.path());
    assert_eq!(loaded.provider, AiProviderKind::Anthropic);
    assert_eq!(loaded.custom_commands.len(), 1);
    loaded.save(dir.path()).expect("re-save ai.json");

    let persisted = std::fs::read_to_string(dir.path().join(AI_CONFIG_FILE)).expect("read ai.json");
    assert!(!persisted.contains("sk-ant-MUST-NEVER-SURVIVE"));
    assert!(!persisted.contains("api_key"));

    // Failed save of invalid config must leave previously persisted valid ai.json untouched.
    let mut invalid = loaded.clone();
    invalid.base_url = "http://api.anthropic.com/v1".to_string();
    assert!(invalid.save(dir.path()).is_err());
    assert_eq!(AiConfig::load_or_default(dir.path()), loaded);

    clear_provider_api_key(&store, AiProviderKind::Anthropic).expect("clear anthropic");
    assert!(!has_provider_api_key(&store, AiProviderKind::Anthropic).expect("deleted"));
    assert!(has_provider_api_key(&store, AiProviderKind::OpenAi).expect("openai intact"));
}

#[test]
fn model_validation_and_stream_line_framer_boundaries_reject_malformed_inputs() {
    let openai_base = validate_base_url(AiProviderKind::OpenAi, "https://api.openai.com/v1")
        .expect("valid openai base");
    for bad_model in [
        "",
        "   ",
        "../admin",
        "gpt-4o?key=leak",
        "gpt-4o#frag",
        "bad\\model",
        "bad\nmodel",
    ] {
        let err = resolve_endpoint_url(AiProviderKind::OpenAi, &openai_base, bad_model)
            .expect_err(bad_model);
        assert!(matches!(err, AiError::InvalidModel { .. }), "got {err:?}");
    }
    let gemini_base = validate_base_url(
        AiProviderKind::Gemini,
        "https://generativelanguage.googleapis.com/v1beta",
    )
    .expect("valid gemini base");
    for bad_gemini in ["models/", "models/sub/evil", "gemini-2.5-flash:inject"] {
        let err = resolve_endpoint_url(AiProviderKind::Gemini, &gemini_base, bad_gemini)
            .expect_err(bad_gemini);
        assert!(matches!(err, AiError::InvalidModel { .. }), "got {err:?}");
    }

    let mut framer = LineFramer::default();
    let utf8_err = framer
        .push_chunk(AiProviderKind::OpenAi, &[0xFF, 0xFE, b'\n'])
        .expect_err("invalid utf8 line");
    assert!(matches!(utf8_err, AiError::Protocol { ref message, .. } if message.contains("UTF-8")));

    let mut overflow_framer = LineFramer::default();
    let huge = vec![b'a'; 1024 * 1024 + 1];
    let overflow_err = overflow_framer
        .push_chunk(AiProviderKind::OpenAi, &huge)
        .expect_err("1 MiB line overflow");
    assert!(
        matches!(overflow_err, AiError::Protocol { ref message, .. } if message.contains("exceeded"))
    );
}

#[test]
fn all_five_preset_commands_and_custom_commands_build_prompts_without_stale_clipboard_leak() {
    let samples = [
        (
            AiPresetCommand::Fix,
            "fix",
            "Fix Grammar",
            "their going too fast",
        ),
        (
            AiPresetCommand::Summarize,
            "summarize",
            "Summarize",
            "Q4 architecture memo body",
        ),
        (
            AiPresetCommand::Explain,
            "explain",
            "Explain Code",
            "tokio::select! { biased; ... }",
        ),
        (
            AiPresetCommand::Translate,
            "translate",
            "Translate",
            "零拷贝流式解析",
        ),
        (
            AiPresetCommand::Concise,
            "concise",
            "Make Concise",
            "Due to the fact that at this point in time we can proceed",
        ),
    ];

    for (expected_variant, keyword, expected_title, inline_text) in samples {
        let parsed = AiPresetCommand::from_keyword(keyword).expect(keyword);
        assert_eq!(parsed, expected_variant);

        let resolved = resolve_quick_ai_prompt(
            &format!("{keyword} {inline_text}"),
            &[],
            None,
            Some("STALE_CLIPBOARD_PASSWORD_123"),
        )
        .expect("preset inline resolution");
        assert_eq!(resolved.command_id.as_deref(), Some(keyword));
        assert_eq!(resolved.title, expected_title);
        assert_eq!(resolved.source, AiInputSource::InlineQuery);
        assert!(resolved.user_prompt.contains(inline_text));
        assert!(
            !resolved
                .user_prompt
                .contains("STALE_CLIPBOARD_PASSWORD_123")
        );
        assert!(!resolved.system_prompt.is_empty());
    }

    let from_selection = resolve_quick_ai_prompt(
        "summarize",
        &[],
        Some("Selected paragraph"),
        Some("Clipboard paragraph"),
    )
    .expect("selection wins");
    assert_eq!(from_selection.source, AiInputSource::Selection);
    assert!(from_selection.user_prompt.contains("Selected paragraph"));
    assert!(!from_selection.user_prompt.contains("Clipboard paragraph"));

    let from_clipboard =
        resolve_quick_ai_prompt("fix", &[], Some("   "), Some("Clipboard typo text"))
            .expect("clipboard fallback");
    assert_eq!(from_clipboard.source, AiInputSource::Clipboard);
    assert!(from_clipboard.user_prompt.contains("Clipboard typo text"));

    let combined =
        resolve_quick_ai_prompt("translate to Japanese", &[], Some("Good morning"), None)
            .expect("inline + selection");
    assert_eq!(combined.source, AiInputSource::InlineWithSelection);
    assert!(combined.user_prompt.contains("to Japanese"));
    assert!(combined.user_prompt.contains("Good morning"));

    // Custom command single-pass expansion must never inject stale clipboard into `{input}` literal text.
    let custom = vec![AiCustomCommand {
        id: "audit".to_string(),
        name: "Security Audit".to_string(),
        keyword: "audit".to_string(),
        system_prompt: "Audit Rust unsafe blocks.".to_string(),
        user_prompt_template: "Inspect snippet:\n```rust\n{input}\n```".to_string(),
    }];
    let custom_resolved = resolve_quick_ai_prompt(
        "audit unsafe { ptr::read(p) }; println!(\"{clipboard}\");",
        &custom,
        None,
        Some("STALE_CLIPBOARD_PASSWORD_123"),
    )
    .expect("custom command");
    assert_eq!(custom_resolved.command_id.as_deref(), Some("audit"));
    assert_eq!(custom_resolved.source, AiInputSource::InlineQuery);
    assert_eq!(custom_resolved.system_prompt, "Audit Rust unsafe blocks.");
    assert!(
        custom_resolved
            .user_prompt
            .contains("unsafe { ptr::read(p) }; println!(\"{clipboard}\");")
    );
    assert!(
        !custom_resolved
            .user_prompt
            .contains("STALE_CLIPBOARD_PASSWORD_123")
    );

    assert_eq!(
        resolve_quick_ai_prompt("fix", &custom, None, None).expect_err("empty"),
        AiError::EmptyPrompt
    );
}
