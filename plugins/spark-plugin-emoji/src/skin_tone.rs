//! Fitzpatrick skin-tone modifier detection, application, and query extraction.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkinTone {
    Light,
    MediumLight,
    Medium,
    MediumDark,
    Dark,
}

impl SkinTone {
    pub const ALL: [Self; 5] = [
        Self::Light,
        Self::MediumLight,
        Self::Medium,
        Self::MediumDark,
        Self::Dark,
    ];

    pub const fn modifier_char(self) -> char {
        match self {
            Self::Light => '\u{1F3FB}',
            Self::MediumLight => '\u{1F3FC}',
            Self::Medium => '\u{1F3FD}',
            Self::MediumDark => '\u{1F3FE}',
            Self::Dark => '\u{1F3FF}',
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::MediumLight => "medium-light",
            Self::Medium => "medium",
            Self::MediumDark => "medium-dark",
            Self::Dark => "dark",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::MediumLight => "Medium-Light",
            Self::Medium => "Medium",
            Self::MediumDark => "Medium-Dark",
            Self::Dark => "Dark",
        }
    }

    pub const fn swatch(self) -> &'static str {
        match self {
            Self::Light => "🏻",
            Self::MediumLight => "🏼",
            Self::Medium => "🏽",
            Self::MediumDark => "🏾",
            Self::Dark => "🏿",
        }
    }

    pub fn from_char(ch: char) -> Option<Self> {
        match ch {
            '\u{1F3FB}' => Some(Self::Light),
            '\u{1F3FC}' => Some(Self::MediumLight),
            '\u{1F3FD}' => Some(Self::Medium),
            '\u{1F3FE}' => Some(Self::MediumDark),
            '\u{1F3FF}' => Some(Self::Dark),
            _ => None,
        }
    }

    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "1" | "light" | "🏻" => Some(Self::Light),
            "2" | "medium-light" | "mediumlight" | "med-light" | "🏼" => Some(Self::MediumLight),
            "3" | "medium" | "med" | "🏽" => Some(Self::Medium),
            "4" | "medium-dark" | "mediumdark" | "med-dark" | "🏾" => Some(Self::MediumDark),
            "5" | "dark" | "🏿" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Returns true if `base_glyph` is a single human/hand Unicode `Emoji_Modifier_Base`.
pub(crate) fn supports_skin_tone(base_glyph: &str) -> bool {
    let trimmed = base_glyph.trim_end_matches('\u{FE0F}');
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if chars.next().is_some() {
        return false;
    }
    is_modifier_base(u32::from(first))
}

const fn is_modifier_base(cp: u32) -> bool {
    matches!(
        cp,
        0x261D
            | 0x26F9
            | 0x270A..=0x270D
            | 0x1F385
            | 0x1F3C2..=0x1F3C4
            | 0x1F3C7
            | 0x1F3CA..=0x1F3CC
            | 0x1F442..=0x1F443
            | 0x1F446..=0x1F450
            | 0x1F466..=0x1F478
            | 0x1F47C
            | 0x1F481..=0x1F483
            | 0x1F485..=0x1F487
            | 0x1F4AA
            | 0x1F574..=0x1F575
            | 0x1F57A
            | 0x1F590
            | 0x1F595..=0x1F596
            | 0x1F645..=0x1F647
            | 0x1F64B..=0x1F64F
            | 0x1F6A3
            | 0x1F6B4..=0x1F6B6
            | 0x1F6C0
            | 0x1F6CC
            | 0x1F90C
            | 0x1F90F
            | 0x1F918..=0x1F91F
            | 0x1F926
            | 0x1F930..=0x1F939
            | 0x1F93D..=0x1F93E
            | 0x1F977
            | 0x1F9B5..=0x1F9B6
            | 0x1F9B8..=0x1F9B9
            | 0x1F9BB
            | 0x1F9CD..=0x1F9CF
            | 0x1F9D1..=0x1F9DD
            | 0x1FAC3..=0x1FAC5
            | 0x1FAF0..=0x1FAF8
    )
}

/// Applies `tone` to `base_glyph`, stripping trailing `U+FE0F` per Unicode emoji sequences.
pub(crate) fn apply_skin_tone(base_glyph: &str, tone: Option<SkinTone>) -> String {
    let Some(tone) = tone else {
        return base_glyph.to_owned();
    };
    if !supports_skin_tone(base_glyph) {
        return base_glyph.to_owned();
    }
    let stem = base_glyph.trim_end_matches('\u{FE0F}');
    let mut out = String::with_capacity(stem.len() + 4);
    out.push_str(stem);
    out.push(tone.modifier_char());
    out
}

/// Splits a potentially toned emoji into its catalog base stem and detected `SkinTone`.
pub(crate) fn split_toned_glyph(glyph: &str) -> (String, Option<SkinTone>) {
    let mut chars: Vec<char> = glyph.chars().collect();
    if chars.len() >= 2
        && let Some(last) = chars.last().copied()
        && let Some(tone) = SkinTone::from_char(last)
    {
        chars.pop();
        let base: String = chars.into_iter().collect();
        return (base, Some(tone));
    }
    (glyph.to_owned(), None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueryTone {
    Inherit,
    DefaultYellow,
    Specific(SkinTone),
}

/// Extracts explicit `tone:<name>` or Fitzpatrick modifier characters from `terms`.
pub(crate) fn extract_query_tone(terms: &str) -> (String, QueryTone) {
    let mut kept = Vec::new();
    let mut override_tone = QueryTone::Inherit;
    for raw_tok in terms.split_whitespace() {
        let rest = strip_prefix_ascii_ci(raw_tok, "tone:")
            .or_else(|| strip_prefix_ascii_ci(raw_tok, "skin:"));
        if let Some(rest) = rest {
            if matches_default_tone(rest) {
                override_tone = QueryTone::DefaultYellow;
                continue;
            }
            if let Some(tone) = SkinTone::from_code(rest) {
                override_tone = QueryTone::Specific(tone);
                continue;
            }
        }
        if raw_tok.chars().count() == 1
            && let Some(ch) = raw_tok.chars().next()
            && let Some(tone) = SkinTone::from_char(ch)
        {
            override_tone = QueryTone::Specific(tone);
            continue;
        }
        let (stripped, inline_tone) = split_toned_glyph(raw_tok);
        if let Some(tone) = inline_tone {
            override_tone = QueryTone::Specific(tone);
            if !stripped.is_empty() {
                kept.push(stripped);
            }
            continue;
        }
        kept.push(raw_tok.to_owned());
    }
    (kept.join(" "), override_tone)
}

fn strip_prefix_ascii_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        text.get(prefix.len()..)
    } else {
        None
    }
}

fn matches_default_tone(value: &str) -> bool {
    matches!(value, "0")
        || value.eq_ignore_ascii_case("none")
        || value.eq_ignore_ascii_case("default")
        || value.eq_ignore_ascii_case("yellow")
}
