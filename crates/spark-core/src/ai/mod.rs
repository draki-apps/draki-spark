//! Multi-provider BYOK and local Ollama Quick AI streaming engine.
//!
//! Configuration lives in `<config_dir>/ai.json` without API keys; provider
//! credentials are stored exclusively via [`SecretStore`] under
//! `dev.draki.spark.ai:<provider>`.

mod client;
mod commands;
mod config;
mod error;
mod protocol;
mod request;
mod secrets;
mod url_guard;

#[cfg(test)]
mod tests;

pub use client::{
    AiClient, AiConnectionReport, AiStreamRequest, stream_completion, test_ai_connection,
};
pub use commands::{
    AiInputContext, AiInputSource, AiPresetCommand, AiResolvedPrompt, DEFAULT_AI_SYSTEM_PROMPT,
    QUICK_AI_ACTION_ID, QuickAiPayload, build_custom_command_prompt, build_freeform_prompt,
    resolve_quick_ai_prompt,
};
pub use config::{AI_CONFIG_FILE, AiConfig, AiCustomCommand, AiProviderKind};
pub use error::AiError;
pub use secrets::{
    AI_SECRET_SERVICE, InMemorySecretStore, SecretStore, UnsupportedSecretStore,
    clear_provider_api_key, get_provider_api_key, has_provider_api_key, mask_api_key,
    secret_key_id, secret_slot, set_provider_api_key,
};
pub use url_guard::{is_loopback_host, resolve_endpoint_url, validate_base_url};
