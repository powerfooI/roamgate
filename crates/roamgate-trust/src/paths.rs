//! Folder paths as the list and the stores compare them.

/// Without a trailing separator (but the root's).
pub fn normalize(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return path.chars().next().map(String::from).unwrap_or_default();
    }
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        // `C:` alone is the drive's current folder: keep `C:\`.
        return path[..3.min(path.len())].to_owned();
    }
    trimmed.to_owned()
}

/// The parent folder of a normalized path, None at the root.
pub fn parent(path: &str) -> Option<String> {
    let index = path.rfind(['/', '\\'])?;
    if index == 0 {
        return (path.len() > 1).then(|| path[..1].to_owned());
    }
    let parent = &path[..index];
    if parent.len() == 2 && parent.ends_with(':') {
        return (path.len() > 3).then(|| path[..3].to_owned());
    }
    Some(parent.to_owned())
}

/// The path itself, then each folder above it up to the root.
pub fn ancestors(path: &str) -> impl Iterator<Item = String> {
    std::iter::successors(Some(normalize(path)), |each| parent(each))
}

/// Whether `folder` is `path` or one of its parents.
pub fn covers(folder: &str, path: &str) -> bool {
    let folder = normalize(folder);
    ancestors(path).any(|each| each == folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_walks_up() {
        assert_eq!(normalize("/a/b/"), "/a/b");
        assert_eq!(normalize("/"), "/");
        assert_eq!(
            ancestors("/a/b").collect::<Vec<_>>(),
            vec!["/a/b".to_owned(), "/a".to_owned(), "/".to_owned()]
        );
        assert_eq!(
            ancestors("C:\\x\\y").collect::<Vec<_>>(),
            vec!["C:\\x\\y".to_owned(), "C:\\x".to_owned(), "C:\\".to_owned()]
        );
    }

    #[test]
    fn a_folder_covers_itself_and_below_only() {
        assert!(covers("/a", "/a"));
        assert!(covers("/a/", "/a/b/c"));
        assert!(!covers("/a/b", "/a"));
        assert!(!covers("/a/b", "/a/bc"));
    }
}
