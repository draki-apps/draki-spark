//! Ergonomic guest side of `draki:spark-plugin@0.2.0`.
//!
//! Plugins implement [`SparkGuestPlugin`] and call [`export_spark_plugin!`]. The
//! macro is a no-op on native targets so `query`, `execute`, and `preview_file`
//! can be exercised with [`HostApi`] mocks and the generated WIT types.

mod actions;
pub mod bindings;
mod host_api;
mod outcomes;
mod paths;
mod score;

pub use actions::{
    action_complete, action_copy, action_exec, action_open_path, action_open_url,
    action_open_with_app, action_paste, action_reveal, item_action,
};
#[cfg(target_arch = "wasm32")]
pub use bindings::draki::spark_plugin::host;
pub use bindings::draki::spark_plugin::types::{
    ActionKind, ActionOutcome, ActiveContext, BrowserTab, ChoicesControl, ControlChoice,
    ExecRequest, ExecResponse, FrontmostApp, FsDirEntry, FsStat, HttpHeader, HttpRequest,
    HttpResponse, ItemAction, ItemControl, PluginInfo, PreviewDirEntry, PreviewDocument,
    ProvidedContext, QueryInput, ResultItem, ToggleControl, WindowInfo,
};
pub use host_api::{HostApi, WasmHost};
pub use outcomes::{outcome_copy, outcome_refresh, outcome_replace, outcome_toast};
pub use paths::{non_clobber_path, non_clobber_path_in};
pub use score::{Scorer, fuzzy_score};

pub trait SparkGuestPlugin {
    fn info() -> PluginInfo;
    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String>;
    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String>;
    fn preview_file(_path: String, _page: u32) -> Result<Option<PreviewDocument>, String> {
        Ok(None)
    }
    fn ocr_image(_path: String) -> Result<Option<String>, String> {
        Ok(None)
    }
    /// Active directory / selection for apps claimed by `[provides.context_provider]`.
    /// `Ok(None)` lets the next provider (or Spark's built-in registry) handle the app.
    fn resolve_context(_app: FrontmostApp) -> Result<Option<ProvidedContext>, String> {
        Ok(None)
    }
}

#[cfg(target_arch = "wasm32")]
#[macro_export]
macro_rules! export_spark_plugin {
    ($ty:ident) => {
        #[allow(non_camel_case_types)]
        struct __SparkGuestAdapter;
        impl $crate::bindings::Guest for __SparkGuestAdapter {
            fn info() -> $crate::PluginInfo {
                <$ty as $crate::SparkGuestPlugin>::info()
            }
            fn query(
                input: $crate::QueryInput,
            ) -> ::core::result::Result<::std::vec::Vec<$crate::ResultItem>, ::std::string::String>
            {
                <$ty as $crate::SparkGuestPlugin>::query(input)
            }
            fn execute(
                action_id: ::std::string::String,
                payload: ::std::string::String,
            ) -> ::core::result::Result<$crate::ActionOutcome, ::std::string::String> {
                <$ty as $crate::SparkGuestPlugin>::execute(action_id, payload)
            }
            fn preview_file(
                path: ::std::string::String,
                page: u32,
            ) -> ::core::result::Result<
                ::core::option::Option<$crate::PreviewDocument>,
                ::std::string::String,
            > {
                <$ty as $crate::SparkGuestPlugin>::preview_file(path, page)
            }
            fn ocr_image(
                path: ::std::string::String,
            ) -> ::core::result::Result<
                ::core::option::Option<::std::string::String>,
                ::std::string::String,
            > {
                <$ty as $crate::SparkGuestPlugin>::ocr_image(path)
            }
            fn resolve_context(
                app: $crate::FrontmostApp,
            ) -> ::core::result::Result<
                ::core::option::Option<$crate::ProvidedContext>,
                ::std::string::String,
            > {
                <$ty as $crate::SparkGuestPlugin>::resolve_context(app)
            }
        }
        $crate::bindings::export_spark_plugin_raw!(__SparkGuestAdapter with_types_in $crate::bindings);
    };
}

#[cfg(not(target_arch = "wasm32"))]
#[macro_export]
macro_rules! export_spark_plugin {
    ($ty:ident) => {
        const _: () = {
            let _ = ::core::any::type_name::<$ty>;
        };
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Demo;

    impl SparkGuestPlugin for Demo {
        fn info() -> PluginInfo {
            PluginInfo {
                id: "demo".to_owned(),
                name: "Demo".to_owned(),
                version: "0.0.0".to_owned(),
                description: "demo".to_owned(),
                default_trigger: "demo".to_owned(),
                icon_key: "plugin".to_owned(),
                accent_hex: "#000000".to_owned(),
                placeholder: "demo".to_owned(),
            }
        }

        fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
            if input.terms == "boom" {
                return Err("boom".to_owned());
            }
            Ok(Vec::new())
        }

        fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
            if action_id == "copy" {
                return Ok(outcome_copy(payload));
            }
            Err(format!("unsupported action `{action_id}`"))
        }
    }

    export_spark_plugin!(Demo);

    #[test]
    fn defaults_leave_preview_ocr_and_context_unhandled() {
        assert!(Demo::preview_file("a.png".to_owned(), 0).unwrap().is_none());
        assert!(Demo::ocr_image("a.png".to_owned()).unwrap().is_none());
        let app = FrontmostApp {
            pid: Some(42),
            bundle_id: Some("com.mitchellh.ghostty".to_owned()),
            name: Some("Ghostty".to_owned()),
        };
        assert!(Demo::resolve_context(app).unwrap().is_none());
        assert!(
            Demo::query(QueryInput {
                raw_query: "demo hi".to_owned(),
                trigger: Some("demo".to_owned()),
                terms: "hi".to_owned(),
                limit: 5,
            })
            .unwrap()
            .is_empty()
        );
        assert_eq!(
            Demo::execute("copy".to_owned(), "hi".to_owned())
                .unwrap()
                .copy_text
                .as_deref(),
            Some("hi")
        );
    }
}
