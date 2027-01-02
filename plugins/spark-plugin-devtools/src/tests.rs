use super::clock::{format_unix_utc, uuid_v4_from_bytes};
use super::codec::{b64_decode, b64_encode, hex_encode, sha256, url_decode, url_encode};
use super::color::{format_floats, format_hex, format_hsl, format_rgb, parse_color};
use super::commands::{command_is_uuid, run_dev};

fn titles(terms: &str) -> Vec<String> {
    run_dev(terms, 1_700_000_000, 1_700_000_000_123, Some([0u8; 16]), 20)
        .into_iter()
        .map(|hit| hit.title)
        .collect()
}

#[test]
fn help_lists_every_subcommand_with_autocomplete() {
    let hits = run_dev("", 0, 0, None, 20);
    assert_eq!(hits.len(), 9);
    assert_eq!(hits[0].id, "dev-help-uuid");
    assert_eq!(hits[0].title, "dev uuid");
    assert_eq!(hits[0].autocomplete.as_deref(), Some("dev uuid"));
    assert_eq!(hits[0].copy_text, "dev uuid");
    assert_eq!(hits[0].badge.as_deref(), Some("DEV"));
    assert_eq!(hits[0].score, 1_000);
    assert!(hits[0].preview.is_some());
    assert!(!hits[0].subtitle.is_empty());
    assert_eq!(hits[1].autocomplete.as_deref(), Some("dev b64 "));
    assert!(hits.iter().any(|hit| hit.title == "dev color #4285F4"));
    assert!(hits.iter().any(|hit| hit.id == "dev-help-ts"));
    assert!(hits.iter().any(|hit| hit.id == "dev-help-json"));
}

#[test]
fn prefix_filters_help() {
    let hits = run_dev("B6", 0, 0, None, 20);
    let names: Vec<_> = hits.iter().map(|hit| hit.title.as_str()).collect();
    assert_eq!(names, ["dev b64 <text>", "dev b64d <b64>"]);
    assert!(command_is_uuid("uuid"));
    assert!(command_is_uuid(" UUID "));
    assert!(!command_is_uuid("b64"));
}

#[test]
fn uuid_v4_variants_are_standard() {
    let uuid = uuid_v4_from_bytes([0u8; 16]);
    assert_eq!(uuid.lower, "00000000-0000-4000-8000-000000000000");
    assert_eq!(uuid.upper, "00000000-0000-4000-8000-000000000000");
    assert_eq!(uuid.compact, "00000000000040008000000000000000");
    assert_eq!(&uuid.lower[14..15], "4");
    assert!(matches!(
        uuid.lower.as_bytes()[19],
        b'8' | b'9' | b'a' | b'b'
    ));
    let hits = run_dev("uuid", 0, 0, Some([0xFF; 16]), 10);
    assert_eq!(hits.len(), 3);
    assert!(hits[0].copy_text.starts_with("ffffffff-ffff-4fff-"));
    assert_eq!(hits[1].subtitle, "UUID v4 · uppercase");
    assert_eq!(hits[2].subtitle, "UUID v4 · compact");
    assert!(hits[2].copy_text.chars().all(|ch| ch != '-'));
    assert_eq!(hits[0].score, 1_000);
    assert!(hits[0].preview.is_some());
    let missing = &run_dev("uuid", 0, 0, None, 5)[0];
    assert_eq!(missing.badge.as_deref(), Some("ERR"));
    assert_eq!(missing.copy_text, missing.subtitle);
}

#[test]
fn base64_roundtrip_and_vectors() {
    assert_eq!(b64_encode(b""), "");
    assert_eq!(b64_encode(b"f"), "Zg==");
    assert_eq!(b64_encode(b"fo"), "Zm8=");
    assert_eq!(b64_encode(b"foo"), "Zm9v");
    assert_eq!(b64_encode(b"hello"), "aGVsbG8=");
    assert_eq!(b64_decode("aGVs bG8=").unwrap(), b"hello");
    assert!(b64_decode("@@@@").is_err());
    assert_eq!(titles("b64 hello"), vec!["aGVsbG8="]);
    assert_eq!(titles("b64d aGVsbG8="), vec!["hello"]);
    assert_eq!(titles("b64 decode aGVsbG8="), vec!["hello"]);
    let usage = &run_dev("b64", 0, 0, None, 5)[0];
    assert_eq!(usage.badge.as_deref(), Some("USAGE"));
    assert_eq!(usage.autocomplete.as_deref(), Some("dev b64 "));
    assert_eq!(usage.copy_text, "dev b64 <text>");
}

#[test]
fn url_percent_coding() {
    assert_eq!(url_encode("a b/c"), "a%20b%2Fc");
    assert_eq!(url_encode("你好"), "%E4%BD%A0%E5%A5%BD");
    assert_eq!(url_encode("~._-"), "~._-");
    assert_eq!(url_decode("%2f%2F").unwrap(), "//");
    assert_eq!(url_decode("a+b").unwrap(), "a+b");
    assert!(url_decode("%zz").is_err());
    assert_eq!(titles("url a b"), vec!["a%20b"]);
    assert_eq!(titles("urld a%20b"), vec!["a b"]);
    let hit = &run_dev("url a b", 0, 0, None, 5)[0];
    assert_eq!(hit.preview.as_deref(), Some("a%20b"));
    assert_eq!(hit.badge.as_deref(), Some("URL"));
}

#[test]
fn sha256_known_answers() {
    assert_eq!(
        hex_encode(&sha256(b""), false),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex_encode(&sha256(b"abc"), false),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex_encode(&sha256(b"hello"), false),
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    );
    assert_eq!(
        hex_encode(&sha256(&[b'a'; 60]), false),
        "11ee391211c6256460b6ed375957fadd8061cafbb31daf967db875aebd5aaad4"
    );
    assert_eq!(
        hex_encode(&sha256("你好".as_bytes()), false),
        "670d9743542cae3ea7ebe36af56bd53648b0a1126162e78d81a32934a711302e"
    );
    let hits = run_dev("sha256 abc", 0, 0, None, 5);
    assert_eq!(
        hits[0].copy_text,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(hits[1].copy_text, hits[0].copy_text.to_ascii_uppercase());
    assert_eq!(hits[1].badge.as_deref(), Some("SHA"));
    assert_eq!(hits[0].score, 1_000);
    assert_eq!(hits[1].score, 900);
}

#[test]
fn color_conversions() {
    let google = parse_color("#4285F4").unwrap();
    assert_eq!((google.r, google.g, google.b), (66, 133, 244));
    assert_eq!(format_hex(google), "#4285F4");
    assert_eq!(format_rgb(google), "rgb(66, 133, 244)");
    assert_eq!(format_hsl(google), "hsl(217, 89%, 61%)");
    assert_eq!(format_floats(google), "(0.259, 0.522, 0.957)");
    assert_eq!(format_hex(parse_color("4285f4").unwrap()), "#4285F4");
    assert_eq!(
        format_rgb(parse_color("rgb(66, 133, 244)").unwrap()),
        "rgb(66, 133, 244)"
    );
    assert_eq!(format_hex(parse_color("#fff").unwrap()), "#FFFFFF");
    assert_eq!(
        format_hsl(parse_color("#FF0000").unwrap()),
        "hsl(0, 100%, 50%)"
    );
    assert_eq!(
        format_hsl(parse_color("#000000").unwrap()),
        "hsl(0, 0%, 0%)"
    );
    assert_eq!(
        format_hsl(parse_color("#FFFFFF").unwrap()),
        "hsl(0, 0%, 100%)"
    );
    let hits = run_dev("color #4285F4", 0, 0, None, 10);
    assert_eq!(hits.len(), 4);
    assert_eq!(hits[0].copy_text, "#4285F4");
    assert_eq!(hits[1].copy_text, "rgb(66, 133, 244)");
    assert_eq!(hits[2].copy_text, "hsl(217, 89%, 61%)");
    assert_eq!(hits[3].copy_text, "(0.259, 0.522, 0.957)");
    assert!(
        hits.iter()
            .all(|hit| hit.preview.is_some() && hit.badge.is_some())
    );
    assert_eq!(
        run_dev("color nope", 0, 0, None, 5)[0].badge.as_deref(),
        Some("ERR")
    );
}

#[test]
fn timestamps_are_utc() {
    assert_eq!(format_unix_utc(0).unwrap(), "1970-01-01T00:00:00Z");
    assert_eq!(format_unix_utc(-1).unwrap(), "1969-12-31T23:59:59Z");
    assert_eq!(
        format_unix_utc(1_700_000_000).unwrap(),
        "2023-11-14T22:13:20Z"
    );
    assert_eq!(
        format_unix_utc(1_709_164_800).unwrap(),
        "2024-02-29T00:00:00Z"
    );
    assert_eq!(titles("ts 1700000000"), vec!["2023-11-14T22:13:20Z"]);
    assert_eq!(titles("ts 1700000000123"), vec!["2023-11-14T22:13:20Z"]);
    let now = run_dev("ts", 1_700_000_000, 1_700_000_000_123, None, 10);
    assert_eq!(now[0].copy_text, "1700000000");
    assert_eq!(now[1].copy_text, "1700000000123");
    assert_eq!(now[2].copy_text, "2023-11-14T22:13:20Z");
    assert_eq!(now[2].badge.as_deref(), Some("ISO"));
    assert_eq!(
        run_dev("ts nope", 0, 0, None, 5)[0].badge.as_deref(),
        Some("ERR")
    );
}

#[test]
fn json_pretty_minified_and_validated() {
    let hits = run_dev(r#"json {"b":1,"a":[2,3]}"#, 0, 0, None, 5);
    assert_eq!(hits.len(), 3);
    assert!(hits[0].copy_text.contains('\n'));
    assert_eq!(hits[1].copy_text, r#"{"b":1,"a":[2,3]}"#);
    assert_eq!(hits[2].title, "Valid JSON");
    assert!(hits[2].subtitle.contains("object · 2 keys"));
    let parsed: serde_json::Value = serde_json::from_str(&hits[0].copy_text).unwrap();
    assert_eq!(parsed["b"], 1);
    assert_eq!(hits[0].title, "Pretty JSON");
    assert_eq!(hits[1].title, "Minified JSON");
    assert!(
        hits[0]
            .preview
            .as_ref()
            .is_some_and(|text| text.contains('\n'))
    );
    assert_eq!(run_dev("json {", 0, 0, None, 5)[0].title, "Invalid JSON");
    assert_eq!(
        run_dev("json 你好", 0, 0, None, 5)[0].badge.as_deref(),
        Some("ERR")
    );
}

#[test]
fn unknown_command_does_not_panic() {
    let hit = &run_dev("nope now", 0, 0, None, 5)[0];
    assert!(hit.title.contains("Unknown"));
    assert_eq!(hit.copy_text, hit.subtitle);
    assert!(hit.id.starts_with("dev-error"));
    assert_eq!(hit.score, 1);
    assert!(hit.autocomplete.is_none());
}
