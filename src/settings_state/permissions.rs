use super::super::*;

impl State {
    pub(crate) fn do_refresh_permissions(&mut self) {
        self.os_permissions = map_os_permissions(crate::runtime_bridge::list_os_permissions());
    }

    pub(crate) fn do_request_os_permission(&mut self, id: String) {
        self.status_toast = match crate::runtime_bridge::request_os_permission(&id) {
            Ok(message) => message,
            Err(message) => message,
        };
        self.do_refresh_permissions();
    }
}

pub(crate) fn map_os_permissions(
    cards: Vec<crate::runtime_bridge::OsPermissionView>,
) -> Vec<OsPermissionDisplay> {
    cards
        .into_iter()
        .map(|card| OsPermissionDisplay {
            id: card.id,
            title_en: card.title_en,
            title_zh: card.title_zh,
            description_en: card.description_en,
            description_zh: card.description_zh,
            features_en: card.features_en,
            features_zh: card.features_zh,
            status: card.status,
        })
        .collect()
}
