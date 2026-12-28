// Fit small images to a useful reading size without stretching either axis.
pub fn fit(w: i32, h: i32, vw: i32, vh: i32, dpi: i32) -> f32 {
    let target = (256. * dpi as f32 / 96.).min(0.7 * vw.min(vh) as f32);
    let limit = (target / w.max(h) as f32).max(1.);
    (vw as f32 / w as f32).min(vh as f32 / h as f32).min(limit)
}
pub fn thumb(span: i32, min_size: i32, range: i64, page: i64, pos: i64) -> Option<(i32, i32)> {
    if span < 2 || range <= page || range <= 1 {
        return None;
    }
    let len = (span as i64 * page / range).clamp(min_size.min(span - 1) as i64, span as i64 - 1);
    let offset = (span as i64 - len) * pos.clamp(0, range - page) / (range - page);
    Some((offset as i32, len as i32))
}
#[test]
fn scales() {
    assert_eq!(fit(16, 15, 720, 450, 96), 16.);
    assert_eq!(fit(16, 15, 1440, 900, 192), 32.);
    assert_eq!(fit(600, 400, 720, 450, 96), 1.);
    assert_eq!(fit(2400, 900, 600, 350, 96), 0.25);
}
#[test]
fn scroll_limits() {
    assert_eq!(thumb(200, 20, 100, 100, 0), None);
    assert_eq!(thumb(200, 20, 100, 25, 75), Some((150, 50)));
    assert_eq!(thumb(200, 20, 2000000, 10, 1999990), Some((180, 20)));
}

pub fn pill(width: i32, bottom: i32, dpi: i32, pdf: bool) -> (i32, i32, i32, i32) {
    let p = |n| (n * dpi + 48) / 96;
    let w = p(if pdf { 304 } else { 220 });
    ((width - w) / 2, bottom - p(60), w, p(44))
}
#[derive(Default)]
pub struct Delay(Option<std::time::Instant>);
pub const WAIT: u32 = 240;
impl Delay {
    pub fn start(&mut self, now: std::time::Instant) {
        self.0 = Some(now)
    }
    pub fn clear(&mut self) {
        self.0 = None
    }
    pub fn due(&self, now: std::time::Instant) -> bool {
        self.0
            .is_some_and(|t| now.saturating_duration_since(t).as_millis() >= WAIT as u128)
    }
}
#[test]
fn feedback_only_for_current_slow_request() {
    use std::time::{Duration, Instant};
    let t = Instant::now();
    let ms = |n| t + Duration::from_millis(n);
    let mut d = Delay::default();
    d.start(t);
    assert!(!d.due(ms(239)));
    d.start(ms(200));
    assert!(!d.due(ms(250)));
    assert!(d.due(ms(440)));
    d.clear();
    assert!(!d.due(ms(800)));
}
#[test]
fn zoom_pill_layout() {
    for dpi in [96, 120, 144, 192, 240] {
        for pdf in [false, true] {
            let width = 360 * dpi / 96;
            let bottom = 250 * dpi / 96;
            let (x, y, w, h) = pill(width, bottom, dpi, pdf);
            assert!(x > 0 && y > 40 * dpi / 96 && y + h < bottom);
            assert!((width - w - 2 * x).abs() <= 1);
        }
    }
}
