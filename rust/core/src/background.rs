use crate::history::Preferences;
use std::time::Instant;

pub const PAPERS: [(&str, u32, u32); 10] = [
    ("米黄", 0xFDF6E3, 0x2B2622),
    ("豆绿", 0xC7EDCC, 0x2B2622),
    ("天蓝", 0xD6EAF8, 0x2B2622),
    ("淡紫", 0xF5EEF8, 0x2B2622),
    ("杏色", 0xFAE5D3, 0x2B2622),
    ("浅灰", 0xE5E7E9, 0x2B2622),
    ("米白", 0xFAF8EF, 0x222222),
    ("云白", 0xF8F9FB, 0x1E1E1E),
    ("炭黑", 0x1E1E1E, 0xC8C4BC),
    ("墨蓝", 0x1B2430, 0xC3CBD6),
];
const LIGHT: [u32; 11] = [
    0xE0E6F8, 0xD7EEF9, 0xD7F9E9, 0xE3F8F1, 0xF8F0D5, 0xF7F3E9, 0xF9DED7, 0xF8E5E0, 0xE2E8F0,
    0xEBE8F9, 0xF5F5DC,
];
const DARK: [u32; 11] = [
    0x1C2236, 0x182834, 0x182C22, 0x1A2B29, 0x2C2616, 0x28241A, 0x321E1A, 0x2D211E, 0x1F252D,
    0x242034, 0x28281A,
];

const STEP_SECONDS: u64 = 5;

pub struct PaperCycle {
    step: u64,
    started: Instant,
}

impl Default for PaperCycle {
    fn default() -> Self {
        Self {
            step: 0,
            started: Instant::now(),
        }
    }
}

impl PaperCycle {
    pub fn toggle(&mut self, prefs: &mut Preferences) {
        self.toggle_at(prefs, Instant::now());
    }

    fn toggle_at(&mut self, prefs: &mut Preferences, now: Instant) {
        if prefs.dynamic {
            self.step =
                (self.step + (now - self.started).as_secs() / STEP_SECONDS) % LIGHT.len() as u64;
        }
        self.started = now;
        prefs.dynamic = !prefs.dynamic;
    }

    pub fn colors(&self, prefs: &Preferences) -> (u32, u32) {
        self.colors_at(prefs, Instant::now())
    }

    fn colors_at(&self, prefs: &Preferences, now: Instant) -> (u32, u32) {
        colors(
            prefs,
            (self.step * STEP_SECONDS) as f64 + (now - self.started).as_secs_f64(),
        )
    }
}

fn active_paper(prefs: &Preferences) -> usize {
    match (prefs.dynamic, prefs.background()) {
        (true, 8..) => 8,
        (true, _) => 0,
        (false, index) => index,
    }
}

pub fn heading_ink(prefs: &Preferences) -> u32 {
    match active_paper(prefs) {
        6 => 0x1C4BA0,
        index => PAPERS[index].2,
    }
}

pub fn colors(prefs: &Preferences, elapsed: f64) -> (u32, u32) {
    let index = active_paper(prefs);
    let (_, paper, ink) = PAPERS[index];
    if !prefs.dynamic {
        return (paper, ink);
    }
    let palette = if index == 8 { &DARK } else { &LIGHT };
    let phase = elapsed / STEP_SECONDS as f64;
    let i = phase as usize % palette.len();
    let blend = |shift: u32| {
        let channel = |v: u32| ((v >> shift) & 255) as f64;
        let a = channel(palette[i]);
        let b = channel(palette[(i + 1) % palette.len()]);
        ((a + (b - a) * phase.fract()).round() as u32) << shift
    };
    (blend(16) | blend(8) | blend(0), ink)
}

/// Match colors belong to the paper, which can differ from the window theme.
pub struct Highlights {
    pub background: u32,
    pub foreground: u32,
    pub tint: u32,
}

pub fn highlights(prefs: &Preferences, paper: u32) -> Highlights {
    let (background, foreground) = match active_paper(prefs) {
        6 => (0x316ac5, 0xffffff),
        7 => (0x2f6cc0, 0xffffff),
        8 => (0xd9a86c, 0x1e1e1e),
        9 => (0x8fb4dc, 0x1b2430),
        _ => (0x7a5230, 0xffffff),
    };
    // Qt 先按 28% 预乘高亮色，再按 8 位透明度混入底色。
    let blend = |shift: u32| {
        let highlight = ((background >> shift) & 255) * 28;
        let under = ((paper >> shift) & 255) * 184;
        (highlight + 50) / 100 + (under + 127) / 255
    };
    Highlights {
        background,
        foreground,
        tint: (blend(16) << 16) | (blend(8) << 8) | blend(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_paper_resumes_at_the_last_color_without_counting_time_while_off() {
        use std::time::Duration;
        let mut prefs = Preferences::default();
        let mut cycle = PaperCycle::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        cycle.toggle_at(&mut prefs, at(15));
        assert_eq!(cycle.colors_at(&prefs, at(15)).0, 0xe0e6f8);
        cycle.toggle_at(&mut prefs, at(23));
        assert_eq!(cycle.colors_at(&prefs, at(25)).0, 0xfdf6e3);
        cycle.toggle_at(&mut prefs, at(41));
        assert_eq!(cycle.colors_at(&prefs, at(41)).0, 0xd7eef9);
        prefs.set_background(9);
        assert_eq!(cycle.colors_at(&prefs, at(46)).0, 0x182c22);
    }

    #[test]
    fn search_colors_follow_the_displayed_paper() {
        let mut prefs = Preferences::default();
        for (index, dynamic, active, other) in [
            (6, false, 0x316ac5, 0xc2d1e3),
            (6, true, 0x7a5230, 0xc4bdc0),
            (9, false, 0x8fb4dc, 0x3b4c61),
            (9, true, 0xd9a86c, 0x514845),
        ] {
            prefs.dynamic = dynamic;
            prefs.set_background(index);
            let h = highlights(&prefs, colors(&prefs, 0.).0);
            assert_eq!((h.background, h.tint), (active, other));
        }
    }

    fn luminance(rgb: u32) -> f64 {
        let linear = |v: u8| {
            let c = f64::from(v) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let [_, r, g, b] = rgb.to_be_bytes();
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    #[test]
    fn both_search_styles_remain_legible_on_every_paper() {
        let mut prefs = Preferences::default();
        for index in 0..PAPERS.len() {
            prefs.set_background(index);
            for step in 0..=LIGHT.len() * 10 {
                prefs.dynamic = step != 0;
                let (paper, ink) = colors(&prefs, step as f64 / 2.);
                let h = highlights(&prefs, paper);
                for (fg, bg) in [(h.foreground, h.background), (ink, h.tint)] {
                    let (a, b) = (luminance(fg), luminance(bg));
                    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(ratio >= 4.5, "paper {index} step {step}: {ratio}");
                }
            }
        }
    }
}
