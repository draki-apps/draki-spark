//! Tab-separated `docker ps` and `docker images` parsers.

use crate::model::{
    ContainerRow, ImageRow, image_reference, is_container_target, normalize_image_id,
    sanitize_display, short_id,
};

pub(crate) fn parse_container_listing(text: &str) -> Vec<ContainerRow> {
    text.lines().filter_map(parse_container_line).collect()
}

pub(crate) fn parse_image_listing(text: &str) -> Vec<ImageRow> {
    text.lines().filter_map(parse_image_line).collect()
}

fn parse_container_line(line: &str) -> Option<ContainerRow> {
    let fields = split_fields(line)?;
    if fields.len() < 6 {
        return None;
    }
    let id = sanitize_display(&fields[0]);
    let name = sanitize_display(&fields[1]);
    if id.is_empty() || name.is_empty() || id.eq_ignore_ascii_case("container id") {
        return None;
    }
    Some(ContainerRow {
        id,
        name,
        image: sanitize_display(&fields[2]),
        state: sanitize_display(&fields[3]),
        status: sanitize_display(&fields[4]),
        ports: sanitize_display(&fields[5..].join("\t")),
    })
}

fn parse_image_line(line: &str) -> Option<ImageRow> {
    let fields = split_fields(line)?;
    if fields.len() < 5 {
        return None;
    }
    let id = sanitize_display(&fields[0]);
    let repository = sanitize_display(&fields[1]);
    let tag = sanitize_display(&fields[2]);
    if id.is_empty() || id.eq_ignore_ascii_case("image id") {
        return None;
    }
    let reference = image_reference(&id, &repository, &tag)?;
    Some(ImageRow {
        id,
        repository,
        tag,
        size: sanitize_display(&fields[3]),
        created: sanitize_display(&fields[4]),
        reference,
    })
}

fn split_fields(line: &str) -> Option<Vec<String>> {
    // Preserve trailing tabs so an empty ports column still counts as a field.
    let line = line.trim_end_matches(['\r', '\n']).trim_matches(' ');
    if line.is_empty() {
        return None;
    }
    let fields: Vec<String> = if line.contains('\t') {
        line.split('\t')
            .map(|field| field.trim().to_owned())
            .collect()
    } else if line.contains("\\t") {
        line.split("\\t")
            .map(|field| field.trim().to_owned())
            .collect()
    } else {
        return None;
    };
    Some(fields)
}

pub(crate) fn is_running(state: &str) -> bool {
    state.trim().eq_ignore_ascii_case("running")
}

pub(crate) fn state_rank(state: &str) -> u8 {
    match state.trim().to_ascii_lowercase().as_str() {
        "running" => 0,
        "paused" | "restarting" => 1,
        _ => 2,
    }
}

pub(crate) fn state_badge(state: &str) -> String {
    match state.trim().to_ascii_lowercase().as_str() {
        "running" => "Running".to_owned(),
        "paused" => "Paused".to_owned(),
        "exited" | "dead" | "removing" => "Exited".to_owned(),
        "restarting" => "Restarting".to_owned(),
        "created" => "Created".to_owned(),
        "" => "Exited".to_owned(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                None => "Exited".to_owned(),
            }
        }
    }
}

pub(crate) fn action_target(row: &ContainerRow) -> String {
    if is_container_target(&row.name) {
        return row.name.clone();
    }
    let id = normalize_image_id(&row.id);
    if is_container_target(&id) {
        return id;
    }
    short_id(&row.id)
}
