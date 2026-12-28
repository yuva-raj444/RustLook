use super::*;
use crate::pipeline::{Latest, Lru, Ticket};
use std::{
    sync::{Arc, Mutex},
    time::SystemTime,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
#[derive(Clone)]
pub enum Ready {
    Draft(Picture),
    DraftText(Arc<str>),
    Picture(Picture),
    Page(Picture, u32),
    Text(Arc<str>),
    Rich(Arc<str>, Arc<str>),
    Media(bool),
    Shell(Arc<str>, Option<Picture>, Option<shell::Prepared>),
}
impl Ready {
    fn bytes(&self) -> usize {
        match self {
            Self::Picture(p) | Self::Page(p, _) => p.bytes(),
            Self::Text(t) => t.len(),
            Self::Rich(r, s) => r.len() + s.len(),
            _ => usize::MAX,
        }
    }
    fn text(s: String) -> Self {
        Self::Text(s.into())
    }
}
type Key = (PathBuf, SystemTime, u64, (i32, i32), u32);
type Cache = Arc<Mutex<Lru<Key, Ready>>>;
struct Job {
    path: PathBuf,
    max: (i32, i32),
    page: u32,
    cache: Cache,
}
pub struct Loader {
    queue: Latest<Job, Ready>,
    cache: Cache,
}
impl Loader {
    pub fn new(notify: fn()) -> Self {
        Self {
            queue: Latest::new(
                2,
                || unsafe {
                    let _ = RoInitialize(RO_INIT_MULTITHREADED);
                },
                notify,
                |j, t| unsafe { load(j, t) },
            ),
            cache: Self::fresh(),
        }
    }
    fn fresh() -> Cache {
        let mib = std::env::var("RUSTLOOK_CACHE_MB")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(24)
            .min(96);
        Arc::new(Mutex::new(Lru::new(mib << 20)))
    }
    pub fn request(&self, path: PathBuf, max: (i32, i32), page: u32) {
        self.queue.set(Some(Job {
            path,
            max,
            page,
            cache: self.cache.clone(),
        }))
    }
    pub fn close(&mut self) {
        self.queue.set(None);
        self.cache = Self::fresh()
    }
    pub fn take(&self) -> Option<Ready> {
        self.queue.take()
    }
}
unsafe fn load(job: Job, t: &Ticket<Job, Ready>) {
    let Job {
        path,
        max,
        page,
        cache,
    } = job;
    let meta = path.metadata().ok();
    let key = meta
        .as_ref()
        .filter(|m| m.is_file())
        .and_then(|m| Some((path.clone(), m.modified().ok()?, m.len(), max, page)));
    if let Some(hit) = key.as_ref().and_then(|k| cache.lock().unwrap().get(k)) {
        t.publish(hit);
        return;
    }
    if t.cancelled() {
        return;
    }
    let ext = extension(&path);
    let kind = kind_of(&path, meta.as_ref().is_some_and(|m| m.is_dir()));
    if page == 0
        && matches!(kind, Kind::Image | Kind::Pdf | Kind::Video)
        && meta.as_ref().is_some_and(|m| m.len() > 512 * 1024)
    {
        if let Ok(pic) = image::thumbnail(&path, max, true) {
            t.publish(Ready::Draft(pic))
        }
    }
    if t.cancelled() {
        return;
    }
    let result = match kind {
        Kind::Folder => Some(Ready::text(text::folder(&path))),
        Kind::Text => text::file(&path).map(Ready::text),
        Kind::Archive => if matches!(ext.as_str(), "rar" | "cbr") {
            crate::extra::rar(&path)
        } else if ext == "7z" {
            crate::extra::seven(&path)
        } else {
            text::archive(&path).ok()
        }
        .map(Ready::text),
        Kind::Image => if ext == "svg" {
            image::vector(&path, max)
        } else {
            image::load_file(&path, max, &|| t.cancelled()).ok()
        }
        .map(Ready::Picture),
        Kind::Document => text::file(&path).map(|s| {
            Ready::Rich(
                crate::document::render(&s, matches!(ext.as_str(), "md" | "markdown" | "mdown"))
                    .into(),
                s.into(),
            )
        }),
        Kind::Pdf => pdf::render(&path, page, max)
            .ok()
            .map(|(p, n)| Ready::Page(p, n)),
        Kind::Video | Kind::Audio => {
            // Avoid opening a player for every item while holding an arrow key.
            if !t.settle(std::time::Duration::from_millis(55)) {
                return;
            }
            Some(Ready::Media(kind == Kind::Video))
        }
        Kind::Other => match ext.as_str() {
            "ttf" | "otf" | "ttc" => crate::extra::font(&path).map(Ready::text),
            "odt" | "ods" | "odp" | "docx" | "docm" | "pptx" | "pptm" | "xlsx" | "xlsm" => None,
            _ => text::file(&path)
                .filter(|s| {
                    !s.contains('\u{fffd}')
                        && !s
                            .chars()
                            .take(1024)
                            .any(|c| c.is_control() && !c.is_whitespace())
                })
                .map(Ready::text),
        },
    };
    if t.cancelled() {
        return;
    }
    if let Some(value) = result {
        let bytes = value.bytes();
        if let Some(key) = key.filter(|_| bytes <= 12 << 20) {
            cache.lock().unwrap().put(key, value.clone(), bytes)
        }
        t.publish(value);
        return;
    }
    let office = matches!(
        ext.as_str(),
        "odt" | "ods" | "odp" | "docx" | "docm" | "pptx" | "pptm" | "xlsx" | "xlsm"
    );
    let fallback = if office {
        crate::office::preview(&path)
    } else {
        None
    };
    if t.cancelled() {
        return;
    }
    if let Some(ref body) = fallback {
        t.publish(Ready::DraftText(body.as_str().into()));
        // Only initialize expensive UI-bound shell handlers after navigation settles.
        if !t.settle(std::time::Duration::from_millis(150)) {
            return;
        }
    }
    let thumb = if fallback.is_none() {
        image::thumbnail(&path, max, false).ok()
    } else {
        None
    };
    let summary = fallback.unwrap_or_else(|| {
        format!(
            "{}\n\nFirst bytes • hexadecimal and ASCII\n\n{}",
            text::details(&path),
            crate::extra::binary(&path)
        )
    });
    if t.cancelled() {
        return;
    }
    let prepared = Handler::prepare(&path).ok();
    t.publish(Ready::Shell(summary.into(), thumb, prepared))
}

#[test]
fn switch_between_text_image_and_archive() {
    use std::time::{Duration, Instant};
    let mut loader = Loader::new(|| {});
    let file =
        std::env::temp_dir().join(format!("rustlook-native-test-{}.svg", std::process::id()));
    std::fs::write(&file,r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><circle cx="8" cy="8" r="6"/></svg>"#).unwrap();
    let request = |path: PathBuf| {
        loader.request(path, (800, 600), 0);
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(r) = loader.take() {
                return r;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    assert!(matches!(request("Cargo.toml".into()), Ready::Text(_)));
    assert!(matches!(request(file.clone()), Ready::Picture(_)));
    assert!(matches!(request("sample.7z".into()), Ready::Text(_)));
    assert!(matches!(request(file.clone()), Ready::Picture(_)));
    loader.close();
    std::fs::remove_file(file).unwrap();
}
