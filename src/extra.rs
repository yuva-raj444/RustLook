use std::{fmt::Write, fs::File, io::Read, path::Path};
pub fn svg(path: &Path, max: (i32, i32)) -> Option<resvg::tiny_skia::Pixmap> {
    use resvg::{tiny_skia, usvg};
    let mut source = String::new();
    File::open(path)
        .ok()?
        .take(2_097_153)
        .read_to_string(&mut source)
        .ok()?;
    if source.len() > 2_097_152 {
        return None;
    }
    let mut opts = usvg::Options::default();
    opts.image_href_resolver.resolve_string = Box::new(|_, _| None);
    opts.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_str(&source, &opts).ok()?;
    let size = tree.size();
    let scale = (max.0 as f32 / size.width())
        .min(max.1 as f32 / size.height())
        .min(8.);
    let mut pixels = tiny_skia::Pixmap::new(
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    )?;
    pixels.fill(tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Some(pixels)
}
pub fn seven(path: &Path) -> Option<String> {
    use sevenz_rust2::{Archive, Password};
    let archive =
        Archive::read_with_memory_limit(&mut File::open(path).ok()?, &Password::empty(), 16384)
            .ok()?;
    let mut s = format!("7-Zip   •   {} entries\n\n", archive.files.len());
    for entry in archive.files.iter().take(1000) {
        let _ = writeln!(
            s,
            "{:>12}   {}",
            crate::formats::human_size(entry.size()),
            entry.name()
        );
        if s.len() > 512 * 1024 {
            break;
        }
    }
    Some(s)
}
pub fn font(path: &Path) -> Option<String> {
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(16 << 20)
        .read_to_end(&mut data)
        .ok()?;
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    let mut s = format!(
        "Font   •   {} glyphs   •   {} units per em\n\n",
        face.number_of_glyphs(),
        face.units_per_em()
    );
    for id in [4, 1, 2, 5, 8, 9, 13] {
        if let Some(t) = face
            .names()
            .into_iter()
            .filter(|n| n.name_id == id)
            .find_map(|n| n.to_string())
        {
            let _ = writeln!(s, "{t}\n");
        }
    }
    Some(s)
}
pub fn binary(path: &Path) -> String {
    let mut buf = [0; 512];
    let n = File::open(path)
        .and_then(|mut f| f.read(&mut buf))
        .unwrap_or(0);
    let mut s = String::new();
    for (i, row) in buf[..n].chunks(16).enumerate() {
        let _ = write!(s, "{:08X}  ", i * 16);
        for b in row {
            let _ = write!(s, "{b:02X} ");
        }
        for _ in row.len()..16 {
            s.push_str("   ")
        }
        s.push(' ');
        for b in row {
            s.push(if b.is_ascii_graphic() {
                *b as char
            } else {
                '.'
            })
        }
        s.push('\n');
    }
    s
}
#[test]
fn svg_and_binary() {
    let p = std::env::temp_dir().join(format!("rustlook-{}.svg", std::process::id()));
    std::fs::write(&p,r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><rect width="32" height="16" fill="red"/></svg>"#).unwrap();
    let pic = svg(&p, (64, 64)).unwrap();
    assert_eq!((pic.width(), pic.height()), (64, 32));
    assert_eq!(&pic.data()[..4], &[255, 0, 0, 255]);
    assert!(binary(&p).contains("3C 73 76 67"));
    std::fs::remove_file(p).unwrap()
}

pub fn rar(path: &Path) -> Option<String> {
    let mut limits = rar_reader::Limits::default();
    limits.max_memory = 16 << 20;
    limits.max_entries = 20000;
    limits.sfx_search = 0;
    let archive = rar_reader::Archive::with_limits(File::open(path).ok()?, limits).ok()?;
    let mut s = format!("RAR   •   {} entries\n\n", archive.entries().len());
    for entry in archive.entries().iter().take(1000) {
        let _ = writeln!(
            s,
            "{:>12}   {}",
            crate::formats::human_size(entry.size),
            entry.name
        );
        if s.len() > 512 * 1024 {
            break;
        }
    }
    Some(s)
}
#[test]
fn archive_headers() {
    let file = Path::new("sample.7z");
    assert!(seven(file).unwrap().contains("sample.zip"));
    assert!(rar(file).is_none());
    assert!(seven(Path::new("sample.zip")).is_none());
}
