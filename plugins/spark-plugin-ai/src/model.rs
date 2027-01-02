pub(crate) const DEFAULT_MODEL_KEY: &str = "default_model";
pub(crate) const DEFAULT_KEYWORD: &str = "gpt";
pub(crate) const BUILTIN_DEFAULT_MODEL: &str = "gpt-5";

pub(crate) const TRIGGERS: &[&str] = &["gpt", "ai", "claude", "grok", "gemini", "pplx"];

pub(crate) const BROWSE_IDS: &[&str] = &[
    "gpt-5",
    "gpt-4o",
    "o3",
    "grok-4.7",
    "claude-sonnet",
    "gemini-2.5-pro",
    "perplexity",
];

pub(crate) const PROMPT_IDS: &[&str] = &[
    "gpt-5",
    "o3",
    "gpt-4o",
    "grok-4.7",
    "claude-sonnet",
    "perplexity",
    "gemini-2.5-pro",
    "o4-mini",
    "grok-4.6",
    "claude-opus",
    "gemini-2.5-flash",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Provider {
    ChatGpt,
    Grok,
    Claude,
    Gemini,
    Perplexity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Model {
    pub(crate) index: u16,
    pub(crate) id: &'static str,
    pub(crate) provider: Provider,
    pub(crate) aliases: &'static [&'static str],
    pub(crate) browse_title: &'static str,
    pub(crate) session_prefix: &'static str,
    pub(crate) autocomplete_token: &'static str,
}

pub(crate) const MODELS: [Model; 11] = [
    Model {
        index: 0,
        id: "gpt-5",
        provider: Provider::ChatGpt,
        aliases: &["gpt-5", "gpt5", "gpt", "chatgpt"],
        browse_title: "ChatGPT · GPT-5",
        session_prefix: "New ChatGPT (GPT-5) session",
        autocomplete_token: "@gpt-5",
    },
    Model {
        index: 1,
        id: "gpt-4o",
        provider: Provider::ChatGpt,
        aliases: &["gpt-4o", "gpt4o", "4o"],
        browse_title: "ChatGPT · GPT-4o",
        session_prefix: "New ChatGPT (GPT-4o) session",
        autocomplete_token: "@gpt-4o",
    },
    Model {
        index: 2,
        id: "o3",
        provider: Provider::ChatGpt,
        aliases: &["o3"],
        browse_title: "ChatGPT · o3",
        session_prefix: "New ChatGPT (o3) session",
        autocomplete_token: "@o3",
    },
    Model {
        index: 3,
        id: "o4-mini",
        provider: Provider::ChatGpt,
        aliases: &["o4-mini", "o4mini", "o4"],
        browse_title: "ChatGPT · o4-mini",
        session_prefix: "New ChatGPT (o4-mini) session",
        autocomplete_token: "@o4-mini",
    },
    Model {
        index: 4,
        id: "grok-4.7",
        provider: Provider::Grok,
        aliases: &["grok-4.7", "grok-4-7", "grok4.7", "grok"],
        browse_title: "Grok 4.7",
        session_prefix: "New Grok (4.7) session",
        autocomplete_token: "@grok",
    },
    Model {
        index: 5,
        id: "grok-4.6",
        provider: Provider::Grok,
        aliases: &["grok-4.6", "grok-4-6", "grok4.6"],
        browse_title: "Grok 4.6",
        session_prefix: "New Grok (4.6) session",
        autocomplete_token: "@grok-4.6",
    },
    Model {
        index: 6,
        id: "claude-sonnet",
        provider: Provider::Claude,
        aliases: &["claude-sonnet", "sonnet", "claude"],
        browse_title: "Claude Sonnet",
        session_prefix: "New Claude (Sonnet) session",
        autocomplete_token: "@claude",
    },
    Model {
        index: 7,
        id: "claude-opus",
        provider: Provider::Claude,
        aliases: &["claude-opus", "opus"],
        browse_title: "Claude Opus",
        session_prefix: "New Claude (Opus) session",
        autocomplete_token: "@opus",
    },
    Model {
        index: 8,
        id: "gemini-2.5-pro",
        provider: Provider::Gemini,
        aliases: &["gemini-2.5-pro", "gemini-pro", "gemini"],
        browse_title: "Gemini 2.5 Pro",
        session_prefix: "New Gemini (2.5 Pro) session",
        autocomplete_token: "@gemini",
    },
    Model {
        index: 9,
        id: "gemini-2.5-flash",
        provider: Provider::Gemini,
        aliases: &["gemini-2.5-flash", "gemini-flash", "flash"],
        browse_title: "Gemini 2.5 Flash",
        session_prefix: "New Gemini (2.5 Flash) session",
        autocomplete_token: "@flash",
    },
    Model {
        index: 10,
        id: "perplexity",
        provider: Provider::Perplexity,
        aliases: &["perplexity", "pplx"],
        browse_title: "Perplexity",
        session_prefix: "New Perplexity session",
        autocomplete_token: "@perplexity",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionKind {
    OpenUrl,
    CopyText,
    PluginExecute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Action {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) shortcut_hint: String,
    pub(crate) kind: ActionKind,
    pub(crate) target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) icon_key: String,
    pub(crate) badge: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) preview_text: Option<String>,
    pub(crate) autocomplete: Option<String>,
    pub(crate) score: i64,
    pub(crate) primary_action: Action,
    pub(crate) secondary_actions: Vec<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QueryRequest {
    pub(crate) raw_query: String,
    pub(crate) trigger: Option<String>,
    pub(crate) terms: String,
    pub(crate) limit: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub(crate) close_launcher: bool,
    pub(crate) toast: Option<String>,
    pub(crate) copy_text: Option<String>,
    pub(crate) open_url: Option<String>,
    pub(crate) replace_query: Option<String>,
}

pub(crate) struct PluginMetadata {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) version: &'static str,
    pub(crate) description: &'static str,
    pub(crate) default_trigger: &'static str,
    pub(crate) icon_key: &'static str,
    pub(crate) accent_hex: &'static str,
    pub(crate) placeholder: &'static str,
}

pub(crate) struct ParsedQuery {
    pub(crate) keyword: String,
    pub(crate) scope: Option<Provider>,
    pub(crate) model_filter: Option<String>,
    pub(crate) preset: Option<(crate::presets::PresetCommand, String)>,
    pub(crate) prompt: String,
    pub(crate) body: String,
}

pub(crate) trait PluginHost {
    fn is_canceled(&self) -> bool;
    fn kv_get(&self, key: &str) -> Option<String>;
    fn kv_set(&self, key: &str, value: &str) -> Result<(), String>;
}
