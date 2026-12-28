//! Chooses a viewer for a file and owns whatever is currently on screen.
pub(crate) mod bar;
pub(crate) mod scroll;
pub use bar::Action;
mod image;
mod loader;
pub use loader::{Loader, Ready};
mod media;
mod pdf;
mod reader;
mod shell;
mod text;

use self::{image::Picture, media::Media, shell::Handler};
use std::path::{Path, PathBuf};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::*,
        UI::{Controls::EM_SETLIMITTEXT, HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};

const IMAGES: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "bmp", "gif", "tif", "tiff", "ico", "webp", "heic", "avif",
    "jxr", "dds", "svg", "heif", "wdp", "dng", "arw", "cr2", "cr3", "nef", "orf", "rw2", "raf",
    "pef", "srw", "jpe", "cur", "jxl",
];
const VIDEOS: &[&str] = &[
    "mp4", "m4v", "mov", "avi", "wmv", "mkv", "webm", "3g2", "mpeg", "mpg", "m2ts", "mts", "asf",
    "mpe", "ogv", "3gp",
];
const AUDIO: &[&str] = &[
    "mp3", "wav", "m4a", "aac", "flac", "wma", "ogg", "aif", "aiff", "oga", "m4b", "ac3", "mid",
    "midi", "amr", "opus",
];
const ARCHIVES: &[&str] = &[
    "zip", "jar", "apk", "nupkg", "tar", "tgz", "gz", "epub", "7z", "rar", "cbr", "cbz", "xpi",
    "vsix", "whl", "aab", "ipa", "msix", "appx", "kmz", "war",
];
const TEXT: &[&str] = &[
    "txt", "md", "log", "csv", "tsv", "json", "xml", "yaml", "yml", "toml", "ini", "cfg", "conf",
    "rs", "c", "h", "cpp", "hpp", "cs", "java", "kt", "go", "py", "rb", "php", "js", "mjs", "ts",
    "jsx", "tsx", "html", "htm", "css", "scss", "sql", "sh", "bat", "cmd", "ps1", "iss",
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Document,
    Folder,
    Image,
    Video,
    Audio,
    Pdf,
    Archive,
    Text,
    Other,
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn kind_of(path: &Path, directory: bool) -> Kind {
    let ext = extension(path);
    let ext = ext.as_str();
    if directory {
        Kind::Folder
    } else if IMAGES.contains(&ext) {
        Kind::Image
    } else if VIDEOS.contains(&ext) {
        Kind::Video
    } else if AUDIO.contains(&ext) {
        Kind::Audio
    } else if ext == "pdf" {
        Kind::Pdf
    } else if ARCHIVES.contains(&ext) {
        Kind::Archive
    } else if matches!(ext, "md" | "markdown" | "mdown" | "htm" | "html" | "xhtml") {
        Kind::Document
    } else if TEXT.contains(&ext) {
        Kind::Text
    } else {
        Kind::Other
    }
}

enum Content {
    Empty,
    /// Shown in the shared text box.
    Text,
    Picture(Picture),
    Pdf {
        pages: u32,
        picture: Picture,
    },
    Media(Media),
    Handler(Handler),
    Reader(reader::Reader),
}

pub struct Preview {
    window: HWND,
    edit: HWND,
    pub scrolling: Option<scroll::Scroll>,
    pending_code: Option<std::sync::Arc<str>>,
    font: HFONT,
    content: Content,
    mode: Action,
    pub pinned: bool,
    hover: Option<Action>,
    pub zoom: f32,
    pan: (i32, i32),
    pub drag: Option<(i32, i32)>,
    pub filename: String,
    pub loading: bool,
    pub phase: u8,
    kind: String,
    lines: usize,
    pub page: u32,
}

impl Preview {
    pub unsafe fn new(window: HWND) -> Result<Self> {
        bar::install(window);
        let style = WS_CHILD
            | WS_VSCROLL
            | WS_HSCROLL
            | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL | ES_AUTOHSCROLL) as u32);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!(""),
            style,
            0,
            0,
            0,
            0,
            Some(window),
            None,
            None,
            None,
        )?;
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(4 << 20)), None);
        let height = -(14 * GetDpiForWindow(window) as i32 / 96);
        let font = CreateFontW(
            height,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            FF_MODERN.0 as u32,
            w!("Consolas"),
        );
        SendMessageW(
            edit,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
        Ok(Self {
            window,
            edit,
            scrolling: None,
            pending_code: None,
            font,
            content: Content::Empty,
            mode: Action::Read,
            pinned: false,
            hover: None,
            zoom: 1.,
            pan: (0, 0),
            drag: None,
            filename: String::new(),
            loading: false,
            phase: 0,
            kind: String::new(),
            lines: 0,
            page: 0,
        })
    }

    pub unsafe fn swap(&mut self, path: &Path, ready: Ready) {
        self.kind = extension(path)
            .chars()
            .take(6)
            .collect::<String>()
            .to_ascii_uppercase();
        if self.kind.is_empty() {
            self.kind = "FILE".into()
        }
        if !matches!(
            (&self.content, &ready),
            (Content::Pdf { .. }, Ready::Page(..))
        ) {
            self.zoom = 1.;
        }
        self.pan = (0, 0);
        self.drag = None;
        if self.scrolling.take().is_some() {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        }
        self.pending_code = None;
        let old = std::mem::replace(&mut self.content, Content::Empty);
        if !matches!(ready, Ready::Text(_) | Ready::DraftText(_)) {
            let _ = ShowWindow(self.edit, SW_HIDE);
        }
        if let Ready::Rich(_, s) | Ready::Text(s) | Ready::DraftText(s) = &ready {
            self.lines = s.lines().count();
            if matches!(ready, Ready::Rich(..)) {
                self.pending_code = Some(s.clone());
            }
        }
        let reader = match old {
            Content::Reader(view) if matches!(ready, Ready::Rich(..)) => Some(view),
            previous => {
                drop(previous);
                None
            }
        };
        let next = match ready {
            Ready::Text(t) | Ready::DraftText(t) => self.show_text(&t),
            Ready::Rich(r, s) => reader::Reader::reuse(self.window, r, reader)
                .map(Content::Reader)
                .or_else(|| self.show_text(&s)),
            Ready::Draft(pic) | Ready::Picture(pic) => Some(Content::Picture(pic)),
            Ready::Page(picture, pages) => Some(Content::Pdf { pages, picture }),
            Ready::Media(video) => Media::open(self.window, path, video)
                .ok()
                .map(Content::Media)
                .or_else(|| Handler::open(self.window, path).ok().map(Content::Handler))
                .or_else(|| {
                    self.show_text(
                        "No compatible media codec. Press Enter in Explorer to open this file.",
                    )
                }),
            Ready::Shell(info, pic, prepared) => Handler::attach(self.window, path, prepared)
                .ok()
                .map(Content::Handler)
                .or_else(|| pic.map(Content::Picture))
                .or_else(|| self.show_text(&info)),
        };
        self.content = next.unwrap_or(Content::Empty);
        self.layout();
    }
    pub unsafe fn silence(&mut self) {
        if let Content::Media(m) = &mut self.content {
            m.pause()
        }
    }
    pub fn pages(&self) -> Option<u32> {
        match self.content {
            Content::Pdf { pages, .. } => Some(pages),
            _ => None,
        }
    }
    unsafe fn set_text(&self, text: &str) {
        let wide = crate::util::wide(&crate::formats::to_crlf(text));
        let _ = SetWindowTextW(self.edit, windows::core::PCWSTR(wide.as_ptr()));
    }
    unsafe fn show_text(&self, text: &str) -> Option<Content> {
        self.set_text(text);
        let _ = ShowWindow(self.edit, SW_SHOWNA);
        Some(Content::Text)
    }

    pub unsafe fn placeholder(&mut self, name: String) {
        let pinned = self.pinned;
        self.clear();
        self.pinned = pinned;
        self.filename = name;
        self.kind.clear();
    }
    pub unsafe fn clear(&mut self) {
        self.loading = false;
        self.filename.clear();
        self.content = Content::Empty;
        self.pinned = false;
        self.hover = None;
        self.drag = None;
        if self.scrolling.take().is_some() {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
        }
        self.pending_code = None;

        let _ = ShowWindow(self.edit, SW_HIDE);
        let _ = SetWindowTextW(self.edit, w!(""));
    }

    fn client(&self) -> RECT {
        let mut rect = RECT::default();
        unsafe {
            let _ = GetClientRect(self.window, &mut rect);
        }
        rect
    }

    pub unsafe fn refresh_theme(&mut self, id: Option<u32>) {
        bar::apply(self.window, id);
        if let Content::Reader(view) = &self.content {
            view.recolor();
        }
        let _ = InvalidateRect(Some(self.edit), None, true);
        let _ = InvalidateRect(Some(self.window), None, false);
    }
    pub unsafe fn layout(&mut self) {
        let area = self.body();
        let (a, b) = self.panes();
        if matches!(self.content, Content::Text | Content::Reader(_)) {
            if matches!(self.content, Content::Reader(_)) && self.mode != Action::Read {
                if let Some(s) = self.pending_code.take() {
                    self.set_text(&s);
                }
            }
            scroll::place(self.edit, self.window, a, true);
        }
        match &mut self.content {
            Content::Reader(view) => {
                scroll::place(view.0, self.window, b, false);
                let _ = ShowWindow(
                    view.0,
                    if self.mode == Action::Code {
                        SW_HIDE
                    } else {
                        SW_SHOWNA
                    },
                );
                let _ = ShowWindow(
                    self.edit,
                    if self.mode == Action::Read {
                        SW_HIDE
                    } else {
                        SW_SHOWNA
                    },
                );
            }
            Content::Media(m) => m.resize(area),
            Content::Handler(handler) => handler.resize(area),
            _ => {}
        }
    }
    pub fn graphic(&self) -> bool {
        matches!(self.content, Content::Picture(_) | Content::Pdf { .. })
    }
    pub unsafe fn action(&mut self, a: Action) {
        use Action::*;
        match a {
            Read | Code | Split if matches!(self.content, Content::Reader(_)) => {
                self.mode = a;
                self.layout();
            }
            Pin => self.pinned = !self.pinned,
            More | Less | Fit if self.graphic() => {
                self.zoom = match a {
                    More => (self.zoom * 1.25).min(8.),
                    Less => (self.zoom / 1.25).max(0.25),
                    _ => 1.,
                };
                if self.zoom <= 1. {
                    self.pan = (0, 0)
                }
            }
            Play => self.click(),
            _ => return,
        }
        let _ = InvalidateRect(Some(self.window), None, false);
    }
    pub unsafe fn motion(&mut self, x: i32, y: i32) {
        if let Some((oldx, oldy)) = self.drag {
            self.pan.0 += x - oldx;
            self.pan.1 += y - oldy;
            self.drag = Some((x, y));
            let _ = InvalidateRect(Some(self.window), None, false);
            return;
        }
        let h = self.hit(x, y);
        if h.is_some() {
            if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                SetCursor(Some(hand));
            }
        }
        if h != self.hover {
            self.hover = h;
            if self.graphic() {
                let pill = self.pill();
                let _ = InvalidateRect(Some(self.window), Some(&pill), false);
            }
            let r = bar::rect(0, 0, self.client().right, self.body().top);
            let _ = InvalidateRect(Some(self.window), Some(&r), false);
        }
    }
    pub unsafe fn paint(&self, dc: HDC) {
        let area = self.body();
        let d = self.dpi();
        bar::fill(dc, self.client(), bar::BASE, 0);

        bar::fill(dc, area, bar::CODE, 0);
        self.paint_bars(dc);
        let state = SaveDC(dc);
        IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
        match &self.content {
            Content::Picture(pic) | Content::Pdf { picture: pic, .. } => {
                if RectVisible(dc, &area).as_bool() {
                    pic.draw(dc, area, d, self.zoom, self.pan)
                }
            }
            Content::Media(media) if !media.has_video() => {
                let mid = (area.top + area.bottom) / 2;
                let p = |n| bar::px(d, n);
                let x = (area.left + area.right) / 2;
                for (i, value) in [8, 18, 29, 15, 45, 27, 58, 31, 18, 39, 29, 15, 9]
                    .into_iter()
                    .enumerate()
                {
                    bar::fill(
                        dc,
                        bar::rect(
                            x + (i as i32 - 6) * p(10),
                            mid - p(value) / 2 - p(22),
                            p(5),
                            p(value),
                        ),
                        0x88e6c6,
                        p(2),
                    );
                }
                bar::label(
                    dc,
                    bar::rect(area.left, mid + p(20), area.right - area.left, p(32)),
                    if media.paused() {
                        "Paused   •   Click to play"
                    } else {
                        "Playing   •   Click to pause"
                    },
                    bar::INK,
                    p(15),
                    true,
                );
            }
            _ => {}
        }
        let _ = RestoreDC(dc, state);
        self.chrome(dc);
    }
    pub unsafe fn color(dc: HDC) -> isize {
        SetTextColor(dc, bar::rgb(bar::INK));
        SetBkColor(dc, bar::rgb(bar::CODE));
        SetDCBrushColor(dc, bar::rgb(bar::CODE));
        GetStockObject(DC_BRUSH).0 as isize
    }
    /// Delay before the next animation frame, for animated GIFs.
    pub fn frame_delay(&self) -> Option<u32> {
        match &self.content {
            Content::Picture(p) => p.delay(),
            _ => None,
        }
    }

    pub unsafe fn next_frame(&mut self) -> Option<u32> {
        let Content::Picture(picture) = &mut self.content else {
            return None;
        };
        picture.advance();
        let _ = InvalidateRect(Some(self.window), None, false);
        picture.delay()
    }

    pub unsafe fn click(&mut self) {
        if let Content::Media(media) = &mut self.content {
            media.toggle();
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.font.into());
        }
    }
}

#[test]
fn document_modes_keep_both_controls_and_source() {
    unsafe {
        let parent = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            860,
            540,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let mut p = Preview::new(parent).unwrap();
        for (name, source, md) in [
            ("hello.md", "# Heading\n\n**Bold**", true),
            ("hello.html", "<h1>Heading</h1><b>Bold</b>", false),
        ] {
            p.swap(
                Path::new(name),
                Ready::Rich(crate::document::render(source, md).into(), source.into()),
            );
            let Content::Reader(ref r) = p.content else {
                panic!("RichEdit unavailable")
            };
            let rich = r.0;
            let shown = |h| GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
            for (mode, edit_on, reader_on) in [
                (Action::Code, true, false),
                (Action::Read, false, true),
                (Action::Split, true, true),
            ] {
                p.action(mode);
                assert_eq!(shown(p.edit), edit_on);
                assert_eq!(shown(rich), reader_on);
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(p.edit, &mut buf);
            assert_eq!(
                String::from_utf16_lossy(&buf[..n as usize]).replace('\r', ""),
                source
            );
            let mut l = RECT::default();
            let mut r = RECT::default();
            GetWindowRect(p.edit, &mut l).unwrap();
            GetWindowRect(rich, &mut r).unwrap();
            assert!(l.right < r.left && r.right > r.left);
        }
        p.clear();
        drop(p);
        DestroyWindow(parent).unwrap();
    }
}
