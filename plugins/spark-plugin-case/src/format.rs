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
            text: join_upper(&parts, '_'),
        },
        Style {
            key: "title",
            subtitle: "Title Case",
            badge: "title",
            text: join_title(&parts, ' '),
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
            text: join_upper(&parts, ' '),
        },
    ]
}

fn camel(words: &[&str]) -> String {
    let mut out = String::with_capacity(words.iter().map(|w| w.len()).sum());
    for (index, word) in words.iter().enumerate() {
        if index == 0 {
            out.extend(word.chars().flat_map(char::to_lowercase));
        } else {
            push_capitalized(&mut out, word);
        }
    }
    out
}

fn join_upper(words: &[&str], sep: char) -> String {
    let mut out = String::with_capacity(
        words.iter().map(|w| w.len()).sum::<usize>() + words.len().saturating_sub(1),
    );
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            out.push(sep);
        }
        out.extend(word.chars().flat_map(char::to_uppercase));
    }
    out
}

fn join_title(words: &[&str], sep: char) -> String {
    let mut out = String::with_capacity(
        words.iter().map(|w| w.len()).sum::<usize>() + words.len().saturating_sub(1),
    );
    for (index, word) in words.iter().enumerate() {
        if index > 0 {
            out.push(sep);
        }
        push_capitalized(&mut out, word);
    }
    out
}

fn capitalize(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    push_capitalized(&mut out, word);
    out
}

fn push_capitalized(out: &mut String, word: &str) {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return;
    };
    out.extend(first.to_uppercase());
    out.extend(chars.flat_map(char::to_lowercase));
}
