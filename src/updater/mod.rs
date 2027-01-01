//! Signed, differential auto-update for Spark.
//!
//! Manifests, blockmaps, and artifacts are fetched over HTTPS with
//! [`ReqwestUpdateTransport`]. [`SparkPackageInstaller`] writes the verified
//! bytes atomically and launches the package with an argument vector, never a
//! shell. Tests can point the installer at a private directory and set
//! `dry_run` so the launch plan is recorded instead of executed.

mod engine;
mod http;
mod package;
mod state;
mod transport;

#[allow(unused_imports)]
pub use engine::{SparkUpdater, SparkUpdaterSettings};
#[allow(unused_imports)]
pub use package::{
    LaunchRequest, SparkPackageInstaller, plan_package_launch, sanitize_artifact_filename,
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
