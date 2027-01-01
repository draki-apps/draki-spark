use super::super::*;
pub(crate) fn map_quicklinks(
    links: Vec<crate::runtime_bridge::QuicklinkCard>,
) -> Vec<QuicklinkDisplay> {
    links
        .into_iter()
        .map(|link| QuicklinkDisplay {
            id: link.id,
            name: link.name,
            keyword: link.keyword,
            url_template: link.url_template,
        })
        .collect()
}

impl State {
    pub(crate) fn do_set_quicklink_name(&mut self, value: String) {
        self.quicklink_name = value;
    }
    pub(crate) fn do_set_quicklink_keyword(&mut self, value: String) {
        self.quicklink_keyword = value;
    }
    pub(crate) fn do_set_quicklink_url(&mut self, value: String) {
        self.quicklink_url = value;
    }
    pub(crate) fn do_edit_quicklink(&mut self, id: String) {
        let Some(link) = self.quicklinks.iter().find(|link| link.id == id) else {
            self.status_toast = format!("Quicklink {id} was not found");
            return;
        };
        self.quicklink_id = link.id.clone();
        self.quicklink_name = link.name.clone();
        self.quicklink_keyword = link.keyword.clone();
        self.quicklink_url = link.url_template.clone();
    }
    pub(crate) fn do_clear_quicklink_draft(&mut self) {
        self.quicklink_id.clear();
        self.quicklink_name.clear();
        self.quicklink_keyword.clear();
        self.quicklink_url.clear();
    }
    pub(crate) fn do_append_quicklink_token(&mut self, token: String) {
        self.quicklink_url.push_str(&token);
    }
    pub(crate) fn do_save_quicklink(&mut self) {
        let name = self.quicklink_name.trim().to_string();
        let keyword = self.quicklink_keyword.trim().to_string();
        let url = self.quicklink_url.trim().to_string();
        if name.is_empty() || keyword.is_empty() || url.is_empty() {
            self.status_toast = "Quicklink name, keyword, and URL are required".to_string();
            return;
        }
        let id = {
            let trimmed = self.quicklink_id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        match crate::runtime_bridge::save_quicklink(id, name, keyword, url) {
            Ok(entries) => {
                self.quicklinks = map_quicklinks(entries);
                self.quicklink_count = self.quicklinks.len();
                self.clear_quicklink_draft();
                self.status_toast = "Quicklink saved".to_string();
            }
            Err(err) => self.status_toast = format!("Could not save quicklink: {err}"),
        }
    }
    pub(crate) fn do_delete_quicklink(&mut self, id: String) {
        match crate::runtime_bridge::delete_quicklink(&id) {
            Ok(entries) => {
                self.quicklinks = map_quicklinks(entries);
                self.quicklink_count = self.quicklinks.len();
                if self.quicklink_id == id {
                    self.clear_quicklink_draft();
                }
                self.status_toast = "Quicklink deleted".to_string();
            }
            Err(err) => self.status_toast = format!("Could not delete quicklink: {err}"),
        }
    }
    pub(crate) fn do_open_quicklinks_file(&mut self) {
        match crate::runtime_bridge::open_quicklinks_file() {
            Ok(()) => self.status_toast = "Opened quicklinks.json".to_string(),
            Err(err) => self.status_toast = format!("Could not open quicklinks.json: {err}"),
        }
    }
}
