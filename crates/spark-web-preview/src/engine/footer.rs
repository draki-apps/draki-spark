use super::{FooterChip, PreviewEngine, PreviewItem};

impl PreviewEngine {
    pub fn footer_chips(&self, item: Option<&PreviewItem>) -> Vec<FooterChip> {
        let Some(item) = item else {
            return Vec::new();
        };

        if let Some(note_id) = item.id.strip_prefix("note:item:") {
            let pin_label = if item.control_on { "Unpin" } else { "Pin Note" };
            return vec![
                FooterChip {
                    key: "Alt+1".to_string(),
                    vim_key: "A".to_string(),
                    label: "Copy MD".to_string(),
                    action: "copy".to_string(),
                    payload: item.copy_text.clone(),
                },
                FooterChip {
                    key: "Alt+2".to_string(),
                    vim_key: "S".to_string(),
                    label: pin_label.to_string(),
                    action: "pin_note".to_string(),
                    payload: note_id.to_string(),
                },
                FooterChip {
                    key: "Alt+3".to_string(),
                    vim_key: "D".to_string(),
                    label: "Scratchpad".to_string(),
                    action: "open_notes".to_string(),
                    payload: note_id.to_string(),
                },
                FooterChip {
                    key: "Alt+4".to_string(),
                    vim_key: "F".to_string(),
                    label: "Sync WebDAV".to_string(),
                    action: "sync_webdav".to_string(),
                    payload: String::new(),
                },
            ];
        }

        if !item.preview_path.is_empty() {
            let is_dir = item.icon_key == "folder";
            let mut chips = vec![
                FooterChip {
                    key: "Alt+1".to_string(),
                    vim_key: "A".to_string(),
                    label: "Reveal".to_string(),
                    action: "toast".to_string(),
                    payload: format!("Revealed {} in Finder", item.preview_path),
                },
                FooterChip {
                    key: "Alt+2".to_string(),
                    vim_key: "S".to_string(),
                    label: "VS Code".to_string(),
                    action: "toast".to_string(),
                    payload: format!("Opened {} in VS Code", item.preview_path),
                },
                FooterChip {
                    key: "Alt+3".to_string(),
                    vim_key: "D".to_string(),
                    label: "Copy Path".to_string(),
                    action: "copy".to_string(),
                    payload: item.preview_path.clone(),
                },
                FooterChip {
                    key: "Alt+4".to_string(),
                    vim_key: "F".to_string(),
                    label: if is_dir { "Terminal" } else { "Hash" }.to_string(),
                    action: "preset".to_string(),
                    payload: if is_dir {
                        "ssh ".to_string()
                    } else {
                        format!("hash {}", item.title)
                    },
                },
                FooterChip {
                    key: "Alt+5".to_string(),
                    vim_key: "G".to_string(),
                    label: "ZIP".to_string(),
                    action: "preset".to_string(),
                    payload: "zip ".to_string(),
                },
            ];
            chips.truncate(5);
            return chips;
        }

        let mut chips = vec![FooterChip {
            key: "Alt+1".to_string(),
            vim_key: "A".to_string(),
            label: "Copy".to_string(),
            action: "copy".to_string(),
            payload: item.copy_text.clone(),
        }];
        if item.primary_action == "complete" {
            chips.push(FooterChip {
                key: "Alt+2".to_string(),
                vim_key: "S".to_string(),
                label: "Enter Plugin".to_string(),
                action: "complete".to_string(),
                payload: item.payload.clone(),
            });
        } else {
            chips.push(FooterChip {
                key: "Alt+2".to_string(),
                vim_key: "S".to_string(),
                label: "QR Code".to_string(),
                action: "preset".to_string(),
                payload: format!("qr {}", item.copy_text),
            });
        }
        chips.push(FooterChip {
            key: "Alt+3".to_string(),
            vim_key: "D".to_string(),
            label: "Hash".to_string(),
            action: "preset".to_string(),
            payload: format!("hash {}", item.copy_text),
        });
        chips
    }
}
