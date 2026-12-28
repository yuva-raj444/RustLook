//! Text for the text box: file contents, folder and archive listings, file details.
use crate::formats::{decode_text, human_size, list_zip};
use std::{fmt::Write, fs, io, io::Read, path::Path};

const MAX_BYTES: u64 = 512 * 1024;
const MAX_ENTRIES: usize = 1000;

/// Contents of a text file, or `None` if it looks binary.
pub fn file(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    let truncated = bytes.len() as u64 == MAX_BYTES;
    let mut text = decode_text(&bytes)?;
    if truncated {
        text.push_str("\n\n... (preview shortened)");
    }
    Some(text)
}

pub fn folder(path: &Path) -> String {
    let Ok(entries) = fs::read_dir(path) else {
        return "This folder cannot be opened.".into();
    };
    let mut rows: Vec<(bool, String, u64)> = entries
        .flatten()
        .take(MAX_ENTRIES)
        .map(|e| {
            let meta = e.metadata().ok();
            (
                meta.as_ref().is_some_and(|m| m.is_dir()),
                e.file_name().to_string_lossy().into_owned(),
                meta.map_or(0, |m| m.len()),
            )
        })
        .collect();
    // Folders first, then by name.
    rows.sort_by_cached_key(|(dir, name, _)| (!dir, name.to_lowercase()));

    let mut out = format!("{} items shown (limit {MAX_ENTRIES})\n\n", rows.len());
    for (dir, name, size) in rows {
        let size = if dir {
            "<folder>".into()
        } else {
            human_size(size)
        };
        let _ = writeln!(out, "{size:>12}   {name}");
    }
    out
}

pub fn archive(path: &Path) -> io::Result<String> {
    let name = path.to_string_lossy().to_ascii_lowercase();
    if name.ends_with(".tar") {
        return crate::formats::tar_listing(fs::File::open(path)?);
    }
    if name.ends_with(".tgz") || name.ends_with(".tar.gz") {
        return crate::formats::tar_listing(flate2::read::GzDecoder::new(fs::File::open(path)?));
    }
    if name.ends_with(".gz") {
        let gz = flate2::read::GzDecoder::new(fs::File::open(path)?);
        let mut data = Vec::new();
        gz.take(MAX_BYTES).read_to_end(&mut data)?;
        return Ok(decode_text(&data).unwrap_or_else(|| details(path)));
    }
    let (entries, total) = list_zip(fs::File::open(path)?, MAX_ENTRIES)?;
    let mut out = format!("{total} entries\n\n");
    for entry in entries {
        let _ = writeln!(out, "{:>12}   {}", human_size(entry.size), entry.name);
    }
    Ok(out)
}

pub fn details(path: &Path) -> String {
    let size = fs::metadata(path).map_or(0, |m| m.len());
    format!("{}\n\nSize: {}", path.display(), human_size(size))
}
