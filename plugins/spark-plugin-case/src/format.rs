pub(crate) struct Style {
    pub key: &'static str,
    pub subtitle: &'static str,
    pub badge: &'static str,
    pub text: String,
}

pub(crate) fn styles(words: &[String]) -> Vec<Style> {
    let parts: Vec<&str> = words.iter().map(String::as_str).collect();
    vec![
        Style {
            key: "camel",
            subtitle: "camelCase",
            badge: "camel",
            text: camel(&parts),
        },
        Style {
            key: "snake",
            subtitle: "snake_case",
            badge: "snake",
            text: parts.join("_"),
        },
        Style {
            key: "pascal",
            subtitle: "PascalCase",
            badge: "pascal",
            text: parts.iter().map(|word| capitalize(word)).collect(),
        },
        Style {
            key: "kebab",
            subtitle: "kebab-case",
            badge: "kebab",
            text: parts.join("-"),
        },
        Style {
            key: "scream",
            subtitle: "SCREAMING_SNAKE_CASE",
            badge: "scream",
            text: parts
                .iter()
                .map(|word| word.to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join("_"),
        },
        Style {
            key: "title",
            subtitle: "Title Case",
            badge: "title",
            text: parts
                .iter()
                .map(|word| capitalize(word))
                .collect::<Vec<_>>()
                .join(" "),
        },
        Style {
            key: "dot",
            subtitle: "dot.case",
            badge: "dot",
            text: parts.join("."),
        },
        Style {
            key: "lower",
            subtitle: "lowercase",
            badge: "lower",
            text: parts.join(" "),
        },
        Style {
            key: "upper",
            subtitle: "UPPERCASE",
            badge: "upper",
            text: parts
                .iter()
                .map(|word| word.to_ascii_uppercase())
                .collect::<Vec<_>>()
                .join(" "),
        },
    ]
}

fn camel(words: &[&str]) -> String {
    let mut out = String::new();
    for (index, word) in words.iter().enumerate() {
        if index == 0 {
            out.push_str(&word.to_ascii_lowercase());
        } else {
            out.push_str(&capitalize(word));
        }
    }
    out
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::new();
    out.extend(first.to_uppercase());
    out.extend(chars.flat_map(|ch| ch.to_lowercase()));
    out
}
