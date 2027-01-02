use std::sync::Arc;

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::super::*;
use super::mock_server::{MockAiServer, ScriptedResponse};

#[tokio::test]
async fn cancellation_token_aborts_pre_flight_and_external_mid_stream_without_sleeps() {
    let flushed = Arc::new(Notify::new());
    let gate = Arc::new(Notify::new());
    let server = MockAiServer::start(ScriptedResponse {
        status_line: "200 OK".to_string(),
        content_type: "text/event-stream".to_string(),
        first_chunks: vec![
            b"data: {\"choices\":[{\"delta\":{\"content\":\"Partial\"}}]}\n\n".to_vec(),
        ],
        first_chunk_flushed: Some(Arc::clone(&flushed)),
        release_remaining: Some(Arc::clone(&gate)),
        remaining_chunks: vec![
            b"data: {\"choices\":[{\"delta\":{\"content\":\"NeverSeen\"}}]}\n\ndata: [DONE]\n\n"
                .to_vec(),
        ],
    })
    .await;

    let config = AiConfig {
        provider: AiProviderKind::OpenAiCompatible,
        base_url: format!("{}/v1", server.base_url()),
        ..AiConfig::for_provider(AiProviderKind::OpenAiCompatible)
    };

    let pre_cancelled = CancellationToken::new();
    pre_cancelled.cancel();
    let err = stream_completion(
        &config,
        None,
        "Hello",
        None,
        |_| panic!("on_delta must not run when pre-cancelled"),
        pre_cancelled,
    )
    .await
    .expect_err("pre-cancelled must fail");
    assert_eq!(err, AiError::Cancelled);
    assert!(server.requests().is_empty());

    let delta_received = Arc::new(Notify::new());
    let delta_signal = Arc::clone(&delta_received);
    let ext_cancel = CancellationToken::new();
    let cancel_driver = {
        let token = ext_cancel.clone();
        let flushed = Arc::clone(&flushed);
        let delta_received = Arc::clone(&delta_received);
        async move {
            flushed.notified().await;
            delta_received.notified().await;
            token.cancel();
        }
    };
    let mut seen = Vec::new();
    let (res, ()) = tokio::join!(
        stream_completion(
            &config,
            None,
            "Hello",
            None,
            |delta| {
                seen.push(delta.to_string());
                delta_signal.notify_one();
            },
            ext_cancel,
        ),
        cancel_driver,
    );
    assert_eq!(
        res.expect_err("mid-stream cancel must abort"),
        AiError::Cancelled
    );
    assert_eq!(seen, vec!["Partial"]);
    gate.notify_one();
    server.close().await;
}

#[tokio::test]
async fn http_401_429_500_protocol_errors_and_missing_key_surface_typed_redacted_errors() {
    let offline_openai = AiConfig {
        base_url: "https://127.0.0.1:1/v1".to_string(),
        ..AiConfig::for_provider(AiProviderKind::OpenAi)
    };
    assert_eq!(
        stream_completion(
            &offline_openai,
            Some("   "),
            "ping",
            None,
            |_| {},
            CancellationToken::new(),
        )
        .await
        .expect_err("missing key"),
        AiError::MissingApiKey {
            provider: AiProviderKind::OpenAi
        }
    );
    assert_eq!(
        stream_completion(
            &offline_openai,
            Some("sk-ok"),
            "   ",
            None,
            |_| {},
            CancellationToken::new(),
        )
        .await
        .expect_err("empty prompt"),
        AiError::EmptyPrompt
    );

    let secret = "sk-top-secret-value-42";
    let srv_401 = MockAiServer::start(ScriptedResponse::json_error(
        "401 Unauthorized",
        r#"{"error":{"message":"Incorrect API key provided: sk-top-secret-value-42"}}"#,
    ))
    .await;
    let cfg_401 = AiConfig {
        provider: AiProviderKind::OpenAiCompatible,
        base_url: format!("{}/v1", srv_401.base_url()),
        ..AiConfig::for_provider(AiProviderKind::OpenAiCompatible)
    };
    let err_401 = stream_completion(
        &cfg_401,
        Some(secret),
        "hi",
        None,
        |_| {},
        CancellationToken::new(),
    )
    .await
    .expect_err("401");
    assert!(err_401.is_auth_error());
    match &err_401 {
        AiError::Unauthorized {
            status: 401,
            message,
            ..
        } => {
            assert!(!message.contains(secret));
            assert!(message.contains("[REDACTED]"));
        }
        other => panic!("expected Unauthorized(401), got {other:?}"),
    }
    srv_401.close().await;

    let srv_429 = MockAiServer::start(ScriptedResponse::json_error(
        "429 Too Many Requests",
        r#"{"error":{"message":"Quota exceeded"}}"#,
    ))
    .await;
    let cfg_429 = AiConfig {
        provider: AiProviderKind::Ollama,
        base_url: srv_429.base_url(),
        ..AiConfig::for_provider(AiProviderKind::Ollama)
    };
    let err_429 = stream_completion(&cfg_429, None, "hi", None, |_| {}, CancellationToken::new())
        .await
        .expect_err("429");
    assert!(err_429.is_rate_limited());
    assert!(
        matches!(err_429, AiError::RateLimited { ref message, .. } if message.contains("Quota exceeded"))
    );
    srv_429.close().await;

    let srv_500 = MockAiServer::start(ScriptedResponse::json_error(
        "500 Internal Server Error",
        r#"{"error":"upstream model runner crashed"}"#,
    ))
    .await;
    let cfg_500 = AiConfig {
        provider: AiProviderKind::Ollama,
        base_url: srv_500.base_url(),
        ..AiConfig::for_provider(AiProviderKind::Ollama)
    };
    let err_500 = stream_completion(&cfg_500, None, "hi", None, |_| {}, CancellationToken::new())
        .await
        .expect_err("500");
    assert!(matches!(
        err_500,
        AiError::ServerError {
            status: 500,
            ref message,
            ..
        } if message.contains("upstream model runner crashed")
    ));
    srv_500.close().await;

    let err_sse = MockAiServer::start(ScriptedResponse::sse_chunks(vec![
        b"data: {\"error\":{\"message\":\"context_length_exceeded\"}}\n\n".to_vec(),
    ]))
    .await;
    let clamp_cfg = AiConfig {
        provider: AiProviderKind::OpenAiCompatible,
        base_url: format!("{}/v1", err_sse.base_url()),
        temperature: f32::NAN,
        max_tokens: 0,
        ..AiConfig::for_provider(AiProviderKind::OpenAiCompatible)
    };
    let embedded_err = stream_completion(
        &clamp_cfg,
        None,
        "hi",
        None,
        |_| {},
        CancellationToken::new(),
    )
    .await
    .expect_err("embedded SSE error");
    assert!(
        matches!(embedded_err, AiError::Protocol { ref message, .. } if message.contains("context_length_exceeded"))
    );
    let sent_body = err_sse.requests()[0].json();
    assert_eq!(sent_body["max_tokens"], 1);
    assert_eq!(sent_body["temperature"], 0.3_f32);
    err_sse.close().await;

    let tail_srv = MockAiServer::start(ScriptedResponse::ndjson_chunks(vec![
        b"{\"message\":{\"content\":\"tail-ok\"}}".to_vec(),
    ]))
    .await;
    let tail_cfg = AiConfig {
        provider: AiProviderKind::Ollama,
        base_url: tail_srv.base_url(),
        ..AiConfig::for_provider(AiProviderKind::Ollama)
    };
    let tail_out = stream_completion(
        &tail_cfg,
        None,
        "hi",
        None,
        |_| {},
        CancellationToken::new(),
    )
    .await
    .expect("trailing line");
    assert_eq!(tail_out, "tail-ok");
    tail_srv.close().await;
}
