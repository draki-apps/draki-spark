use spark_plugin_sdk::macos_ax::AxCallError;

use crate::types::{AxRect, CgRecord, DisplayInfo};

pub(crate) fn copy_cg_records() -> Vec<CgRecord> {
    Vec::new()
}

pub(crate) fn bundle_id(_pid: i32) -> String {
    String::new()
}

pub(crate) fn list_display_infos() -> Result<Vec<DisplayInfo>, AxCallError> {
    Err(AxCallError::Unsupported)
}

pub(crate) fn front_window_frame(_pid: i32) -> Result<AxRect, AxCallError> {
    Err(AxCallError::Unsupported)
}

pub(crate) fn assign_window_frame(_pid: i32, _rect: AxRect) -> Result<(), AxCallError> {
    Err(AxCallError::Unsupported)
}
