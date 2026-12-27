use crate::{book::Book, search::Search};
use tempfile::NamedTempFile;

fn encode(text: &str, rng: &mut fastrand::Rng) -> (&'static str, Vec<u8>) {
    let newline = rng.choice(["\n", "\r", "\r\n"]).unwrap();
    let source = format!("\u{feff}{}", text.replace('\n', newline));
    match rng.u8(0..5) {
        0 => ("UTF-8", source.into_bytes()),
        1 => (
            "UTF-16LE",
            source.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ),
        2 => (
            "UTF-16BE",
            source.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ),
        3 => (
            "UTF-32LE",
            source
                .chars()
                .map(u32::from)
                .flat_map(u32::to_le_bytes)
                .collect(),
        ),
        _ => (
            "UTF-32BE",
            source
                .chars()
                .map(u32::from)
                .flat_map(u32::to_be_bytes)
                .collect(),
        ),
    }
}

#[test]
fn decoded_text_chapters_and_search_offsets() {
    let file = NamedTempFile::new().unwrap();
    for (seed, mut rng) in super::cases() {
        let rule = if rng.bool() { "" } else { r"^卷[0-9]+ .+$" };
        let query = rng.choice(["星🌉", "𠮷野", "e\u{301}té", "ناي"]).unwrap();
        let mut text = String::new();
        let mut chapters = Vec::new();
        let mut hits = Vec::new();

        // 在生成正文时记下 UTF-8 偏移，换行转换和编码都在记录之后。
        let count = rng.usize(0..=8);
        if count == 0 {
            chapters.push((0, "[全文]".to_owned()));
        } else if rng.bool() {
            chapters.push((0, "[前言]".to_owned()));
            text.push_str("远行札记 · 旅の日記 📖\n\n");
        }
        for n in 1..=count.max(1) {
            if count > 0 {
                let label = if rule.is_empty() {
                    format!("第{n}章")
                } else {
                    format!("卷{n}")
                };
                let place = rng.choice(["山间", "海辺", "Zürich", "🌅"]).unwrap();
                let title = format!("{label} {place}");
                chapters.push((text.len(), title.clone()));
                text.push_str(&title);
                text.push('\n');
            }
            for _ in 0..rng.usize(2..=4) {
                text.push_str("山水 🌊 · ");
                for _ in 0..rng.usize(4..=10) {
                    text.push(rng.choice(['风', '空', 'Δ', '길', '🍂', 'ß']).unwrap());
                }
                if rng.bool() {
                    hits.push(text.len());
                    text.push_str(query);
                }
                text.push_str("。\n");
            }
        }
        if rng.bool() {
            text.pop();
        }
        let (encoding, bytes) = encode(&text, &mut rng);
        std::fs::write(file.path(), bytes).unwrap_or_else(|error| panic!("seed={seed} {error}"));
        let book = Book::open(file.path(), rule, None)
            .unwrap_or_else(|error| panic!("seed={seed} {error}"));
        assert_eq!(book.encoding, encoding, "seed={seed}");
        assert_eq!(book.text, text, "seed={seed}");
        let actual: Vec<_> = book
            .chapters
            .into_iter()
            .map(|c| (c.offset, c.title))
            .collect();
        assert_eq!(actual, chapters, "seed={seed}");
        let mut search = Search::find(&book.text, query);
        assert_eq!(search.hits.len(), hits.len(), "seed={seed}");
        for (i, &offset) in hits.iter().enumerate() {
            assert_eq!(search.hits.get(i), Some(offset), "seed={seed} i={i}");
        }
        assert_eq!(search.active(), hits.first().copied(), "seed={seed}");
        if !hits.is_empty() {
            search.selected = rng.usize(0..hits.len());
            let pos = hits[search.selected];
            let start = text.floor_char_boundary(rng.usize(0..pos + query.len()));
            let end = text.ceil_char_boundary(rng.usize(pos + 1..=text.len()));
            let expected: Vec<_> = hits
                .iter()
                .enumerate()
                .filter_map(|(i, &at)| {
                    let part = at.max(start)..(at + query.len()).min(end);
                    (!part.is_empty()).then_some((part, i == search.selected))
                })
                .collect();
            assert_eq!(
                search.visible(start..end).collect::<Vec<_>>(),
                expected,
                "seed={seed}"
            );
        }
    }
}

#[test]
fn search_pages_preserve_hit_ordinals_across_dense_and_sparse_text() {
    for (seed, mut rng) in super::cases() {
        let query = rng.choice(["x", "aa", "🌉", "月月", "e\u{301}"]).unwrap();
        let mut text = String::new();
        for _ in 0..rng.usize(1..=8) {
            text.push_str(&".".repeat(rng.usize(0..=1024)));
            text.push_str(&query.repeat(rng.usize(1..=600)));
        }
        let hits: Vec<_> = text.match_indices(query).map(|(i, _)| i).collect();
        let mut search = Search::find(&text, query);
        assert_eq!(search.hits.len(), hits.len(), "seed={seed}");
        assert_eq!(search.hits.get(hits.len()), None, "seed={seed}");
        for _ in 0..8 {
            let i = rng.usize(0..hits.len());
            search.selected = i;
            assert_eq!(search.active(), Some(hits[i]), "seed={seed}");
            let start = text.floor_char_boundary(rng.usize(0..=text.len()));
            let end = text.ceil_char_boundary((start + rng.usize(0..=700)).min(text.len()));
            let visible = hits.iter().enumerate().filter_map(|(index, &pos)| {
                let range = pos.max(start)..(pos + query.len()).min(end);
                (!range.is_empty()).then_some((range, index == i))
            });
            assert!(
                search.visible(start..end).eq(visible),
                "seed={seed} page={start}..{end}"
            );
        }
    }
}

#[test]
fn pagination_reverses_at_utf8_row_boundaries() {
    use crate::layout::{Layout, Lines, block_starts};

    for (seed, mut rng) in super::cases() {
        let text: String = (0..rng.usize(50..=500))
            .map(|_| {
                rng.choice(['春', 'A', ' ', '🌉', 'é', '\t', '\n', '𠮷', '\u{301}'])
                    .unwrap()
            })
            .collect();
        // Small blocks exercise the same restart boundaries as very long paragraphs.
        let blocks = block_starts(&text, rng.usize(4..=128));
        let layout = Layout::new((rng.f32() * 320., rng.f32() * 360.), &Default::default());
        let lines = Lines {
            text: &text,
            blocks: &blocks,
            layout: &layout,
        };
        let mut at = 0;
        while at < text.len() {
            let next = lines.forward(at, 1);
            assert!(next > at && text.is_char_boundary(next), "seed={seed}");
            assert_eq!(lines.backward(next, 1), at, "seed={seed}");
            let offset = text.floor_char_boundary(rng.usize(at..next));
            assert_eq!(lines.line_start(offset), at, "seed={seed}");
            at = next;
        }
        let mut at = 0;
        while at < text.len() {
            let next = lines.forward(at, layout.rows);
            if next < text.len() {
                assert_eq!(lines.backward(next, layout.rows), at, "seed={seed}");
            }
            at = next;
        }
    }
}

#[test]
fn pagination_preserves_visible_text_across_whitespace_runs() {
    use crate::layout::{Layout, Lines, block_starts, paragraph_ranges};
    for (seed, mut rng) in super::cases() {
        let mut text = String::new();
        let mut expected = String::new();
        let padding = |rng: &mut fastrand::Rng| {
            rng.choice([" ", "　", "\t", "\u{a0}", "\u{2003}"])
                .unwrap()
                .repeat(rng.usize(0..=32))
        };
        for _ in 0..rng.usize(2..=8) {
            text.push_str(&"\n".repeat(rng.usize(0..=12)));
            text.push_str(&padding(&mut rng));
            let word = rng.choice(["甲", "A", "𠮷", "e\u{301}", "🌉"]).unwrap();
            let body = format!("{word}{}乙", padding(&mut rng));
            expected.push_str(&body);
            text.push_str(&body);
            text.push_str(&padding(&mut rng));
            text.push('\n');
        }
        if rng.bool() {
            text.pop();
        }
        let blocks = block_starts(&text, rng.usize(4..=96));
        let layout = Layout::new((rng.f32() * 340., rng.f32() * 400.), &Default::default());
        let lines = Lines {
            text: &text,
            blocks: &blocks,
            layout: &layout,
        };
        let mut seen = String::new();
        let mut start = 0;
        while start < text.len() {
            let rows = rng.usize(1..=layout.rows);
            let end = lines.forward(start, rows);
            assert!(
                end > start && text.is_char_boundary(end),
                "seed={seed} at={start}"
            );
            if end < text.len() {
                assert_eq!(
                    lines.backward(end, rows),
                    start,
                    "seed={seed} at={start} end={end} rows={rows}"
                );
            }
            for range in paragraph_ranges(&text, start..end) {
                seen.push_str(&text[range]);
            }
            start = end;
        }
        assert_eq!(seen, expected, "seed={seed}");
    }
}
