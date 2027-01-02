use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use super::error::AiError;
use super::url_guard::validate_base_url;

/// File inside Spark's configuration directory holding non-secret AI settings.
pub const AI_CONFIG_FILE: &str = "ai.json";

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

    /// Loads `<config_dir>/ai.json`, returning [`Default`] when missing or unreadable.
    pub fn load_or_default(config_dir: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(config_dir.join(AI_CONFIG_FILE)) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    /// Validates URL safety and atomically persists `<config_dir>/ai.json`.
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
        atomic_write_config(&config_dir.join(AI_CONFIG_FILE), json.as_bytes())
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
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '?' | '#' | '\\'))
        || trimmed.contains("..")
    {
        return Err(AiError::InvalidModel {
            reason: format!("model name `{trimmed}` contains unsafe characters"),
        });
    }
    Ok(())
}

fn atomic_write_config(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("create directory {}", parent.display()))?;
    }
    let Some(file_name) = path.file_name() else {
        bail!("config path {} has no file name", path.display());
    };
    let mut tmp_name = file_name.to_os_string();
    tmp_name.push(".tmp");
    let tmp_path = path.with_file_name(tmp_name);

    let write_result = (|| -> anyhow::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp_path)
            .with_context(|| format!("open {}", tmp_path.display()))?;
        file.write_all(bytes)
            .with_context(|| format!("write {}", tmp_path.display()))?;
        file.sync_all()
            .with_context(|| format!("sync {}", tmp_path.display()))?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("replace {}", path.display()));
    }
    Ok(())
}
