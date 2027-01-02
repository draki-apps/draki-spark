use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::super::client::{consume_chunk_bounded, prepare_request};
use super::super::error::redact_secret;
use super::super::protocol::{
    LineFramer, MAX_IGNORED_STREAM_LINES, MAX_STREAM_LINE_BYTES, MAX_STREAM_TOTAL_BYTES,
    parse_stream_line_redacted,
};
use super::super::request::extract_http_error_message;
use super::super::*;
use super::mock_server::{MockAiServer, ScriptedResponse};

#[test]
fn byte_by_byte_split_utf8_bom_crlf_and_multiline_large_chunks_frame_accurately() {
    let mut stream = Vec::from(&b"\xEF\xBB\xBF"[..]);
    stream.extend_from_slice(
        "data: {\"choices\":[{\"delta\":{\"content\":\"Café 世\"}}]}\r\n\r\n".as_bytes(),
    );
    stream.extend_from_slice(
        "data: {\"choices\":[{\"delta\":{\"content\":\"界 🦀!\"}}]}\r\n\r\ndata: [DONE]\r\n"
            .as_bytes(),
    );

    let mut framer = LineFramer::default();
    let mut acc = String::new();
    let mut ignored = 0usize;
    let mut deltas = Vec::new();
    let mut finished = false;
    for byte in &stream {
        let done = consume_chunk_bounded(
            AiProviderKind::OpenAi,
            &mut framer,
            std::slice::from_ref(byte),
            &mut acc,
            &mut ignored,
            None,
            &mut |d| deltas.push(d.to_string()),
        )
        .expect("1-byte chunk push");
        if done {
            finished = true;
            break;
        }
    }
    assert!(finished);
    assert_eq!(acc, "Café 世界 🦀!");
    assert_eq!(deltas, vec!["Café 世", "界 🦀!"]);

    let ndjson = "{\"message\":{\"content\":\"你好🦀\"}}\n{\"done\":true}";
    let mut ol_framer = LineFramer::default();
    let mut ol_acc = String::new();
    let mut ol_ignored = 0usize;
    for ch_byte in ndjson.as_bytes() {
        let _ = consume_chunk_bounded(
            AiProviderKind::Ollama,
            &mut ol_framer,
            std::slice::from_ref(ch_byte),
            &mut ol_acc,
            &mut ol_ignored,
            None,
            &mut |_| {},
        )
        .expect("ollama byte push");
    }
    let tail = ol_framer
        .finish(AiProviderKind::Ollama)
        .expect("finish")
        .expect("trailing done line");
    assert_eq!(tail, "{\"done\":true}");
    assert_eq!(ol_acc, "你好🦀");

    let single_line = format!(
        "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{}\"}}}}]}}\n",
        "x".repeat(60_000)
    );
    let multi_chunk = single_line.repeat(22);
    assert!(multi_chunk.len() > MAX_STREAM_LINE_BYTES);
    let mut multi_framer = LineFramer::default();
    let parsed_lines = multi_framer
        .push_chunk(AiProviderKind::OpenAi, multi_chunk.as_bytes())
        .expect("valid multi-line chunk > 1 MiB must succeed");
    assert_eq!(parsed_lines.len(), 22);
}

#[test]
fn stream_caps_accumulated_response_bytes_and_consecutive_keepalive_floods() {
    let mut framer = LineFramer::default();
    let mut acc = "a".repeat(MAX_STREAM_TOTAL_BYTES - 4);
    let mut ignored = 0usize;
    let err = consume_chunk_bounded(
        AiProviderKind::OpenAi,
        &mut framer,
        b"data: {\"choices\":[{\"delta\":{\"content\":\"12345\"}}]}\n",
        &mut acc,
        &mut ignored,
        None,
        &mut |_| {},
    )
    .expect_err("exceeding 4 MiB total accumulated stream output must fail");
    assert!(
        matches!(err, AiError::Protocol { ref message, .. } if message.contains("stream response exceeded")),
        "got {err:?}"
    );

    let mut flood_framer = LineFramer::default();
    let mut flood_acc = String::new();
    let mut flood_ignored = MAX_IGNORED_STREAM_LINES;
    let flood_err = consume_chunk_bounded(
        AiProviderKind::OpenAi,
        &mut flood_framer,
        b": keep-alive\n",
        &mut flood_acc,
        &mut flood_ignored,
        None,
        &mut |_| {},
    )
    .expect_err("unbounded keepalive flood must fail");
    assert!(
        matches!(flood_err, AiError::Protocol { ref message, .. } if message.contains("empty/keepalive")),
        "got {flood_err:?}"
    );
}

#[test]
fn redacts_api_keys_headers_query_params_debug_structs_and_truncation_boundaries() {
    let custom_key = "my+custom-secret=token99";
    let raw = "Failed query api_key=leak_param_123&x=1 \
         with Authorization: Bearer tok_abc987, x-api-key: ant_secret_456, \
         x-goog-api-key: AIzaSySecretKeyValue123456, raw sk-proj-AbCdEfGhIjKlMnOp12, \
         and encoded my%2Bcustom-secret%3Dtoken99"
        .to_string();
    let scrubbed = redact_secret(raw, Some(custom_key));
    for forbidden in [
        "my+custom-secret=token99",
        "my%2Bcustom-secret%3Dtoken99",
        "leak_param_123",
        "tok_abc987",
        "ant_secret_456",
        "AIzaSySecretKeyValue123456",
        "sk-proj-AbCdEfGhIjKlMnOp12",
    ] {
        assert!(
            !scrubbed.contains(forbidden),
            "leaked `{forbidden}` in `{scrubbed}`"
        );
    }

    let prefix = "x".repeat(310);
    let boundary_secret = "custom-boundary-secret-token-xyz";
    let body = format!("{{\"error\":{{\"message\":\"{prefix}{boundary_secret}\"}}}}");
    let extracted = extract_http_error_message(401, body.as_bytes(), Some(boundary_secret));
    assert!(!extracted.contains("custom-boundary"));
    assert!(extracted.contains("[REDACTED]"));

    let sse_err = parse_stream_line_redacted(
        AiProviderKind::OpenAi,
        "data: {\"error\":{\"message\":\"Rejected token custom-sse-key-777\"}}",
        Some("custom-sse-key-777"),
    )
    .expect_err("embedded sse error");
    assert!(
        matches!(sse_err, AiError::Protocol { ref message, .. } if !message.contains("custom-sse-key-777") && message.contains("[REDACTED]"))
    );

    for (provider, key) in [
        (AiProviderKind::OpenAi, "custom-openai-secret"),
        (AiProviderKind::Anthropic, "custom-anthropic-secret"),
        (AiProviderKind::Gemini, "custom-gemini-secret"),
    ] {
        let cfg = AiConfig::for_provider(provider);
        let prepared =
            prepare_request(&cfg, Some(key), AiStreamRequest::new("ping", None)).expect("prepare");
        let dbg = format!("{prepared:?}");
        assert!(!dbg.contains(key), "Debug leaked key for {provider}: {dbg}");
        assert!(dbg.contains("[REDACTED]"));
    }
}

#[test]
fn url_and_model_guards_block_encoded_traversal_nat64_this_network_and_port_zero() {
    let default_base = AiProviderKind::OpenAi.default_base_url();
    let base = validate_base_url(AiProviderKind::OpenAi, default_base).unwrap();
    let host = base.host_str().unwrap_or("localhost");
    let scheme = base.scheme();

    let blocked_ips = [
        Ipv4Addr::new(0, 0, 0, 1).to_string(),
        Ipv4Addr::new(240, 0, 0, 1).to_string(),
        Ipv4Addr::new(192, 0, 0, 192).to_string(),
        format!(
            "[{}]",
            Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0xa9fe, 0xa9fe)
        ),
    ];
    for ip in blocked_ips {
        let candidate = format!("{scheme}://{ip}");
        let err = validate_base_url(AiProviderKind::OpenAi, &candidate).expect_err(&candidate);
        assert!(
            matches!(err, AiError::UnsafeUrl { .. }),
            "{candidate}: {err:?}"
        );
    }

    let port_zero = format!("{scheme}://{host}:0");
    assert!(matches!(
        validate_base_url(AiProviderKind::OpenAi, &port_zero),
        Err(AiError::UnsafeUrl { .. })
    ));

    for suffix in ["/%2e%2e/admin", "/.%2E/admin", "/v1%2fadmin", "/v1%5cadmin"] {
        let candidate = format!("{default_base}{suffix}");
        let err = validate_base_url(AiProviderKind::OpenAi, &candidate).expect_err(&candidate);
        assert!(
            matches!(err, AiError::UnsafeUrl { .. }),
            "{candidate}: {err:?}"
        );
    }

    for bad_model in ["gpt-4o%2fadmin", "gpt@evil", "gpt 4o"] {
        let err =
            resolve_endpoint_url(AiProviderKind::OpenAi, &base, bad_model).expect_err(bad_model);
        assert!(
            matches!(err, AiError::InvalidModel { .. }),
            "{bad_model}: {err:?}"
        );
    }
}

#[test]
fn ai_config_backs_up_corrupt_json_rejects_symlinks_and_secrets_bound_payload_size() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg_path = dir.path().join(AI_CONFIG_FILE);
    std::fs::write(&cfg_path, b"{corrupt-ai-config").expect("write corrupt ai.json");

    let fallback = AiConfig::load_or_default(dir.path());
    assert_eq!(fallback, AiConfig::default());
    assert_eq!(
        std::fs::read(dir.path().join("ai.json.corrupt")).expect("backup"),
        b"{corrupt-ai-config"
    );

    let store = InMemorySecretStore::new();
    let oversized_secret = "k".repeat(16 * 1024 + 1);
    assert!(set_provider_api_key(&store, AiProviderKind::OpenAi, &oversized_secret).is_err());

    #[cfg(unix)]
    {
        let victim = dir.path().join("victim.json");
        std::fs::write(&victim, b"keep-victim").expect("victim");
        let sym_cfg = dir.path().join("sym");
        std::fs::create_dir_all(&sym_cfg).expect("sym_cfg");
        std::os::unix::fs::symlink(&victim, sym_cfg.join(AI_CONFIG_FILE)).expect("symlink");
        let save_err = AiConfig::default().save(&sym_cfg).unwrap_err();
        assert!(save_err.to_string().contains("symlink"), "{save_err:#}");
        assert_eq!(std::fs::read(&victim).expect("victim"), b"keep-victim");
    }
}

#[tokio::test]
async fn stalled_mid_stream_connection_fails_with_idle_timeout_transport_error() {
    let flushed = Arc::new(Notify::new());
    let hold_gate = Arc::new(Notify::new());
    let server = MockAiServer::start(ScriptedResponse {
        status_line: "200 OK".to_string(),
        content_type: "text/event-stream".to_string(),
        first_chunks: vec![
            b"data: {\"choices\":[{\"delta\":{\"content\":\"First\"}}]}\n\n".to_vec(),
        ],
        first_chunk_flushed: Some(Arc::clone(&flushed)),
        release_remaining: Some(Arc::clone(&hold_gate)),
        remaining_chunks: Vec::new(),
    })
    .await;

    let cfg = AiConfig {
        provider: AiProviderKind::OpenAiCompatible,
        base_url: format!("{}/v1", server.base_url()),
        ..AiConfig::for_provider(AiProviderKind::OpenAiCompatible)
    };
    let client = AiClient::new()
        .expect("client")
        .with_idle_timeout(Duration::from_millis(120));
    let err = client
        .stream(
            &cfg,
            None,
            AiStreamRequest::new("hello", None),
            |_| {},
            CancellationToken::new(),
        )
        .await
        .expect_err("stalled stream must time out");
    assert!(
        matches!(err, AiError::Transport { ref message, .. } if message.contains("timed out")),
        "got {err:?}"
    );
    hold_gate.notify_one();
    server.close().await;
}
