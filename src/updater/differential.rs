use std::io::Cursor;

use draki_plugin_updater::{
    AvailableUpdate, DEFAULT_FULL_DOWNLOAD_THRESHOLD, DEFAULT_MAX_ARTIFACT_BYTES,
    DEFAULT_MAX_RANGE_GAP, InstallSummary, UpdateInstaller, UpdateListener, UpdateProgress,
    UpdateTransport, UpdaterError, verify_ed25519_signature, verify_manifest_signature,
    verify_sha256_hex,
};
use semver::Version;
use updater_plus::{BlockMap, ByteRange, DownloadPlan, PlanOperation, PlanOptions};
use url::Url;

use super::engine::release_url_allowed;
use super::http::usize_to_u64;
use super::transport::ReqwestUpdateTransport;

/// Maximum decompressed Electron v2 `.blockmap` JSON size accepted by
/// `updater-plus` `0.8.1` (64 MiB).
pub const MAX_BLOCKMAP_JSON_BYTES: u64 = 64 * 1024 * 1024;

pub(in crate::updater) struct DifferentialContext<'a> {
    pub(in crate::updater) endpoint: &'a Url,
    pub(in crate::updater) current_version: &'a Version,
    pub(in crate::updater) allow_insecure_http: bool,
    pub(in crate::updater) verifying_key: Option<[u8; 32]>,
    pub(in crate::updater) transport: &'a ReqwestUpdateTransport,
    pub(in crate::updater) installer: &'a dyn UpdateInstaller,
    pub(in crate::updater) listener: &'a dyn UpdateListener,
}

struct PreparedRelease {
    download_url: Url,
    blockmap_url: Option<Url>,
}

struct VerifiedDownload {
    bytes: Vec<u8>,
    verified_sha: String,
    summary: InstallSummary,
}

/// Executes differential (or fallback full) download, cryptographic
/// verification, and package installation directly on `updater-plus` `0.8.1`.
pub(in crate::updater) fn install_update_with_updater_plus(
    ctx: &DifferentialContext<'_>,
    update: &AvailableUpdate,
    local_baseline: Option<&[u8]>,
) -> Result<InstallSummary, UpdaterError> {
    let prepared = match prepare_release(ctx, update) {
        Ok(prepared) => prepared,
        Err(err) => return Err(report_error(ctx, err)),
    };

    let diff_download = local_baseline.and_then(|baseline| {
        let blockmap_url = prepared.blockmap_url.as_ref()?;
        try_differential_download(ctx, update, &prepared.download_url, blockmap_url, baseline).ok()
    });

    let verified = match diff_download {
        Some(diff) => {
            ctx.listener.on_progress(UpdateProgress {
                downloaded_bytes: diff.summary.downloaded_bytes,
                total_bytes: diff.summary.downloaded_bytes,
            });
            diff
        }
        None => match download_full_artifact(ctx, update, &prepared.download_url) {
            Ok(full) => full,
            Err(err) => return Err(report_error(ctx, err)),
        },
    };

    ctx.listener.on_verified(update, &verified.verified_sha);
    if let Err(err) = ctx.installer.install_package(update, &verified.bytes) {
        return Err(report_error(ctx, err));
    }
    ctx.listener.on_installed(update);
    Ok(verified.summary)
}

fn report_error(ctx: &DifferentialContext<'_>, err: UpdaterError) -> UpdaterError {
    ctx.listener.on_error(&err);
    err
}

fn prepare_release(
    ctx: &DifferentialContext<'_>,
    update: &AvailableUpdate,
) -> Result<PreparedRelease, UpdaterError> {
    if update.target_version < *ctx.current_version {
        return Err(UpdaterError::DowngradeRejected {
            current: ctx.current_version.clone(),
            target: update.target_version.clone(),
        });
    }
    let download_url =
        resolve_release_url(ctx.endpoint, &update.release.url, ctx.allow_insecure_http)?;
    let blockmap_url = match update.release.blockmap_url.as_deref() {
        Some(raw) => Some(resolve_release_url(
            ctx.endpoint,
            raw,
            ctx.allow_insecure_http,
        )?),
        None => None,
    };
    validate_sha256_hex(&update.release.sha256)?;
    if let Some(bm_sha) = update.release.blockmap_sha256.as_deref() {
        validate_sha256_hex(bm_sha)?;
    }
    if update.release.size > DEFAULT_MAX_ARTIFACT_BYTES {
        return Err(UpdaterError::InvalidManifest(format!(
            "release size {} exceeds max artifact bytes {DEFAULT_MAX_ARTIFACT_BYTES}",
            update.release.size
        )));
    }
    if let Some(key) = ctx.verifying_key {
        let manifest_sig = update
            .release
            .manifest_signature
            .as_deref()
            .ok_or_else(|| {
                UpdaterError::InvalidSignature(
                    "release is missing required manifest signature".to_owned(),
                )
            })?;
        verify_manifest_signature(
            &update.target_version.to_string(),
            &update.platform_key,
            &update.release.url,
            &update.release.sha256,
            update.release.size,
            update.release.blockmap_url.as_deref(),
            update.release.blockmap_sha256.as_deref(),
            update.pub_date.as_deref(),
            manifest_sig,
            &key,
        )?;
        if update
            .release
            .signature
            .as_deref()
            .is_none_or(|sig| sig.trim().is_empty())
        {
            return Err(UpdaterError::InvalidSignature(
                "release is missing required Ed25519 signature".to_owned(),
            ));
        }
    }
    Ok(PreparedRelease {
        download_url,
        blockmap_url,
    })
}

fn resolve_release_url(
    base: &Url,
    raw: &str,
    allow_insecure_http: bool,
) -> Result<Url, UpdaterError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(UpdaterError::InvalidEndpoint(
            "release URL must not be empty".to_owned(),
        ));
    }
    let resolved = base.join(trimmed).map_err(|err| {
        UpdaterError::InvalidEndpoint(format!("invalid release URL `{raw}`: {err}"))
    })?;
    release_url_allowed(&resolved, allow_insecure_http).map_err(UpdaterError::InvalidEndpoint)?;
    Ok(resolved)
}

fn validate_sha256_hex(raw: &str) -> Result<(), UpdaterError> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(UpdaterError::InvalidManifest(format!(
            "invalid 64-char hex SHA-256 digest `{raw}`"
        )));
    }
    Ok(())
}

fn try_differential_download(
    ctx: &DifferentialContext<'_>,
    update: &AvailableUpdate,
    download_url: &Url,
    blockmap_url: &Url,
    baseline: &[u8],
) -> Result<VerifiedDownload, UpdaterError> {
    let max_bm = MAX_BLOCKMAP_JSON_BYTES.min(DEFAULT_MAX_ARTIFACT_BYTES);
    let blockmap_bytes = ctx.transport.fetch_limited(blockmap_url, None, max_bm)?;
    if let Some(expected_bm_sha) = update.release.blockmap_sha256.as_deref() {
        verify_sha256_hex(&blockmap_bytes, expected_bm_sha)?;
    }

    let remote_map = BlockMap::from_bytes(&blockmap_bytes)
        .map_err(|err| UpdaterError::DifferentialFailed(err.to_string()))?;
    if remote_map.total_size() != update.release.size {
        return Err(UpdaterError::SizeMismatch {
            expected: update.release.size,
            actual: remote_map.total_size(),
        });
    }

    let chunker = remote_map.chunker_config();
    let local_artifact = BlockMap::generate(Cursor::new(baseline), "file", chunker)
        .map_err(|err| UpdaterError::DifferentialFailed(err.to_string()))?;
    let plan = DownloadPlan::build(
        &local_artifact.blockmap,
        &remote_map,
        PlanOptions {
            max_range_gap: DEFAULT_MAX_RANGE_GAP,
        },
    )
    .map_err(|err| UpdaterError::DifferentialFailed(err.to_string()))?;

    if plan.should_fallback_to_full(DEFAULT_FULL_DOWNLOAD_THRESHOLD) {
        return Err(UpdaterError::DifferentialUnavailable(
            "delta exceeds full_download_threshold".to_owned(),
        ));
    }

    let ranges = collect_download_ranges(&plan)?;
    let downloaded_ranges = if ranges.is_empty() {
        Vec::new()
    } else {
        ctx.transport
            .download_updater_ranges(download_url, &ranges)?
    };
    let bytes = reconstruct_from_plan(
        baseline,
        &plan,
        &downloaded_ranges,
        DEFAULT_MAX_ARTIFACT_BYTES,
    )?;
    let verified_sha = verify_artifact_bytes(ctx, update, &bytes)?;

    Ok(VerifiedDownload {
        bytes,
        verified_sha,
        summary: InstallSummary {
            used_differential: true,
            total_bytes: update.release.size,
            downloaded_bytes: plan.download_bytes,
            reused_bytes: plan.reused_bytes,
        },
    })
}

fn download_full_artifact(
    ctx: &DifferentialContext<'_>,
    update: &AvailableUpdate,
    download_url: &Url,
) -> Result<VerifiedDownload, UpdaterError> {
    let bytes = ctx
        .transport
        .download_artifact(download_url, &|progress| ctx.listener.on_progress(progress))?;
    let verified_sha = verify_artifact_bytes(ctx, update, &bytes)?;
    Ok(VerifiedDownload {
        bytes,
        verified_sha,
        summary: InstallSummary {
            used_differential: false,
            total_bytes: update.release.size,
            downloaded_bytes: update.release.size,
            reused_bytes: 0,
        },
    })
}

fn verify_artifact_bytes(
    ctx: &DifferentialContext<'_>,
    update: &AvailableUpdate,
    bytes: &[u8],
) -> Result<String, UpdaterError> {
    let actual_size = usize_to_u64(bytes.len());
    if actual_size != update.release.size {
        return Err(UpdaterError::SizeMismatch {
            expected: update.release.size,
            actual: actual_size,
        });
    }
    let verified_sha = verify_sha256_hex(bytes, &update.release.sha256)?;
    if let Some(key) = ctx.verifying_key {
        let sig_raw = update.release.signature.as_deref().ok_or_else(|| {
            UpdaterError::InvalidSignature(
                "release is missing required Ed25519 signature".to_owned(),
            )
        })?;
        verify_ed25519_signature(bytes, sig_raw, &key)?;
    }
    Ok(verified_sha)
}

pub(in crate::updater) fn collect_download_ranges(
    plan: &DownloadPlan,
) -> Result<Vec<ByteRange>, UpdaterError> {
    let mut ranges = Vec::with_capacity(plan.range_count());
    for op in &plan.operations {
        if let PlanOperation::Download { offset, length } = *op {
            let range = ByteRange::from_offset_len(offset, length)
                .map_err(|err| UpdaterError::DifferentialFailed(err.to_string()))?;
            ranges.push(range);
        }
    }
    Ok(ranges)
}

pub(in crate::updater) fn reconstruct_from_plan(
    old_bytes: &[u8],
    plan: &DownloadPlan,
    downloaded_ranges: &[Vec<u8>],
    max_artifact_bytes: u64,
) -> Result<Vec<u8>, UpdaterError> {
    if plan.total_size > max_artifact_bytes {
        return Err(UpdaterError::DifferentialFailed(format!(
            "refusing to reconstruct artifact of {} bytes; limit is {max_artifact_bytes}",
            plan.total_size
        )));
    }
    if downloaded_ranges.len() != plan.range_count() {
        return Err(UpdaterError::DifferentialFailed(format!(
            "downloaded range count mismatch: expected {}, got {}",
            plan.range_count(),
            downloaded_ranges.len()
        )));
    }
    let total_len = usize::try_from(plan.total_size).map_err(|_| {
        UpdaterError::DifferentialFailed("reconstructed artifact exceeds usize".to_owned())
    })?;
    let old_len = usize_to_u64(old_bytes.len());
    let mut out = Vec::with_capacity(total_len);
    let mut cursor = 0u64;
    let mut range_idx = 0usize;

    for op in &plan.operations {
        match *op {
            PlanOperation::Copy {
                old_offset,
                new_offset,
                length,
            } => {
                let old_end = old_offset.checked_add(length).ok_or_else(|| {
                    UpdaterError::DifferentialFailed("copy span overflow".to_owned())
                })?;
                if new_offset != cursor || old_end > old_len {
                    return Err(UpdaterError::DifferentialFailed(
                        "copy operation out of bounds".to_owned(),
                    ));
                }
                let start = usize::try_from(old_offset)
                    .map_err(|_| UpdaterError::DifferentialFailed("offset overflow".to_owned()))?;
                let end = usize::try_from(old_end)
                    .map_err(|_| UpdaterError::DifferentialFailed("offset overflow".to_owned()))?;
                out.extend_from_slice(&old_bytes[start..end]);
                cursor = cursor.checked_add(length).ok_or_else(|| {
                    UpdaterError::DifferentialFailed("cursor overflow".to_owned())
                })?;
            }
            PlanOperation::Download { offset, length } => {
                let chunk = &downloaded_ranges[range_idx];
                if offset != cursor || usize_to_u64(chunk.len()) != length {
                    return Err(UpdaterError::DifferentialFailed(
                        "downloaded range offset or length mismatch".to_owned(),
                    ));
                }
                out.extend_from_slice(chunk);
                range_idx += 1;
                cursor = cursor.checked_add(length).ok_or_else(|| {
                    UpdaterError::DifferentialFailed("cursor overflow".to_owned())
                })?;
            }
        }
    }
    if cursor != plan.total_size {
        return Err(UpdaterError::DifferentialFailed(format!(
            "plan covered {cursor} bytes, expected {}",
            plan.total_size
        )));
    }
    Ok(out)
}
