use super::table::{parse_table_checked, reset_table_lookups, table_lookups};
use super::*;

fn class(name: &str, query: &str, mode: MatchMode) -> Option<MatchClass> {
    match_name(name, query, mode)
}

#[test]
fn embedded_pinyin_binary_validates_cleanly() {
    assert_eq!(parse_table_checked(include_bytes!("../pinyin.bin")), Ok(()));
    assert!(parse_table_checked(b"BAD!").is_err());
}

#[test]
fn bands_stay_wider_than_the_usage_boost() {
    assert_eq!(MatchClass::ExactPrefix.base(), 8_000);
    assert_eq!(MatchClass::HanSubstring.base(), 6_000);
    assert_eq!(MatchClass::FullPinyin.base(), 4_000);
    assert_eq!(MatchClass::Initials.base(), 2_000);
    assert_eq!(
        MatchClass::ExactPrefix.base() - MatchClass::HanSubstring.base(),
        2_000
    );
    assert_eq!(
        MatchClass::HanSubstring.base() - MatchClass::FullPinyin.base(),
        2_000
    );
    assert_eq!(
        MatchClass::FullPinyin.base() - MatchClass::Initials.base(),
        2_000
    );
    assert!(MatchClass::Initials.base() - 699 > MatchClass::LiteralSubstring.base());
    assert!(MatchClass::ExactPrefix < MatchClass::HanSubstring);
    assert!(MatchClass::Initials < MatchClass::LiteralSubstring);
}

#[test]
fn project_names_match_full_pinyin_initials_and_reject_mid_syllable() {
    assert_eq!(
        class("项目计划.md", "xiangmu", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(
        class("项目计划.md", "xiangm", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(
        class("项目计划.md", "XM", MatchMode::Browse),
        Some(MatchClass::Initials)
    );
    assert_eq!(
        class("项目计划.md", "xmjh", MatchMode::Search),
        Some(MatchClass::Initials)
    );
    assert_eq!(class("项目计划.md", "angmu", MatchMode::Search), None);
    assert_eq!(class("项目", "x", MatchMode::Search), None);
    assert_eq!(
        class("项目", "x", MatchMode::Browse),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(
        class("文档", "wd", MatchMode::Search),
        Some(MatchClass::Initials)
    );
    assert_eq!(
        class("文档", "wendang", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(
        class("文档", "wend", MatchMode::Browse),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(class("文档", "dang", MatchMode::Search), None);
    assert_eq!(
        class("一", "yi", MatchMode::Browse),
        Some(MatchClass::FullPinyin)
    );
}

#[test]
fn polyphonic_pairs_match_and_third_readings_do_not() {
    for (name, query) in [
        ("重", "zhong"),
        ("重", "chong"),
        ("长", "chang"),
        ("长", "zhang"),
        ("行", "xing"),
        ("行", "hang"),
        ("和", "he"),
        ("和", "huo"),
        ("参", "can"),
        ("参", "shen"),
        ("重庆", "chongqing"),
        ("重庆", "zhongqing"),
        ("重庆", "cq"),
        ("重庆", "zq"),
        ("银行", "yh"),
        ("银行", "yinhang"),
        ("行动", "xd"),
        ("长城", "changcheng"),
        ("成长", "chengzhang"),
        ("成长", "cz"),
        ("参与", "canyu"),
        ("人参", "renshen"),
    ] {
        assert!(
            class(name, query, MatchMode::Browse).is_some(),
            "{name} should match {query}"
        );
    }
    assert_eq!(class("重", "tong", MatchMode::Browse), None);
    assert_eq!(class("行", "heng", MatchMode::Browse), None);
    assert_eq!(
        class("重庆", "cq", MatchMode::Search),
        Some(MatchClass::Initials)
    );
}

#[test]
fn anchors_skip_leading_noise_but_not_an_earlier_han_run() {
    assert_eq!(
        class("2024项目.pdf", "xm", MatchMode::Search),
        Some(MatchClass::Initials)
    );
    assert_eq!(
        class("2024项目.pdf", "xiangmu", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(class("备份项目.md", "xm", MatchMode::Search), None);
    assert_eq!(class("备份项目.md", "xiangmu", MatchMode::Search), None);
    assert_eq!(class("备份-项目.md", "xm", MatchMode::Search), None);
    assert_eq!(
        class("备份-项目.md", "xm", MatchMode::Browse),
        Some(MatchClass::Initials)
    );
    assert_eq!(
        class("备份-项目.md", "xiangmu", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(class("about.txt", "xm", MatchMode::Search), None);
    assert_eq!(class("about.txt", "ou", MatchMode::Browse), None);
    assert_eq!(
        class("about.txt", "ou", MatchMode::Search),
        Some(MatchClass::LiteralSubstring)
    );
    assert_eq!(
        class("项目plan.md", "xiangmuplan", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(class("项目plan.md", "xmp", MatchMode::Search), None);
    assert_eq!(
        class("项-目", "xiangmu", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(
        class("项目计划.md", "计划", MatchMode::Browse),
        Some(MatchClass::HanSubstring)
    );
    assert_eq!(
        class("项目计划.md", "项目", MatchMode::Browse),
        Some(MatchClass::ExactPrefix)
    );
}

#[test]
fn pure_ascii_fast_path_never_touches_pinyin_lookup_table() {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|err| err.into_inner());
    reset_table_lookups();

    assert_eq!(
        class("Visual Studio Code.app", "vis", MatchMode::Search),
        Some(MatchClass::ExactPrefix)
    );
    assert_eq!(
        class("Visual Studio Code.app", "STUDIO", MatchMode::Search),
        Some(MatchClass::LiteralSubstring)
    );
    assert_eq!(
        class("Visual Studio Code.app", "STUDIO", MatchMode::Browse),
        None
    );
    assert_eq!(class("README.md", "xiangmu", MatchMode::Search), None);
    assert_eq!(class("README.md", "微信", MatchMode::Search), None);
    assert_eq!(class("a.rs", "longer_query", MatchMode::Search), None);
    assert_eq!(class("", "xm", MatchMode::Search), None);
    assert_eq!(class("README.md", "   ", MatchMode::Search), None);

    assert_eq!(
        table_lookups(),
        0,
        "pure ASCII names must bypass the pinyin lookup table in O(1)"
    );
}

#[test]
fn mixed_cjk_ascii_emoji_and_case_edges_classify_accurately() {
    assert_eq!(
        class("微信WeChat.app", "weixinwechat", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(
        class("微信WeChat.app", "WEIXINWECHAT", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );
    assert_eq!(
        class("微信WeChat.app", "wx", MatchMode::Search),
        Some(MatchClass::Initials)
    );
    assert_eq!(
        class("微信WeChat.app", "WX", MatchMode::Search),
        Some(MatchClass::Initials)
    );
    assert_eq!(
        class("微信WeChat.app", "wechat", MatchMode::Search),
        Some(MatchClass::LiteralSubstring)
    );
    assert_eq!(
        class("微信WeChat.app", "WECHAT", MatchMode::Search),
        Some(MatchClass::LiteralSubstring)
    );
    assert_eq!(
        class("微信WeChat.app", "微信", MatchMode::Search),
        Some(MatchClass::ExactPrefix)
    );
    assert_eq!(
        class("微信WeChat.app", "微信WECHAT", MatchMode::Search),
        Some(MatchClass::ExactPrefix)
    );
    assert_eq!(
        class("企业微信WeChat.app", "微信wechat", MatchMode::Search),
        Some(MatchClass::HanSubstring)
    );
    // Pinyin band outranks trailing literal ASCII duplicate inside mixed names.
    assert_eq!(
        class("项目_xm.md", "xm", MatchMode::Search),
        Some(MatchClass::Initials)
    );
    assert_eq!(
        class("文档_wendang.md", "wendang", MatchMode::Search),
        Some(MatchClass::FullPinyin)
    );

    // Emoji, empty, and overlong ASCII queries never panic or misclassify.
    assert_eq!(
        class("🚀发布计划.md", "🚀", MatchMode::Browse),
        Some(MatchClass::ExactPrefix)
    );
    assert_eq!(
        class("版本🚀发布.md", "🚀", MatchMode::Search),
        Some(MatchClass::HanSubstring)
    );
    assert_eq!(
        class("🚀发布计划.md", "fbjh", MatchMode::Search),
        Some(MatchClass::Initials)
    );
    assert_eq!(class("🎉🎊✨", "xm", MatchMode::Search), None);
    assert_eq!(class("", "", MatchMode::Browse), None);

    let long_upper = "A".repeat(200);
    let long_name = format!("{}tail.txt", "a".repeat(200));
    assert_eq!(
        class(&long_name, &long_upper, MatchMode::Search),
        Some(MatchClass::ExactPrefix)
    );
}
