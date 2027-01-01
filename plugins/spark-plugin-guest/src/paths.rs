use std::path::{Path, PathBuf};

pub fn non_clobber_path(directory: &Path, stem: &str, extension: Option<&str>) -> PathBuf {
    non_clobber_path_in(directory, stem, extension, path_occupied)
}

pub fn non_clobber_path_in(
    directory: &Path,
    stem: &str,
    extension: Option<&str>,
    occupied: impl Fn(&Path) -> bool,
) -> PathBuf {
    let stem = {
        let trimmed = stem.trim();
        if trimmed.is_empty() { "file" } else { trimmed }
    };
    let extension = extension
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.trim_start_matches('.'));
    let first = indexed_name(directory, stem, extension, 1);
    if !occupied(&first) {
        return first;
    }
    let mut index = 2u32;
    loop {
        let candidate = indexed_name(directory, stem, extension, index);
        if !occupied(&candidate) || index >= 10_000 {
            return candidate;
        }
        index += 1;
    }
}

fn indexed_name(directory: &Path, stem: &str, extension: Option<&str>, index: u32) -> PathBuf {
    let base = if index <= 1 {
        stem.to_owned()
    } else {
        format!("{stem} ({index})")
    };
    match extension {
        Some(extension) => directory.join(format!("{base}.{extension}")),
        None => directory.join(base),
    }
}

fn path_occupied(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_occupied_names_and_strips_extension_dot() {
        let dir = Path::new("/tmp/spark");
        let taken = ["/tmp/spark/notes.txt", "/tmp/spark/notes (2).txt"];
        let path = non_clobber_path_in(dir, " notes ", Some(".txt"), |candidate| {
            taken.iter().any(|item| Path::new(item) == candidate)
        });
        assert_eq!(path, PathBuf::from("/tmp/spark/notes (3).txt"));
    }

    #[test]
    fn empty_stem_and_missing_extension_stay_bare() {
        let path = non_clobber_path_in(Path::new("out"), "  ", None, |_| false);
        assert_eq!(path, PathBuf::from("out/file"));
    }

    #[test]
    fn filesystem_helper_avoids_an_existing_file() {
        let dir = std::env::temp_dir().join(format!("spark-non-clobber-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shot.png"), b"x").unwrap();
        let path = non_clobber_path(&dir, "shot", Some("png"));
        assert_eq!(path, dir.join("shot (2).png"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
