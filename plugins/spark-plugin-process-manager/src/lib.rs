pub(crate) mod process_manager;

pub use process_manager::plugin::ProcessManagerPlugin;
pub use process_manager::{execute_with, query_with};

spark_plugin_guest::export_spark_plugin!(ProcessManagerPlugin);
