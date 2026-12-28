//! Platform-independent parsing, kept separate so it can be unit tested anywhere.
use std::io::{self, Read, Seek, SeekFrom};

/// Decodes a text file (UTF-8 or UTF-16 with BOM). Returns `None` for binary data.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    let utf16 = |data: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = data.chunks_exact(2).map(|c| read([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => Some(utf16(rest, u16::from_le_bytes)),
        [0xFE, 0xFF, rest @ ..] => Some(utf16(rest, u16::from_be_bytes)),
        _ if bytes.contains(&0) => None,
        _ => {
            let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            Some(String::from_utf8_lossy(body).into_owned())
        }
    }
}

/// The Windows edit control only breaks lines on CRLF.
pub fn to_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub struct ZipEntry {
    pub name: String,
    pub size: u64,
}

fn le(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .rev()
        .fold(0, |acc, &b| (acc << 8) | u64::from(b))
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

/// Lists a ZIP archive by reading only its central directory (nothing is extracted).
/// Returns the first `limit` entries and the total entry count.
pub fn list_zip<R: Read + Seek>(mut r: R, limit: usize) -> io::Result<(Vec<ZipEntry>, u64)> {
    let len = r.seek(SeekFrom::End(0))?;
    let tail_len = len.min(65_557);
    r.seek(SeekFrom::Start(len - tail_len))?;
    let mut tail = vec![0; tail_len as usize];
    r.read_exact(&mut tail)?;

    let eocd = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| tail[i..].starts_with(b"PK\x05\x06"))
        .ok_or_else(|| bad("not a zip file"))?;
    let mut count = le(&tail[eocd + 10..eocd + 12]);
    let mut offset = le(&tail[eocd + 16..eocd + 20]);

    // ZIP64 archives keep the real values in a second record.
    if (count == 0xFFFF || offset == 0xFFFF_FFFF)
        && eocd >= 20
        && tail[eocd - 20..].starts_with(b"PK\x06\x07")
    {
        r.seek(SeekFrom::Start(le(&tail[eocd - 12..eocd - 4])))?;
        let mut rec = [0; 56];
        r.read_exact(&mut rec)?;
        count = le(&rec[32..40]);
        offset = le(&rec[48..56]);
    }

    r.seek(SeekFrom::Start(offset))?;
    let mut r = io::BufReader::new(r);
    let mut entries = Vec::new();
    for _ in 0..count.min(limit as u64) {
        let mut head = [0; 46];
        r.read_exact(&mut head)?;
        if !head.starts_with(b"PK\x01\x02") {
            return Err(bad("damaged central directory"));
        }
        let mut size = le(&head[24..28]);
        let mut name = vec![0; le(&head[28..30]) as usize];
        r.read_exact(&mut name)?;
        let mut extra = vec![0; le(&head[30..32]) as usize];
        r.read_exact(&mut extra)?;
        r.seek_relative(le(&head[32..34]) as i64)?;

        if size == 0xFFFF_FFFF {
            let mut rest = &extra[..];
            while rest.len() >= 4 {
                let n = (le(&rest[2..4]) as usize).min(rest.len() - 4);
                if le(&rest[..2]) == 1 && n >= 8 {
                    size = le(&rest[4..12]);
                }
                rest = &rest[4 + n..];
            }
        }
        entries.push(ZipEntry {
            name: String::from_utf8_lossy(&name).into_owned(),
            size,
        });
    }
    Ok((entries, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_text_and_rejects_binary() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFhi").unwrap(), "hi");
        assert_eq!(decode_text(b"\xFF\xFEh\0i\0").unwrap(), "hi");
        assert!(decode_text(b"MZ\0\0").is_none());
        assert_eq!(to_crlf("a\nb\r\nc"), "a\r\nb\r\nc");
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(human_size(12), "12 B");
        assert_eq!(human_size(1536), "1.5 KB");
    }

    #[test]
    fn rejects_non_zip() {
        assert!(list_zip(io::Cursor::new(b"hello".to_vec()), 10).is_err());
    }

    /// Set ZIP_SAMPLE to a real archive to check the parser against it.
    #[test]
    fn lists_sample_archive() {
        if let Ok(path) = std::env::var("ZIP_SAMPLE") {
            let (entries, total) = list_zip(std::fs::File::open(path).unwrap(), 10).unwrap();
            assert_eq!(total, 2);
            assert_eq!((entries[0].name.as_str(), entries[0].size), ("a.txt", 5));
        }
    }
}

/// Cap both decompression and listing work when displaying TAR metadata.
pub fn tar_listing(reader: impl Read) -> io::Result<String> {
    use std::fmt::Write;
    let mut tar = tar::Archive::new(reader.take(32 * 1024 * 1024));
    let mut out = String::new();
    for (index, entry) in tar.entries()?.enumerate() {
        if index >= 1000 || out.len() > 512 * 1024 {
            out.push_str("Listing shortened.");
            break;
        }
        let item = match entry {
            Ok(e) => e,
            Err(e) if out.is_empty() => return Err(e),
            Err(_) => {
                out.push_str("Listing incomplete (size limit or damaged archive).");
                break;
            }
        };
        let _ = writeln!(
            out,
            "{:>12}   {}",
            human_size(item.size()),
            item.path()?.display()
        );
    }
    Ok(out)
}
#[test]
fn tar_and_gzip() {
    let mut t = tar::Builder::new(Vec::new());
    let mut h = tar::Header::new_gnu();
    h.set_size(3);
    h.set_mode(0o644);
    h.set_cksum();
    t.append_data(&mut h, "test.txt", &b"abc"[..]).unwrap();
    let bytes = t.into_inner().unwrap();
    let gz = flate2::read::GzEncoder::new(bytes.as_slice(), flate2::Compression::fast());
    assert!(tar_listing(flate2::read::GzDecoder::new(gz))
        .unwrap()
        .contains("test.txt"));
}
