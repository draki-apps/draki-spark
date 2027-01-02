use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) struct ClockParts {
    pub(super) date: String,
    pub(super) time: String,
    pub(super) datetime: String,
}

/// Computes current UTC date/time in pure Rust with zero child-process spawns.
pub(super) fn current_clock() -> ClockParts {
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let (date, time, datetime) = unix_to_utc_datetime(unix);
    ClockParts {
        date,
        time,
        datetime,
    }
}

pub(super) fn unix_to_utc_datetime(unix: i64) -> (String, String, String) {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs / 3_600;
    let minute = (secs % 3_600) / 60;
    let second = secs % 60;
    let date = format!("{year:04}-{month:02}-{day:02}");
    let time = format!("{hour:02}:{minute:02}:{second:02}");
    let datetime = format!("{date} {time}");
    (date, time, datetime)
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year as i32, month as u32, day as u32)
}

pub(super) fn uuid_v4() -> String {
    let mut bytes = [0_u8; 16];
    if !fill_urandom(&mut bytes) {
        fill_fallback(&mut bytes);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

fn fill_urandom(bytes: &mut [u8; 16]) -> bool {
    let Ok(mut file) = std::fs::File::open("/dev/urandom") else {
        return false;
    };
    use std::io::Read;
    file.read_exact(bytes).is_ok()
}

fn fill_fallback(bytes: &mut [u8; 16]) {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mixed = nanos
        ^ u128::from(COUNTER.fetch_add(1, Ordering::Relaxed))
        ^ u128::from(std::process::id());
    bytes.copy_from_slice(&mixed.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_epoch_and_known_instant_format_as_utc() {
        assert_eq!(
            unix_to_utc_datetime(0),
            (
                "1970-01-01".to_owned(),
                "00:00:00".to_owned(),
                "1970-01-01 00:00:00".to_owned(),
            )
        );
        assert_eq!(
            unix_to_utc_datetime(1_700_000_000),
            (
                "2023-11-14".to_owned(),
                "22:13:20".to_owned(),
                "2023-11-14 22:13:20".to_owned(),
            )
        );
        let live = current_clock();
        assert_eq!(live.date.len(), 10);
        assert_eq!(live.time.len(), 8);
        assert_eq!(live.datetime, format!("{} {}", live.date, live.time));
        let uuid = uuid_v4();
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid.as_bytes()[14], b'4');
    }
}
