use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use spark_core::ai::{
    AI_CONFIG_FILE, AiConnectionReport, AiProviderKind, InMemorySecretStore, UnsupportedSecretStore,
};

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("spark-ai-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).expect("tempdir");
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn provider_switch_keychain_roundtrip_and_custom_commands_reload_without_secrets() {
    let dir = TempDir::new("roundtrip");
    let secrets = InMemorySecretStore::new();
    let mut slice = AiSettingsSlice::load_from(dir.path(), &secrets);

    slice.api_key_draft = "   ".to_string();
    slice.save_api_key(&secrets);
    assert!(!slice.api_key_saved);

    slice.api_key_draft = "sk-proj-super-secret-9876".to_string();
    slice.save_api_key(&secrets);
    assert!(slice.api_key_saved);
    assert_eq!(slice.api_key_masked, "sk-p••••9876");
    assert!(secrets.contains_slot_key("dev.draki.spark.ai:openai"));

    slice.select_provider("not-a-provider", &secrets);
    assert_eq!(slice.provider, "openai");

    slice.select_provider("anthropic", &secrets);
    slice.api_key_draft = "sk-ant-keychain-only-5555".to_string();
    slice.save_api_key(&secrets);
    slice.base_url = "  https://proxy.example.com/v1  ".to_string();
    slice.max_tokens = 4096;
    slice.save_config(dir.path());
    assert_eq!(slice.base_url, "https://proxy.example.com/v1");

    slice.command_name = "Review Diff".to_string();
    slice.command_keyword = "fix".to_string();
    slice.save_command(dir.path());
    assert!(slice.status_toast.contains("reserved"));

    slice.command_keyword = "review".to_string();
    slice.command_system_prompt = "Act as a strict Rust reviewer.".to_string();
    slice.command_template = "Review patch:".to_string();
    slice.append_command_token("{selection}");
    slice.save_command(dir.path());
    slice.edit_command("review");
    slice.command_name = "Review Rust Diff".to_string();
    slice.save_command(dir.path());
    assert_eq!(slice.custom_commands[0].name, "Review Rust Diff");

    let reloaded = AiSettingsSlice::load_from(dir.path(), &secrets);
    assert_eq!(reloaded.provider, "anthropic");
    assert_eq!(reloaded.base_url, "https://proxy.example.com/v1");
    assert_eq!(reloaded.max_tokens, 4096);
    assert!(reloaded.api_key_saved);
    assert_eq!(reloaded.api_key_masked, "sk-a••••5555");
    assert_eq!(reloaded.custom_commands.len(), 1);

    let disk_json = std::fs::read_to_string(dir.path().join(AI_CONFIG_FILE)).expect("ai.json");
    assert!(!disk_json.contains("sk-proj-super-secret-9876"));
    assert!(!disk_json.contains("sk-ant-keychain-only-5555"));
    assert!(!disk_json.contains("api_key"));

    slice.clear_api_key(&secrets);
    assert!(!slice.api_key_saved);
    slice.edit_command("review");
    slice.delete_command(dir.path(), "review");
    assert!(slice.custom_commands.is_empty());
    assert!(slice.command_id.is_empty());
}

#[test]
fn failed_writes_roll_back_commands_and_surface_keychain_and_connection_feedback() {
    let dir = TempDir::new("rollback");
    let mut slice = AiSettingsSlice::new();
    slice.command_name = "Audit".to_string();
    slice.command_keyword = "audit".to_string();
    slice.save_command(dir.path());

    slice.base_url = "http://api.openai.com/v1".to_string();
    slice.save_config(dir.path());
    assert!(slice.status_toast.starts_with("Could not save Quick AI settings:"));

    slice.command_name = "Changelog".to_string();
    slice.command_keyword = "changelog".to_string();
    slice.save_command(dir.path());
    assert_eq!(slice.custom_commands.len(), 1);

    slice.delete_command(dir.path(), "audit");
    assert_eq!(slice.custom_commands.len(), 1);

    slice.api_key_draft = "sk-test-123456789".to_string();
    slice.save_api_key(&UnsupportedSecretStore);
    assert!(!slice.api_key_saved);

    slice.apply_connection_result(Ok(AiConnectionReport {
        provider: AiProviderKind::OpenAi,
        model: "gpt-4o-mini".to_string(),
        endpoint: "https://api.openai.com/v1/chat/completions".to_string(),
        latency_ms: 42,
        sample_response: "OK".to_string(),
    }));
    assert_eq!(
        slice.connection_status,
        "Connected to OpenAI (gpt-4o-mini) in 42 ms"
    );
}
