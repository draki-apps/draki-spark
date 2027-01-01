use std::path::Path;

/// Maps a file's name or extension to a syntax-highlighter language identifier.
pub fn detect_language(path: &Path) -> &'static str {
    if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
        match file_name.to_ascii_lowercase().as_str() {
            "dockerfile" | "containerfile" => return "dockerfile",
            "makefile" | "gnumakefile" | "justfile" => return "makefile",
            "cargo.lock" | "cargo.toml" | "mise.toml" | "pyproject.toml" => return "toml",
            "cmakelists.txt" => return "cmake",
            ".gitignore" | ".dockerignore" | ".env" => return "ini",
            _ => {}
        }
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("rs") => "rust",
        Some("ts" | "mts" | "cts") => "typescript",
        Some("tsx") => "tsx",
        Some("js" | "mjs" | "cjs") => "javascript",
        Some("jsx") => "jsx",
        Some("py" | "pyi") => "python",
        Some("go") => "go",
        Some("c" | "h") => "c",
        Some("cc" | "cpp" | "cxx" | "hpp" | "hxx") => "cpp",
        Some("cs") => "csharp",
        Some("java") => "java",
        Some("kt" | "kts") => "kotlin",
        Some("swift") => "swift",
        Some("rb") => "ruby",
        Some("php") => "php",
        Some("lua") => "lua",
        Some("zig") => "zig",
        Some("json" | "jsonc") => "json",
        Some("yaml" | "yml") => "yaml",
        Some("toml") => "toml",
        Some("xml" | "svg" | "plist") => "xml",
        Some("html" | "htm") => "html",
        Some("css") => "css",
        Some("scss" | "sass") => "scss",
        Some("sql") => "sql",
        Some("sh" | "bash" | "zsh" | "fish") => "bash",
        Some("ps1") => "powershell",
        Some("md" | "markdown" | "mdx") => "markdown",
        Some("diff" | "patch") => "diff",
        Some("ini" | "cfg" | "conf" | "env") => "ini",
        Some("proto") => "protobuf",
        Some("graphql" | "gql") => "graphql",
        Some("nix") => "nix",
        Some("wit") => "rust",
        Some("feature") => "gherkin",
        _ => "text",
    }
}
