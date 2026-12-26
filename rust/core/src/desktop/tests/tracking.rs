use crate::tracking::TrackedText;
use unicode_segmentation::UnicodeSegmentation;

#[test]
fn fuzz_tracking_preserves_graphemes_and_source_selections() {
    const GLYPHS: [&str; 9] = [
        "A",
        "𠮷",
        "ن",
        "🍂",
        "e\u{301}",
        "👨‍👩‍👦",
        "　",
        "\u{200a}",
        "\t",
    ];
    let dir = tempfile::tempdir().unwrap();
    let mut screen = super::session(dir.path()).screen();
    screen.loaded = true;
    for (seed, mut rng) in crate::fuzz::cases() {
        screen.body.clear();
        screen.headings.clear();
        screen.indent = rng.bool();
        screen.font_size = rng.u8(12..=96) as f32;
        screen.letter_spacing = rng.u8(0..=24) as f32 * 0.5;
        for line in 0..rng.usize(1..=5) {
            if line != 0 {
                screen.body.push('\n');
                if rng.bool() {
                    screen.headings.push(screen.body.len());
                }
            }
            screen.body.push('山');
            for _ in 0..rng.usize(0..=40) {
                screen.body.push_str(rng.choice(GLYPHS).unwrap());
            }
        }

        let page = TrackedText::for_screen(&screen);
        let mut previous = 0;
        let mut boundaries = vec![0];
        for (at, cluster) in screen.body.grapheme_indices(true) {
            let source = at..at + cluster.len();
            boundaries.push(source.end);
            let shown = page.display(source.clone());
            assert_eq!(page.text.get(shown.clone()), Some(cluster), "seed={seed}");
            assert_eq!(page.source(shown.clone()), source, "seed={seed}");
            let gap = previous..shown.start;
            assert_eq!(page.source(gap.clone()), at..at, "seed={seed}");
            if at == 0 || screen.body[..at].ends_with('\n') {
                let indent = if at == 0 {
                    screen.indent
                } else {
                    !screen.headings.contains(&at)
                };
                assert_eq!(
                    &page.text[gap],
                    if indent { "　　" } else { "" },
                    "seed={seed}"
                );
            } else {
                if screen.letter_spacing == 0. {
                    assert!(gap.is_empty(), "seed={seed}");
                }
                assert!(
                    page.text[gap].chars().all(|ch| ch == '\u{200a}'),
                    "seed={seed}"
                );
            }
            previous = shown.end;
        }

        let width = rng.usize(0..=100);
        let mut start = 0;
        for (line, text) in page.text.split('\n').enumerate() {
            let end = start + text.len();
            assert_eq!(page.offset(line, text.len()), Some(end), "seed={seed}");
            assert_eq!(page.offset(line, text.len() + 1), None, "seed={seed}");
            while start < end {
                let stop = page.row_end(start..end, |s| s.len() <= width);
                let selection = page.source(start..stop);
                assert!(
                    !selection.is_empty(),
                    "seed={seed} width={width} row={:?}",
                    &page.text[start..stop]
                );
                assert!(screen.body.get(selection.clone()).is_some(), "seed={seed}");
                assert!(
                    boundaries.binary_search(&selection.end).is_ok(),
                    "seed={seed}"
                );
                start = stop;
            }
            start = end + 1;
        }
    }
}
