//! Headless FastCDC differential blockmap and large-payload SHA-256 verification stress test.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use draki_plugin_updater::{
    BlockMap, ChunkerConfig, DownloadPlan, PlanOptions, UpdaterError, compute_sha256_hex,
    plan_download_ranges, reconstruct_artifact, verify_sha256_hex,
};

#[path = "../src/updater"]
mod updater {
    #[allow(dead_code)]
    pub mod baseline;
    #[allow(dead_code)]
    pub mod fs_util;
    pub mod package {
        #[allow(dead_code)]
        pub struct LaunchRequest {
            pub program: String,
            pub args: Vec<String>,
            pub make_executable: bool,
        }
        pub use super::fs_util::sanitize_artifact_filename;
        pub(in crate::updater) use super::fs_util::{install_io, unsafe_filename, write_atomic};
    }
}

use updater::baseline::BaselineCache;

struct IsolatedDir {
    path: PathBuf,
}

impl IsolatedDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "spark-stress-fastcdc-{tag}-{}-{nanos:x}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create isolated temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for IsolatedDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn synthetic_payload(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed ^ 0xA5A5_5A5A_F0F0_0F0F;
    let mut out = vec![0u8; len];
    for chunk in out.chunks_mut(8) {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let bytes = (z ^ (z >> 31)).to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

fn rss_mib() -> f64 {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(kib) = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|num| num.parse::<f64>().ok())
    {
        return kib / 1_024.0;
    }
    std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|kib| kib / 1_024.0)
        .unwrap_or(0.0)
}

fn pct_ms(sorted: &[Duration], n: usize) -> f64 {
    sorted
        .get(((sorted.len() - 1) * n) / 100)
        .copied()
        .unwrap_or_default()
        .as_secs_f64()
        * 1_000.0
}

#[test]
#[ignore = "stress test — run on CI via -- --ignored"]
fn large_payload_fastcdc_delta_and_sha256_verification_stress() {
    let raw = std::env::var("SPARK_STRESS_SCALE").unwrap_or_default();
    let full = match raw.trim().to_ascii_lowercase().as_str() {
        "full" | "high" | "1" => true,
        "ci" | "fast" | "0" => false,
        _ => !cfg!(debug_assertions),
    };
    let (label, payload_bytes, rounds) = if full {
        ("full", 16 * 1024 * 1024usize, 24usize)
    } else {
        ("ci", 4 * 1024 * 1024, 8)
    };

    let rss_before = rss_mib();
    let dir = IsolatedDir::new("delta");
    let cache = BaselineCache::new(dir.path());
    let platform = "macos-aarch64";

    let v1_bytes = synthetic_payload(payload_bytes, 0x2027_0301);
    let mut v2_bytes = v1_bytes.clone();
    let len = v2_bytes.len();
    for &(offset, span) in &[
        (len / 5, 1_024usize),
        (len / 2, 2_048),
        ((len * 4) / 5, 512),
    ] {
        for byte in &mut v2_bytes[offset..offset + span] {
            *byte ^= 0x5A;
        }
    }
    let v2_sha = compute_sha256_hex(&v2_bytes);

    cache
        .store("0.3.0", platform, "spark-0.3.0.app.tar.gz", &v1_bytes)
        .expect("store v1");
    let cached_v1 = cache
        .load_matching("0.3.0", platform)
        .expect("load verified v1");
    assert_eq!(cached_v1.len(), v1_bytes.len());

    let chunker = ChunkerConfig {
        min_size: 16 * 1024,
        avg_size: 32 * 1024,
        max_size: 64 * 1024,
    };
    let chunk_t0 = Instant::now();
    let local_bm = BlockMap::generate(Cursor::new(cached_v1.as_slice()), "spark-v1", chunker)
        .expect("chunk baseline v1");
    let remote_bm_gz = BlockMap::generate(Cursor::new(v2_bytes.as_slice()), "spark-v2", chunker)
        .expect("chunk target v2")
        .blockmap
        .to_gzip_bytes()
        .expect("gzip remote blockmap");
    let remote_bm_sha = compute_sha256_hex(&remote_bm_gz);
    verify_sha256_hex(&remote_bm_gz, &remote_bm_sha).expect("verify blockmap sha256");
    let remote_bm = BlockMap::from_bytes(&remote_bm_gz).expect("decode gzip blockmap");

    let plan = DownloadPlan::build(
        &local_bm.blockmap,
        &remote_bm,
        PlanOptions {
            max_range_gap: 16 * 1024,
        },
    )
    .expect("build FastCDC plan");
    let ranges = plan_download_ranges(&plan).expect("plan download ranges");
    let chunk_dur = chunk_t0.elapsed();

    assert!(
        !ranges.is_empty(),
        "mutated v2 payload must require delta download ranges"
    );
    let slices: Vec<Vec<u8>> = ranges
        .iter()
        .map(|r| {
            let s = usize::try_from(r.start).expect("start");
            let e = usize::try_from(r.end).expect("end");
            v2_bytes[s..=e].to_vec()
        })
        .collect();
    assert_eq!(slices.len(), ranges.len());

    let downloaded_bytes: usize = slices.iter().map(Vec::len).sum();
    let savings = 1.0 - (downloaded_bytes as f64 / v2_bytes.len() as f64);
    assert!(
        savings > 0.90,
        "expected >90% FastCDC reuse, got {:.2}%",
        savings * 100.0
    );

    match reconstruct_artifact(&cached_v1, &plan, &[]) {
        Err(UpdaterError::DifferentialFailed(msg)) => {
            assert!(msg.contains("range count mismatch"), "{msg}");
        }
        other => panic!("missing delta slices must fail, got {other:?}"),
    }

    let mut bad_slices = slices.clone();
    bad_slices[0][0] ^= 0x01;
    let bad = reconstruct_artifact(&cached_v1, &plan, &bad_slices).expect("reconstruct bad");
    let sha_err = verify_sha256_hex(&bad, &v2_sha).expect_err("1-bit corruption must fail");
    let err_text = sha_err.to_string();
    assert!(
        err_text.contains("SHA-256") && err_text.contains("mismatch"),
        "{err_text}"
    );

    let zero_plan = DownloadPlan::build(
        &remote_bm,
        &remote_bm,
        PlanOptions {
            max_range_gap: 16 * 1024,
        },
    )
    .expect("zero-delta plan");
    assert!(
        plan_download_ranges(&zero_plan)
            .expect("zero ranges")
            .is_empty()
    );
    assert_eq!(
        reconstruct_artifact(&v2_bytes, &zero_plan, &[]).expect("zero-delta rebuild"),
        v2_bytes
    );

    let (cached_arc, plan_arc, slices_arc) =
        (Arc::new(cached_v1), Arc::new(plan), Arc::new(slices));
    let mut round_latencies = Vec::with_capacity(rounds);
    let verify_t0 = Instant::now();
    for _ in 0..rounds {
        let r0 = Instant::now();
        let rebuilt =
            reconstruct_artifact(&cached_arc, &plan_arc, &slices_arc).expect("reconstruct v2");
        let verified = verify_sha256_hex(&rebuilt, &v2_sha).expect("verify rebuilt v2 sha256");
        round_latencies.push(r0.elapsed());
        assert_eq!(verified, v2_sha);
        assert_eq!(rebuilt, v2_bytes);
    }
    let verify_dur = verify_t0.elapsed();

    cache
        .store("0.3.1", platform, "spark-0.3.1.app.tar.gz", &v2_bytes)
        .expect("rotate cache");
    assert!(!cache.dir().join("spark-0.3.0.app.tar.gz").exists());

    round_latencies.sort_unstable();
    let (p50, p95, p99) = (
        pct_ms(&round_latencies, 50),
        pct_ms(&round_latencies, 95),
        pct_ms(&round_latencies, 99),
    );
    let total_mib = (payload_bytes * rounds) as f64 / (1024.0 * 1024.0);
    let mib_per_s = total_mib / verify_dur.as_secs_f64().max(1e-9);
    let rss_after = rss_mib();

    eprintln!(
        "[STRESS][updater::fastcdc_delta] scale={} payload_mib={:.1} delta_kb={:.1} savings_pct={:.2} \
         ranges={} chunk_plan_ms={:.2} rounds={} p50_ms={:.3} p95_ms={:.3} p99_ms={:.3} \
         verify_mib_per_s={:.1} rss_before_mib={:.2} rss_after_mib={:.2}",
        label,
        payload_bytes as f64 / (1024.0 * 1024.0),
        downloaded_bytes as f64 / 1024.0,
        savings * 100.0,
        ranges.len(),
        chunk_dur.as_secs_f64() * 1_000.0,
        rounds,
        p50,
        p95,
        p99,
        mib_per_s,
        rss_before,
        rss_after,
    );
}
