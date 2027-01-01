//! Digest result rows.

use spark_plugin_guest::{ResultItem, action_copy, action_exec};

use super::digest::{Algo, Digests, digest_bytes};

pub(super) fn digest_rows(
    digests: &Digests,
    focus: Option<Algo>,
    path: Option<&str>,
) -> Vec<ResultItem> {
    let algos = focus
        .map(|algo| vec![algo])
        .unwrap_or_else(|| super::digest::ALGOS.to_vec());
    algos
        .into_iter()
        .enumerate()
        .map(|(index, algo)| {
            let digest = digests.get(algo).to_owned();
            let mut row = row_item(
                &format!("hash:{}", algo.key()),
                digest.clone(),
                algo.label(),
                Some(algo.label().to_owned()),
                1_800 - index as i64 * 10,
                action_copy(algo.key(), digest),
            );
            if let Some(path) = path {
                row.secondary_actions = vec![action_exec(
                    format!("compute-{}", algo.key()),
                    "Recompute",
                    path,
                )];
                row.path = Some(path.to_owned());
            }
            row
        })
        .collect()
}

pub(super) fn verify_row(expected: &str, digests: &Digests, path: &str) -> ResultItem {
    let matched = digests.matching(expected);
    let (title, subtitle) = match matched {
        Some(algo) => (
            format!("Checksum matches {}", algo.label()),
            digests.get(algo).to_owned(),
        ),
        None => (
            "Checksum does not match".to_owned(),
            format!("expected {expected}"),
        ),
    };
    let mut row = row_item(
        "hash:verify",
        title,
        &subtitle.clone(),
        Some(
            if matched.is_some() {
                "Match"
            } else {
                "Mismatch"
            }
            .to_owned(),
        ),
        2_200,
        action_copy("copy", subtitle),
    );
    row.path = Some(path.to_owned());
    row
}

pub(super) fn text_rows(input: &str, focus: Option<Algo>) -> Vec<ResultItem> {
    digest_rows(&digest_bytes(input.as_bytes()), focus, None)
}

pub(super) fn hint(title: &str, subtitle: &str) -> ResultItem {
    row_item(
        "hash:hint",
        title.to_owned(),
        subtitle,
        None,
        1,
        action_copy("copy", title),
    )
}

pub(super) fn row_item(
    id: &str,
    title: String,
    subtitle: &str,
    badge: Option<String>,
    score: i64,
    primary: spark_plugin_guest::ItemAction,
) -> ResultItem {
    ResultItem {
        id: id.to_owned(),
        title,
        subtitle: subtitle.to_owned(),
        icon_key: "hash".to_owned(),
        badge,
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: Vec::new(),
        control: None,
    }
}
