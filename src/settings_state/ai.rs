#![cfg_attr(not(test), allow(dead_code))]

use std::path::Path;

use spark_core::ai::{
    AiConfig, AiConnectionReport, AiCustomCommand, AiError, AiPresetCommand, AiProviderKind,
    SecretStore, clear_provider_api_key, get_provider_api_key, mask_api_key, secret_key_id,
    set_provider_api_key,
};

/// Display row for a saved user-defined Quick AI command in Settings.
pub type AiCustomCommandDisplay = AiCustomCommand;

#[derive(Debug, Clone, Default)]
pub struct AiSettingsSlice {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub temperature: f32,
    pub max_tokens: u32,
    pub api_key_draft: String,
    pub api_key_saved: bool,
    pub api_key_masked: String,
    pub keychain_slot: String,
    pub connection_status: String,
    pub command_id: String,
    pub command_name: String,
    pub command_keyword: String,
    pub command_system_prompt: String,
    pub command_template: String,
    pub custom_commands: Vec<AiCustomCommandDisplay>,
    pub status_toast: String,
}

impl AiSettingsSlice {
    pub fn new() -> Self {
        Self::from_config(AiConfig::default())
    }

    fn from_config(cfg: AiConfig) -> Self {
        Self {
            provider: cfg.provider.as_str().to_string(),
            base_url: cfg.base_url,
            model: cfg.model,
            temperature: cfg.temperature,
            max_tokens: cfg.max_tokens,
            keychain_slot: secret_key_id(cfg.provider),
            custom_commands: cfg.custom_commands,
            ..Self::default()
        }
    }

    pub fn load_from<S: SecretStore + ?Sized>(config_dir: &Path, secrets: &S) -> Self {
        let mut slice = Self::from_config(AiConfig::load_or_default(config_dir));
        slice.refresh_secret_status(secrets);
        slice
    }

    pub fn provider_kind(&self) -> AiProviderKind {
        AiProviderKind::from_id(&self.provider).unwrap_or_default()
    }

    pub fn to_config(&self) -> AiConfig {
        AiConfig {
            provider: self.provider_kind(),
            base_url: self.base_url.trim().to_string(),
            model: self.model.trim().to_string(),
            temperature: self.temperature,
            max_tokens: self.max_tokens,
            custom_commands: self.custom_commands.clone(),
        }
    }

    pub fn select_provider<S: SecretStore + ?Sized>(&mut self, provider_id: &str, secrets: &S) {
        let Some(next) = AiProviderKind::from_id(provider_id) else {
            self.status_toast = format!("Unknown AI provider `{provider_id}`");
            return;
        };
        let previous = self.provider_kind();
        if self.base_url.trim().is_empty() || self.base_url.trim() == previous.default_base_url() {
            self.base_url = next.default_base_url().to_string();
        }
        if self.model.trim().is_empty() || self.model.trim() == previous.default_model() {
            self.model = next.default_model().to_string();
        }
        self.provider = next.as_str().to_string();
        self.keychain_slot = secret_key_id(next);
        self.api_key_draft.clear();
        self.connection_status.clear();
        self.refresh_secret_status(secrets);
    }

    pub fn save_config(&mut self, config_dir: &Path) {
        let cfg = self.to_config();
        match cfg.save(config_dir) {
            Ok(()) => {
                self.base_url = cfg.effective_base_url().to_string();
                self.model = cfg.effective_model().to_string();
                self.status_toast = "Quick AI settings saved".to_string();
            }
            Err(err) => self.status_toast = format!("Could not save Quick AI settings: {err:#}"),
        }
    }

    pub fn save_api_key<S: SecretStore + ?Sized>(&mut self, secrets: &S) {
        let provider = self.provider_kind();
        let trimmed = self.api_key_draft.trim().to_string();
        if trimmed.is_empty() {
            self.status_toast = "Enter an API key before saving".to_string();
            return;
        }
        match set_provider_api_key(secrets, provider, &trimmed) {
            Ok(()) => {
                self.api_key_saved = true;
                self.api_key_masked = mask_api_key(&trimmed);
                self.api_key_draft.clear();
                self.status_toast = format!("Saved {provider} API key to Keychain");
            }
            Err(err) => self.status_toast = format!("Could not save API key: {err}"),
        }
    }

    pub fn clear_api_key<S: SecretStore + ?Sized>(&mut self, secrets: &S) {
        let provider = self.provider_kind();
        match clear_provider_api_key(secrets, provider) {
            Ok(()) => {
                self.api_key_saved = false;
                self.api_key_masked.clear();
                self.api_key_draft.clear();
                self.status_toast = format!("Cleared {provider} API key from Keychain");
            }
            Err(err) => self.status_toast = format!("Could not clear API key: {err}"),
        }
    }

    pub fn apply_connection_result(&mut self, result: Result<AiConnectionReport, AiError>) {
        let msg = match result {
            Ok(r) => format!("Connected to {} ({}) in {} ms", r.provider, r.model, r.latency_ms),
            Err(err) => format!("Connection failed: {err}"),
        };
        self.connection_status = msg.clone();
        self.status_toast = msg;
    }

    pub fn edit_command(&mut self, id: &str) {
        let Some(cmd) = self.custom_commands.iter().find(|cmd| cmd.id == id) else {
            self.status_toast = format!("Custom AI command `{id}` was not found");
            return;
        };
        self.command_id = cmd.id.clone();
        self.command_name = cmd.name.clone();
        self.command_keyword = cmd.keyword.clone();
        self.command_system_prompt = cmd.system_prompt.clone();
        self.command_template = cmd.user_prompt_template.clone();
    }

    pub fn clear_command_draft(&mut self) {
        self.command_id.clear();
        self.command_name.clear();
        self.command_keyword.clear();
        self.command_system_prompt.clear();
        self.command_template.clear();
    }

    pub fn append_command_token(&mut self, token: &str) {
        if !self.command_template.is_empty() && !self.command_template.ends_with(char::is_whitespace)
        {
            self.command_template.push(' ');
        }
        self.command_template.push_str(token);
    }

    pub fn save_command(&mut self, config_dir: &Path) {
        let name = self.command_name.trim().to_string();
        let keyword = self.command_keyword.trim().to_ascii_lowercase();
        if name.is_empty() || keyword.is_empty() {
            self.status_toast = "Custom command name and keyword are required".to_string();
            return;
        }
        if keyword.chars().any(char::is_whitespace) {
            self.status_toast = "Command keyword must be a single word without spaces".to_string();
            return;
        }
        if AiPresetCommand::from_keyword(&keyword).is_some() {
            self.status_toast = format!("`{keyword}` is reserved by a built-in Quick AI command");
            return;
        }
        let id = if self.command_id.trim().is_empty() {
            slug_id(&keyword, &self.custom_commands)
        } else {
            self.command_id.trim().to_string()
        };
        if self
            .custom_commands
            .iter()
            .any(|c| c.id != id && c.keyword.eq_ignore_ascii_case(&keyword))
        {
            self.status_toast = format!("Another custom command already uses `{keyword}`");
            return;
        }
        let entry = AiCustomCommandDisplay {
            id: id.clone(),
            name,
            keyword,
            system_prompt: self.command_system_prompt.trim().to_string(),
            user_prompt_template: self.command_template.trim().to_string(),
        };
        let previous = self.custom_commands.clone();
        if let Some(slot) = self.custom_commands.iter_mut().find(|c| c.id == id) {
            *slot = entry;
        } else {
            self.custom_commands.push(entry);
        }
        if self.persist_or_rollback(config_dir, previous, "save") {
            self.clear_command_draft();
            self.status_toast = "Custom AI command saved".to_string();
        }
    }

    pub fn delete_command(&mut self, config_dir: &Path, id: &str) {
        let previous = self.custom_commands.clone();
        self.custom_commands.retain(|cmd| cmd.id != id);
        if self.custom_commands.len() == previous.len() {
            self.status_toast = format!("Custom AI command `{id}` was not found");
            return;
        }
        if self.persist_or_rollback(config_dir, previous, "delete") {
            if self.command_id == id {
                self.clear_command_draft();
            }
            self.status_toast = "Custom AI command deleted".to_string();
        }
    }

    fn persist_or_rollback(
        &mut self,
        config_dir: &Path,
        previous: Vec<AiCustomCommandDisplay>,
        verb: &str,
    ) -> bool {
        if let Err(err) = self.to_config().save(config_dir) {
            self.custom_commands = previous;
            self.status_toast = format!("Could not {verb} custom command: {err:#}");
            return false;
        }
        true
    }

    fn refresh_secret_status<S: SecretStore + ?Sized>(&mut self, secrets: &S) {
        match get_provider_api_key(secrets, self.provider_kind()) {
            Ok(Some(secret)) => {
                self.api_key_saved = true;
                self.api_key_masked = mask_api_key(&secret);
            }
            Ok(None) | Err(_) => {
                self.api_key_saved = false;
                self.api_key_masked.clear();
            }
        }
    }
}

fn slug_id(keyword: &str, existing: &[AiCustomCommandDisplay]) -> String {
    let base: String = keyword
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    if !existing.iter().any(|cmd| cmd.id == base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|cand| !existing.iter().any(|cmd| cmd.id == *cand))
        .expect("finite command list")
}
