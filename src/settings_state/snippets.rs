use super::super::*;
pub(crate) fn snippet_body_preview(body: &str) -> String {
    let mut preview = String::new();
    let mut pending_space = false;
    for ch in body.chars() {
        if ch.is_whitespace() {
            pending_space = !preview.is_empty();
            continue;
        }
        if pending_space {
            preview.push(' ');
            pending_space = false;
        }
        preview.push(ch);
        if preview.chars().count() >= 160 {
            preview.push('…');
            break;
        }
    }
    preview
}

pub(crate) fn parse_snippet_keywords(text: &str) -> Vec<String> {
    let mut keywords = Vec::new();
    for part in text.split(',') {
        let keyword = part.trim();
        if keyword.is_empty()
            || keywords
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(keyword))
        {
            continue;
        }
        keywords.push(keyword.to_string());
    }
    keywords
}

pub(crate) fn map_snippets(
    snippets: Vec<crate::runtime_bridge::SnippetCard>,
) -> Vec<SnippetDisplay> {
    snippets
        .into_iter()
        .map(|snippet| {
            let keywords_text = snippet.keywords.join(", ");
            let body_preview = snippet_body_preview(&snippet.body);
            SnippetDisplay {
                id: snippet.id,
                name: snippet.name,
                keywords: snippet.keywords,
                keywords_text,
                body: snippet.body,
                body_preview,
            }
        })
        .collect()
}

impl State {
    pub(crate) fn do_set_snippet_name(&mut self, value: String) {
        self.snippet_name = value;
    }
    pub(crate) fn do_set_snippet_keywords(&mut self, value: String) {
        self.snippet_keywords = value;
    }
    pub(crate) fn do_set_snippet_body(&mut self, value: String) {
        self.snippet_body = value;
    }
    pub(crate) fn do_edit_snippet(&mut self, id: String) {
        let Some(snippet) = self.snippets.iter().find(|snippet| snippet.id == id) else {
            self.status_toast = format!("Snippet {id} was not found");
            return;
        };
        self.snippet_id = snippet.id.clone();
        self.snippet_name = snippet.name.clone();
        self.snippet_keywords = snippet.keywords_text.clone();
        self.snippet_body = snippet.body.clone();
    }
    pub(crate) fn do_clear_snippet_draft(&mut self) {
        self.snippet_id.clear();
        self.snippet_name.clear();
        self.snippet_keywords.clear();
        self.snippet_body.clear();
    }
    pub(crate) fn do_append_snippet_token(&mut self, token: String) {
        if token.is_empty() {
            return;
        }
        let needs_space = self
            .snippet_body
            .chars()
            .next_back()
            .is_some_and(|ch| !ch.is_whitespace());
        if needs_space {
            self.snippet_body.push(' ');
        }
        self.snippet_body.push_str(&token);
    }
    pub(crate) fn do_save_snippet(&mut self) {
        let name = self.snippet_name.trim().to_string();
        let body = self.snippet_body.trim().to_string();
        if name.is_empty() || body.is_empty() {
            self.status_toast = "Snippet name and body are required".to_string();
            return;
        }
        let id = {
            let trimmed = self.snippet_id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        let keywords = parse_snippet_keywords(&self.snippet_keywords);
        match crate::runtime_bridge::save_snippet(id, name, keywords, body) {
            Ok(entries) => self.finish_snippet_save(entries),
            Err(err) => self.status_toast = format!("Could not save snippet: {err}"),
        }
    }
    pub(crate) fn do_delete_snippet(&mut self, id: String) {
        match crate::runtime_bridge::delete_snippet(&id) {
            Ok(entries) => self.finish_snippet_delete(&id, entries),
            Err(err) => self.status_toast = format!("Could not delete snippet: {err}"),
        }
    }
    pub(crate) fn do_open_snippets_file(&mut self) {
        match crate::runtime_bridge::open_snippets_file() {
            Ok(()) => self.status_toast = "Opened snippets.json".to_string(),
            Err(err) => self.status_toast = format!("Could not open snippets.json: {err}"),
        }
    }
    pub(crate) fn do_import_snippet_source(&mut self, path: String) {
        match crate::runtime_bridge::import_vscode_snippets(std::path::Path::new(&path)) {
            Ok(report) => {
                self.replace_snippets(crate::runtime_bridge::list_snippets());
                self.status_toast = format!(
                    "Imported {}, updated {}, skipped {}",
                    report.imported, report.updated, report.skipped
                );
            }
            Err(err) => self.status_toast = format!("Could not import snippets: {err}"),
        }
    }
    pub(crate) fn do_open_snippet_source(&mut self, path: String) {
        match crate::runtime_bridge::open_config_path(std::path::Path::new(&path)) {
            Ok(()) => self.status_toast = "Opened snippet source".to_string(),
            Err(err) => self.status_toast = format!("Could not open snippet source: {err}"),
        }
    }
    pub(crate) fn finish_snippet_save(&mut self, entries: Vec<crate::runtime_bridge::SnippetCard>) {
        self.replace_snippets(entries);
        self.clear_snippet_draft();
        self.status_toast = "Snippet saved".to_string();
    }
    pub(crate) fn finish_snippet_delete(
        &mut self,
        id: &str,
        entries: Vec<crate::runtime_bridge::SnippetCard>,
    ) {
        self.replace_snippets(entries);
        if self.snippet_id == id {
            self.clear_snippet_draft();
        }
        self.status_toast = "Snippet deleted".to_string();
    }
    pub(crate) fn replace_snippets(&mut self, entries: Vec<crate::runtime_bridge::SnippetCard>) {
        self.snippets = map_snippets(entries);
        self.snippet_count = self.snippets.len();
    }
}
