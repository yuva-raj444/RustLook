//! Text fallback when no native Office handler can preview an Open XML file.
//! Read a bounded subset in memory. Never follow document relationships.
use roxmltree::Document;
use std::{fmt::Write, fs::File, io::Read, path::Path};
use zip::ZipArchive;
fn part(zip: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let file = zip.by_name(name).ok()?;
    if file.size() > 4_194_304 {
        return None;
    }
    let mut xml = String::new();
    file.take(4_194_305).read_to_string(&mut xml).ok()?;
    (xml.len() <= 4_194_304).then_some(xml)
}
fn paragraphs(xml: &str, out: &mut String) -> Option<()> {
    let doc = Document::parse(xml).ok()?;
    for p in doc.descendants().filter(|n| n.has_tag_name("p")) {
        for n in p.descendants().filter(|n| n.is_element()) {
            match n.tag_name().name() {
                "t" => out.push_str(n.text().unwrap_or("")),
                "br" => out.push('\n'),
                "tab" => out.push('\t'),
                _ => {}
            }
        }
        out.push('\n');
        if out.len() > 512 * 1024 {
            break;
        }
    }
    Some(())
}
fn sheet(xml: &str, shared: &[String], out: &mut String) -> Option<()> {
    let doc = Document::parse(xml).ok()?;
    for row in doc
        .descendants()
        .filter(|n| n.has_tag_name("row"))
        .take(1000)
    {
        for cell in row.children().filter(|n| n.has_tag_name("c")).take(100) {
            let raw = cell
                .descendants()
                .find(|n| n.has_tag_name("v") || n.has_tag_name("t"))
                .and_then(|n| n.text())
                .unwrap_or("");
            let value = if cell.attribute("t") == Some("s") {
                raw.parse::<usize>()
                    .ok()
                    .and_then(|i| shared.get(i))
                    .map_or("", String::as_str)
            } else {
                raw
            };
            let _ = write!(out, "{}: {}\t", cell.attribute("r").unwrap_or(""), value);
            if out.len() > 512 * 1024 {
                return Some(());
            }
        }
        out.push('\n');
    }
    Some(())
}
pub fn preview(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let mut out = String::new();
    match ext.as_str() {
        "odt" | "ods" | "odp" => {
            let xml = part(&mut zip, "content.xml")?;
            let doc = Document::parse(&xml).ok()?;
            for node in doc
                .descendants()
                .filter(|n| n.has_tag_name("p") || n.has_tag_name("h"))
            {
                for part in node.descendants().filter(|n| n.is_text()) {
                    out.push_str(part.text().unwrap_or_default());
                }
                out.push('\n');
                if out.len() > 512 * 1024 {
                    break;
                }
            }
        }
        "docx" | "docm" => paragraphs(&part(&mut zip, "word/document.xml")?, &mut out)?,
        "pptx" | "pptm" => {
            for i in 1..=30 {
                let Some(xml) = part(&mut zip, &format!("ppt/slides/slide{i}.xml")) else {
                    break;
                };
                let _ = writeln!(out, "\nSlide {i}\n");
                paragraphs(&xml, &mut out)?;
                if out.len() > 512 * 1024 {
                    break;
                }
            }
        }
        "xlsx" | "xlsm" => {
            let mut shared = Vec::new();
            if let Some(xml) = part(&mut zip, "xl/sharedStrings.xml") {
                let doc = Document::parse(&xml).ok()?;
                for si in doc
                    .descendants()
                    .filter(|n| n.has_tag_name("si"))
                    .take(65536)
                {
                    shared.push(
                        si.descendants()
                            .filter(|n| n.has_tag_name("t"))
                            .filter_map(|n| n.text())
                            .collect(),
                    );
                }
            }
            for i in 1..=8 {
                let Some(xml) = part(&mut zip, &format!("xl/worksheets/sheet{i}.xml")) else {
                    break;
                };
                let _ = writeln!(out, "\nSheet {i}\n");
                sheet(&xml, &shared, &mut out)?;
                if out.len() > 512 * 1024 {
                    break;
                }
            }
        }
        _ => return None,
    }
    (!out.trim().is_empty()).then(|| {
        format!(
            "Office text preview (limited) • {}\n\n{out}",
            path.file_name().unwrap_or_default().to_string_lossy()
        )
    })
}
#[test]
fn office_documents() {
    use std::io::Write;
    for (ext, parts, expected) in [
        ("odt", vec![("content.xml", "<p>Notes</p>")], "Notes"),
        (
            "docx",
            vec![(
                "word/document.xml",
                "<w:p xmlns:w='word'><w:r><w:t>Contract</w:t></w:r></w:p>",
            )],
            "Contract",
        ),
        (
            "pptx",
            vec![(
                "ppt/slides/slide1.xml",
                "<a:p xmlns:a='slides'><a:t>Talk</a:t></a:p>",
            )],
            "Talk",
        ),
        (
            "xlsx",
            vec![
                ("xl/sharedStrings.xml", "<sst><si><t>Profit</t></si></sst>"),
                (
                    "xl/worksheets/sheet1.xml",
                    "<row><c t='s' r='A1'><v>0</v></c></row>",
                ),
            ],
            "A1: Profit",
        ),
    ] {
        let path = std::env::temp_dir().join(format!("rustlook-test-{}.{ext}", std::process::id()));
        let mut zip = zip::ZipWriter::new(File::create_new(&path).unwrap());
        for (part, xml) in parts {
            zip.start_file(part, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(xml.as_bytes()).unwrap();
        }
        drop(zip.finish().unwrap());
        let result = preview(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(result.unwrap().contains(expected));
    }
}
