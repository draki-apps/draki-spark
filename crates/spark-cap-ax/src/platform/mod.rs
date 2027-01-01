#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod stub;

#[cfg(target_os = "macos")]
pub(crate) use macos::{
    assign_window_frame, bundle_id, copy_cg_records, front_window_frame, list_display_infos,
};
#[cfg(not(target_os = "macos"))]
pub(crate) use stub::{
    assign_window_frame, bundle_id, copy_cg_records, front_window_frame, list_display_infos,
};
