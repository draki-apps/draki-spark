use std::fmt;
use std::path::Path;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::error::AiError;
use super::url_guard::validate_base_url;
use crate::stores::io::{StoreFileRead, backup_corrupt_file, read_store_file, write_atomic};

/// File inside Spark's configuration directory holding non-secret AI settings.
pub const AI_CONFIG_FILE: &str = "ai.json";

const MAX_AI_CONFIG_BYTES: u64 = 1024 * 1024;
const DEFAULT_TEMPERATURE: f32 = 0.3;
const DEFAULT_MAX_TOKENS: u32 = 2048;
const MAX_ALLOWED_TOKENS: u32 = 131_072;

/// Supported remote BYOK and local streaming AI providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AiProviderKind {
    #[default]
    OpenAi,
    Anthropic,
    Gemini,
    OpenRouter,
    Ollama,
    OpenAiCompatible,
}

impl AiProviderKind {
    pub const ALL: [Self; 6] = [
        Self::OpenAi,
        Self::Anthropic,
        Self::Gemini,
        Self::OpenRouter,
        Self::Ollama,
        Self::OpenAiCompatible,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::OpenRouter => "openrouter",
            Self::Ollama => "ollama",
            Self::OpenAiCompatible => "openai_compatible",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Google Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Ollama => "Ollama",
            Self::OpenAiCompatible => "OpenAI-Compatible",
        }
    }

    pub const fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Ollama => "http://127.0.0.1:11434",
            Self::OpenAiCompatible => "http://127.0.0.1:1234/v1",
        }
    }

    pub const fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-4o-mini",
            Self::Anthropic => "claude-sonnet-4-20250514",
            Self::Gemini => "gemini-2.5-flash",
            Self::OpenRouter => "openai/gpt-4o-mini",
            Self::Ollama => "llama3.2",
            Self::OpenAiCompatible => "local-model",
        }
    }

    pub const fn requires_api_key(self) -> bool {
        matches!(
            self,
            Self::OpenAi | Self::Anthropic | Self::Gemini | Self::OpenRouter
        )
    }

    pub const fn allows_loopback_http(self) -> bool {
        matches!(self, Self::Ollama | Self::OpenAiCompatible)
    }

    pub fn from_id(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "openai" => Some(Self::OpenAi),
            "anthropic" | "claude" => Some(Self::Anthropic),
            "gemini" | "google" => Some(Self::Gemini),
            "openrouter" => Some(Self::OpenRouter),
            "ollama" => Some(Self::Ollama),
            "openai_compatible" | "openai-compatible" | "compatible" | "custom" => {
                Some(Self::OpenAiCompatible)
            }
            _ => None,
        }
    }
}

impl fmt::Display for AiProviderKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.display_name())
    }
}

/// User-defined Quick AI prompt command persisted inside [`AiConfig`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiCustomCommand {
    pub id: String,
    pub name: String,
    pub keyword: String,
    #[serde(default)]
    pub system_prompt: String,
    #[serde(default)]
    pub user_prompt_template: String,
}

/// Non-secret Quick AI settings persisted in `<config_dir>/ai.json`.
///
/// API keys are intentionally absent from this struct and must be stored via
/// [`super::secrets::SecretStore`] under `dev.draki.spark.ai:<provider>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiConfig {
    #[serde(default)]
    pub provider: AiProviderKind,
    #[serde(default = "default_openai_base_url")]
    pub base_url: String,
    #[serde(default = "default_openai_model")]
    pub model: String,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default)]
    pub custom_commands: Vec<AiCustomCommand>,
}

fn default_openai_base_url() -> String {
    AiProviderKind::OpenAi.default_base_url().to_string()
}

fn default_openai_model() -> String {
    AiProviderKind::OpenAi.default_model().to_string()
}

const fn default_temperature() -> f32 {
    DEFAULT_TEMPERATURE
}

const fn default_max_tokens() -> u32 {
    DEFAULT_MAX_TOKENS
}

impl Default for AiConfig {
    fn default() -> Self {
        Self::for_provider(AiProviderKind::OpenAi)
    }
}

impl AiConfig {
    pub fn for_provider(provider: AiProviderKind) -> Self {
        Self {
            provider,
            base_url: provider.default_base_url().to_string(),
            model: provider.default_model().to_string(),
            temperature: DEFAULT_TEMPERATURE,
            max_tokens: DEFAULT_MAX_TOKENS,
            custom_commands: Vec::new(),
        }
    }

    pub fn effective_base_url(&self) -> &str {
        let trimmed = self.base_url.trim();
        if trimmed.is_empty() {
            self.provider.default_base_url()
        } else {
            trimmed
        }
    }

    pub fn effective_model(&self) -> &str {
        let trimmed = self.model.trim();
        if trimmed.is_empty() {
            self.provider.default_model()
        } else {
            trimmed
        }
    }

    pub fn clamped_temperature(&self) -> f32 {
        if self.temperature.is_finite() {
            self.temperature.clamp(0.0, 2.0)
        } else {
            DEFAULT_TEMPERATURE
        }
    }

    pub fn clamped_max_tokens(&self) -> u32 {
        self.max_tokens.clamp(1, MAX_ALLOWED_TOKENS)
    }

    pub fn validate(&self) -> Result<(), AiError> {
        validate_base_url(self.provider, self.effective_base_url())?;
        validate_model_name(self.effective_model())
    }

    /// Loads `<config_dir>/ai.json` with symlink rejection and a 1 MiB cap,
    /// backing up corrupt JSON to `ai.json.corrupt` and returning [`Default`].
    pub fn load_or_default(config_dir: &Path) -> Self {
        let path = config_dir.join(AI_CONFIG_FILE);
        match read_store_file(&path, MAX_AI_CONFIG_BYTES) {
            StoreFileRead::Bytes(bytes) => {
                if bytes.iter().all(u8::is_ascii_whitespace) {
                    backup_corrupt_file(&path, Some(&bytes));
                    return Self::default();
                }
                match serde_json::from_slice::<Self>(&bytes) {
                    Ok(cfg) => cfg,
                    Err(_) => {
                        backup_corrupt_file(&path, Some(&bytes));
                        Self::default()
                    }
                }
            }
            StoreFileRead::Missing
            | StoreFileRead::CorruptOrOversized
            | StoreFileRead::Symlink
            | StoreFileRead::IoError => Self::default(),
        }
    }

    /// Validates URL safety and atomically persists `<config_dir>/ai.json` (`0o600`, symlink-safe).
    pub fn save(&self, config_dir: &Path) -> anyhow::Result<()> {
        self.validate().context("invalid AI configuration")?;
        let mut normalized = self.clone();
        normalized.base_url = self.effective_base_url().to_string();
        normalized.model = self.effective_model().to_string();
        normalized.temperature = self.clamped_temperature();
        normalized.max_tokens = self.clamped_max_tokens();

        let mut json = serde_json::to_string_pretty(&normalized).context("encode ai.json")?;
        if !json.ends_with('\n') {
            json.push('\n');
        }
        write_atomic(&config_dir.join(AI_CONFIG_FILE), json.as_bytes())
    }
}

pub(crate) fn validate_model_name(model: &str) -> Result<(), AiError> {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return Err(AiError::InvalidModel {
            reason: "model name must not be empty".to_string(),
        });
    }
    if trimmed.len() > 256 {
        return Err(AiError::InvalidModel {
            reason: "model name exceeds 256 characters".to_string(),
        });
    }
    if trimmed.chars().any(|ch| {
        ch.is_control() || ch.is_whitespace() || matches!(ch, '?' | '#' | '\\' | '%' | '@')
    }) || trimmed.contains("..")
    {
        return Err(AiError::InvalidModel {
            reason: format!("model name `{trimmed}` contains unsafe characters"),
        });
    }
    Ok(())
}
