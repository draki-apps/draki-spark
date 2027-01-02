use tokio_util::sync::CancellationToken;

use super::super::client::{consume_chunk, prepare_request};
use super::super::protocol::LineFramer;
use super::super::*;
use super::mock_server::{MockAiServer, ScriptedResponse};

#[tokio::test]
async fn openai_compatible_sse_accumulates_split_utf8_chunks_and_stops_at_done() {
    let line_one = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello 你好世\"}}]}\n\n";
    let mut chunk_a = line_one.as_bytes().to_vec();
    let line_two_bytes =
        "data: {\"choices\":[{\"delta\":{\"content\":\"界!\"}}]}\n\ndata: [DONE]\n\n".as_bytes();
    let split_idx = line_two_bytes
        .iter()
        .position(|&b| b == 0xE7)
        .expect("utf8 lead byte")
        + 1;
    chunk_a.extend_from_slice(&line_two_bytes[..split_idx]);
    let mut chunk_b = line_two_bytes[split_idx..].to_vec();
    chunk_b.extend_from_slice(
        b"data: {\"choices\":[{\"delta\":{\"content\":\"IGNORED_AFTER_DONE\"}}]}\n\n",
    );

    let server = MockAiServer::start(ScriptedResponse::sse_chunks(vec![chunk_a, chunk_b])).await;
    let config = AiConfig {
        provider: AiProviderKind::OpenAiCompatible,
        base_url: format!("{}/v1", server.base_url()),
        model: "qwen2.5-coder".to_string(),
        temperature: 0.2,
        max_tokens: 512,
        custom_commands: Vec::new(),
    };

    let mut deltas = Vec::new();
    let full = stream_completion(
        &config,
        Some("sk-local-test"),
        "Say hello",
        Some("Be brief."),
        |delta| deltas.push(delta.to_string()),
        CancellationToken::new(),
    )
    .await
    .expect("openai_compatible stream");

    assert_eq!(full, "Hello 你好世界!");
    assert_eq!(deltas, vec!["Hello 你好世", "界!"]);

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path_and_query, "/v1/chat/completions");
    assert_eq!(
        requests[0].header("authorization"),
        Some("Bearer sk-local-test")
    );
    let body = requests[0].json();
    assert_eq!(body["model"], "qwen2.5-coder");
    assert_eq!(body["stream"], true);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][0]["content"], "Be brief.");
    assert_eq!(body["messages"][1]["content"], "Say hello");
    server.close().await;
}

#[tokio::test]
async fn ollama_ndjson_streams_and_test_connection_probes_with_bounded_tokens() {
    let chunks = vec![
        b"{\"message\":{\"role\":\"assistant\",\"content\":\"Rust \"},\"done\":false}\n".to_vec(),
        b"{\"message\":{\"role\":\"assistant\",\"content\":\"is fast.\"},\"done\":false}\n{\"done\":true}\n".to_vec(),
    ];
    let server = MockAiServer::start(ScriptedResponse::ndjson_chunks(chunks)).await;
    let config = AiConfig {
        provider: AiProviderKind::Ollama,
        base_url: server.base_url(),
        model: "llama3.2".to_string(),
        ..AiConfig::for_provider(AiProviderKind::Ollama)
    };

    let mut deltas = Vec::new();
    let full = stream_completion(
        &config,
        None,
        "Why Rust?",
        Some("One sentence."),
        |delta| deltas.push(delta.to_string()),
        CancellationToken::new(),
    )
    .await
    .expect("ollama stream");

    assert_eq!(full, "Rust is fast.");
    assert_eq!(deltas, vec!["Rust ", "is fast."]);
    let req = &server.requests()[0];
    assert_eq!(req.path_and_query, "/api/chat");
    assert!(req.header("authorization").is_none());
    assert_eq!(req.json()["options"]["num_predict"], 2048);
    server.close().await;

    let probe_srv = MockAiServer::start(ScriptedResponse::ndjson_chunks(vec![
        b"{\"message\":{\"content\":\"OK\"},\"done\":true}\n".to_vec(),
    ]))
    .await;
    let probe_cfg = AiConfig {
        provider: AiProviderKind::Ollama,
        base_url: probe_srv.base_url(),
        model: "llama3.2".to_string(),
        ..AiConfig::for_provider(AiProviderKind::Ollama)
    };
    let report = test_ai_connection(&probe_cfg, None, CancellationToken::new())
        .await
        .expect("ollama probe");
    assert_eq!(report.provider, AiProviderKind::Ollama);
    assert_eq!(report.model, "llama3.2");
    assert_eq!(
        report.endpoint,
        format!("{}/api/chat", probe_srv.base_url())
    );
    assert_eq!(report.sample_response, "OK");
    let probe_body = probe_srv.requests()[0].json();
    assert_eq!(probe_body["options"]["num_predict"], 16);
    assert_eq!(probe_body["options"]["temperature"], 0.0);
    probe_srv.close().await;
}

#[tokio::test]
async fn production_client_blocks_loopback_http_for_cloud_providers_before_connecting() {
    let server = MockAiServer::start(ScriptedResponse::sse_chunks(vec![
        b"data: [DONE]\n\n".to_vec(),
    ]))
    .await;

    for provider in [
        AiProviderKind::OpenAi,
        AiProviderKind::Anthropic,
        AiProviderKind::Gemini,
        AiProviderKind::OpenRouter,
    ] {
        let cfg = AiConfig {
            provider,
            base_url: format!("{}/v1", server.base_url()),
            ..AiConfig::for_provider(provider)
        };
        let stream_err = stream_completion(
            &cfg,
            Some("sk-live-secret-must-never-transmit"),
            "ping",
            None,
            |_| {},
            CancellationToken::new(),
        )
        .await
        .expect_err("cloud provider must reject plain HTTP loopback");
        assert!(
            matches!(stream_err, AiError::UnsafeUrl { ref reason } if reason.contains("requires https://")),
            "unexpected error for {provider}: {stream_err:?}"
        );

        let probe_err = test_ai_connection(
            &cfg,
            Some("sk-live-secret-must-never-transmit"),
            CancellationToken::new(),
        )
        .await
        .expect_err("test_ai_connection must reject plain HTTP loopback");
        assert!(
            matches!(probe_err, AiError::UnsafeUrl { ref reason } if reason.contains("requires https://"))
        );
    }

    assert!(
        server.requests().is_empty(),
        "no TCP connection or API key header may be sent when URL validation fails"
    );
    server.close().await;
}

#[test]
fn anthropic_gemini_and_openrouter_request_preparation_and_chunked_sse_parsing() {
    let anthropic_cfg = AiConfig::for_provider(AiProviderKind::Anthropic);
    let ant_req = prepare_request(
        &anthropic_cfg,
        Some("sk-ant-key"),
        AiStreamRequest::new("Hi Claude", Some("System rule")),
    )
    .expect("prepare anthropic");
    assert_eq!(
        ant_req.endpoint.as_str(),
        "https://api.anthropic.com/v1/messages"
    );
    assert_eq!(ant_req.accept, "text/event-stream");
    assert!(
        ant_req
            .headers
            .contains(&("x-api-key", "sk-ant-key".to_string()))
    );
    assert!(
        ant_req
            .headers
            .contains(&("anthropic-version", "2023-06-01".to_string()))
    );
    assert_eq!(ant_req.body["system"], "System rule");
    assert_eq!(ant_req.body["messages"][0]["content"], "Hi Claude");

    let anthropic_sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\"}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Claude \"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"streams!\"}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    );
    let mut framer = LineFramer::default();
    let mut ant_acc = String::new();
    let mut ant_deltas = Vec::new();
    let done = consume_chunk(
        AiProviderKind::Anthropic,
        &mut framer,
        anthropic_sse.as_bytes(),
        &mut ant_acc,
        &mut |d| ant_deltas.push(d.to_string()),
    )
    .expect("parse anthropic sse");
    assert!(done);
    assert_eq!(ant_acc, "Claude streams!");
    assert_eq!(ant_deltas, vec!["Claude ", "streams!"]);

    let mut gemini_cfg = AiConfig::for_provider(AiProviderKind::Gemini);
    gemini_cfg.model = "models/gemini-2.5-flash".to_string();
    let gem_req = prepare_request(
        &gemini_cfg,
        Some("AIza-secret-token"),
        AiStreamRequest::new("Hi Gemini", Some("Concise")),
    )
    .expect("prepare gemini");
    assert_eq!(
        gem_req.endpoint.as_str(),
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
    );
    assert!(!gem_req.endpoint.as_str().contains("AIza-secret-token"));
    assert!(
        gem_req
            .headers
            .contains(&("x-goog-api-key", "AIza-secret-token".to_string()))
    );
    assert_eq!(
        gem_req.body["systemInstruction"]["parts"][0]["text"],
        "Concise"
    );
    assert_eq!(gem_req.body["contents"][0]["parts"][0]["text"], "Hi Gemini");
    assert_eq!(gem_req.body["generationConfig"]["maxOutputTokens"], 2048);

    let gemini_sse = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Gemini \"}],\"role\":\"model\"}}]}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"flash\"}],\"role\":\"model\"}}]}\n\n",
    );
    let mut gem_framer = LineFramer::default();
    let mut gem_acc = String::new();
    let mut gem_deltas = Vec::new();
    let gem_done = consume_chunk(
        AiProviderKind::Gemini,
        &mut gem_framer,
        gemini_sse.as_bytes(),
        &mut gem_acc,
        &mut |d| gem_deltas.push(d.to_string()),
    )
    .expect("parse gemini sse");
    assert!(!gem_done);
    assert_eq!(gem_acc, "Gemini flash");
    assert_eq!(gem_deltas, vec!["Gemini ", "flash"]);

    let or_cfg = AiConfig::for_provider(AiProviderKind::OpenRouter);
    let or_req = prepare_request(
        &or_cfg,
        Some("sk-or-v1-test"),
        AiStreamRequest::new("Ping", None),
    )
    .expect("prepare openrouter");
    assert_eq!(
        or_req.endpoint.as_str(),
        "https://openrouter.ai/api/v1/chat/completions"
    );
    assert!(
        or_req
            .headers
            .contains(&("authorization", "Bearer sk-or-v1-test".to_string()))
    );
    assert!(or_req.headers.contains(&(
        "http-referer",
        "https://github.com/draki-apps/spark".to_string()
    )));
    assert!(
        or_req
            .headers
            .contains(&("x-title", "Draki Spark".to_string()))
    );
}
