//! Signed, differential auto-update for Spark.
//!
//! Manifests, blockmaps, and artifacts are fetched over HTTPS with
//! [`ReqwestUpdateTransport`]. [`SparkPackageInstaller`] writes the verified
//! bytes atomically, caches the single latest verified package archive under
//! `updates/baseline/` for future FastCDC differential updates, and launches or
//! swaps packages with direct argument vectors — never a shell.

mod archive_guard;
mod baseline;
mod differential;
mod engine;
mod fs_util;
mod http;
mod macos_bundle;
mod macos_swap;
mod macos_verify;
mod package;
mod state;
mod transport;

#[allow(unused_imports)]
pub use baseline::{BaselineCache, BaselineMetadata};
#[allow(unused_imports)]
pub use differential::MAX_BLOCKMAP_JSON_BYTES;
#[allow(unused_imports)]
pub use engine::{SparkUpdater, SparkUpdaterSettings};
#[allow(unused_imports)]
pub use macos_bundle::validate_macos_app_archive_entries;
#[allow(unused_imports)]
pub use package::{
    LaunchRequest, PackageFormat, SparkPackageInstaller, detect_package_format,
    plan_package_launch, sanitize_artifact_filename,
};
pub use state::SparkUpdateState;
#[allow(unused_imports)]
pub use transport::{
    DEFAULT_RELEASE_BASE_URL, ReqwestUpdateTransport, current_manifest_platform,
    default_manifest_url, manifest_platform_for,
};

#[cfg(test)]
mod tests_part1;
#[cfg(test)]
mod tests_part2;
#[cfg(test)]
mod tests_part3;
#[cfg(test)]
mod tests_part4;
#[cfg(test)]
mod tests_part5;
#[cfg(test)]
mod tests_part6;
#[cfg(test)]
mod tests_part7;
#[cfg(test)]
mod tests_part8;
