use crate::history::Preferences;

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

pub fn heading_ink(prefs: &Preferences) -> u32 {
    if !prefs.dynamic && prefs.background() == 6 {
        0x1C4BA0
    } else {
        colors(prefs, 0.).1
    }
}

pub fn colors(prefs: &Preferences, elapsed: f64) -> (u32, u32) {
    let index = prefs.background();
    let (_, paper, ink) = PAPERS[index];
    if !prefs.dynamic {
        return (paper, ink);
    }
    let (palette, ink) = if index >= 8 {
        (&DARK, PAPERS[8].2)
    } else {
        (&LIGHT, PAPERS[0].2)
    };
    let phase = elapsed / 5.;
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

pub fn highlights(index: usize, paper: u32) -> Highlights {
    let (background, foreground) = match index {
        6 => (0x316ac5, 0xffffff),
        7 => (0x2f6cc0, 0xffffff),
        8 => (0xd9a86c, 0x1e1e1e),
        9 => (0x8fb4dc, 0x1b2430),
        _ => (0x7a5230, 0xffffff),
    };
    let blend = |shift: u32| (((paper >> shift) & 255) * 4 + ((background >> shift) & 255)) / 5;
    Highlights {
        background,
        foreground,
        tint: (blend(16) << 16) | (blend(8) << 8) | blend(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                let h = highlights(index, paper);
                for (fg, bg) in [(h.foreground, h.background), (ink, h.tint)] {
                    let (a, b) = (luminance(fg), luminance(bg));
                    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(ratio >= 4.5, "paper {index} step {step}: {ratio}");
                }
            }
        }
    }
}
