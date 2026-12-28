use std::path::{Component, Path, PathBuf};
/// The Shell can hide extensions. Never guess between multiple matching files.
pub fn resolve(folder: &Path, label: &str) -> Option<PathBuf> {
    if !folder.is_absolute()
        || label.contains(['/', '\\', ':', '\0'])
        || !matches!(
            Path::new(label).components().next(),
            Some(Component::Normal(_))
        )
    {
        return None;
    }
    let direct = folder.join(label);
    if direct.exists() {
        return Some(direct);
    }
    let mut found = None;
    for (n, entry) in folder.read_dir().ok()?.enumerate() {
        if n >= 4096 {
            return None;
        }
        let path = entry.ok()?.path();
        if path.file_stem() == Some(label.as_ref()) && path.is_file() {
            if found.is_some() {
                return None;
            }
            found = Some(path);
        }
    }
    found
}
#[test]
fn hidden_extensions() {
    let dir = std::env::temp_dir().join(format!("rustlook-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let a = dir.join("demo.rs");
    std::fs::write(&a, "").unwrap();
    assert_eq!(resolve(&dir, "demo"), Some(a.clone()));
    std::fs::write(dir.join("demo.txt"), "").unwrap();
    assert_eq!(resolve(&dir, "demo"), None);
    assert_eq!(resolve(&dir, "demo.rs"), Some(a));
    assert_eq!(resolve(&dir, ".."), None);
    std::fs::remove_dir_all(dir).unwrap();
}
