//! The measurement hooks, the same in both slices (byte-identical file):
//!
//! - `BAKEOFF_FRAME_LOG=1`: every frame's draw time goes to stderr (`frame <n> draw <ms> gap <ms>`), and a summary
//!   when the app ends.
//! - `BAKEOFF_SCRIPT=1`: the app plays `steps()` by itself, then exits: every place in the sidebar, Beranda
//!   scrolled down and up, light/dark and back, the sidebar's highlight gliding 20 times, the PDF window opened and
//!   closed, the sign-in window opened and closed.
//! - `--screenshot <path.png>`: a picture of the window once it has drawn, then exit.
//! - Where it starts: `BAKEOFF_THEME=dark`, `BAKEOFF_LANG=en`, `BAKEOFF_SCROLL=<0–1>` (Beranda scrolled that far),
//!   `BAKEOFF_TABS=<n>` (Tab pressed n times, through the toolkit's own key events: shows the focus ring and order).

use crate::vm::Screen;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Picks a place in the sidebar, as a click on it does.
    Select(Screen),
    /// Scrolls Beranda to this share of its height (0 top, 1 bottom).
    Scroll(f32),
    Theme,
    Language,
    /// Opens the PDF window, which closes itself after a while; the script waits until its processes are gone.
    Pdf,
    /// The same with the sign-in window.
    SignIn,
    Exit,
}

/// Each step, with how long to wait before it.
pub fn steps() -> Vec<(Duration, Step)> {
    let ms = Duration::from_millis;
    let mut out = vec![(ms(1500), Step::Select(Screen::Home))];
    for screen in crate::vm::SCREENS.iter().skip(1) {
        out.push((ms(400), Step::Select(*screen)));
    }
    out.push((ms(400), Step::Select(Screen::Home)));
    // Down in 40 steps, a frame apart, and back up.
    for i in 1..=40 {
        out.push((ms(16), Step::Scroll(i as f32 / 40.0)));
    }
    for i in (0..40).rev() {
        out.push((ms(16), Step::Scroll(i as f32 / 40.0)));
    }
    out.push((ms(400), Step::Theme));
    out.push((ms(600), Step::Theme));
    out.push((ms(400), Step::Language));
    out.push((ms(600), Step::Language));
    // The transition, 20 times: the highlight glides 150 ms each way.
    for i in 0..20 {
        let to = if i % 2 == 0 {
            Screen::Tasks
        } else {
            Screen::Home
        };
        out.push((ms(250), Step::Select(to)));
    }
    out.push((ms(400), Step::Pdf));
    out.push((ms(400), Step::SignIn));
    out.push((ms(500), Step::Exit));
    out
}

/// How long the PDF and sign-in windows stay open in a scripted run.
pub const WEBVIEW_OPEN: Duration = Duration::from_millis(3000);

pub fn scripted() -> bool {
    std::env::var("BAKEOFF_SCRIPT").is_ok_and(|v| v == "1")
}

pub fn frame_log() -> bool {
    std::env::var("BAKEOFF_FRAME_LOG").is_ok_and(|v| v == "1")
}

/// Where the window starts: dark, English, and how far Beranda is scrolled.
pub fn start() -> (bool, bool, f32) {
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    (
        var("BAKEOFF_THEME") == "dark",
        var("BAKEOFF_LANG") == "en",
        var("BAKEOFF_SCROLL").parse().unwrap_or(0.0),
    )
}

/// How many times to press Tab once the window is up.
pub fn tabs() -> usize {
    std::env::var("BAKEOFF_TABS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// `--screenshot <path>` from the command line.
pub fn screenshot_path() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--screenshot")
        .and_then(|i| args.get(i + 1).cloned())
}

/// Draw times, for the log and its summary.
pub struct Frames {
    started: Option<Instant>,
    last_end: Option<Instant>,
    draws: Vec<f64>,
}

pub static FRAMES: Mutex<Frames> = Mutex::new(Frames {
    started: None,
    last_end: None,
    draws: Vec::new(),
});

impl Frames {
    pub fn begin(&mut self) {
        self.started = Some(Instant::now());
    }

    /// The frame is drawn (and handed to the screen): log its time.
    pub fn end(&mut self) {
        let Some(started) = self.started.take() else {
            return;
        };
        let now = Instant::now();
        let draw = now.duration_since(started).as_secs_f64() * 1000.0;
        let gap = self
            .last_end
            .map_or(0.0, |last| now.duration_since(last).as_secs_f64() * 1000.0);
        self.last_end = Some(now);
        self.draws.push(draw);
        if frame_log() {
            eprintln!("frame {} draw {draw:.3} gap {gap:.1}", self.draws.len());
        }
    }

    pub fn summary(&self) -> String {
        if self.draws.is_empty() {
            return "frames 0".into();
        }
        let mut sorted = self.draws.clone();
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
        let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
        format!(
            "frames {} draw mean {mean:.3} p50 {:.3} p95 {:.3} p99 {:.3} max {:.3} (ms)",
            sorted.len(),
            at(0.5),
            at(0.95),
            at(0.99),
            sorted[sorted.len() - 1]
        )
    }
}

/// Writes RGBA pixels as a PNG (stored, uncompressed: no image crate for one picture). Slint's `--screenshot`;
/// GPUI can't read its window back, so its slice doesn't call it.
#[allow(dead_code)]
pub fn write_png(path: &str, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend(data);
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0);
        raw.extend(row);
    }
    // zlib, stored blocks of at most 65535 bytes.
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        z.extend(len.to_le_bytes());
        z.extend((!len).to_le_bytes());
        z.extend(*block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend(((b << 16) | a).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &z);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png)
}
