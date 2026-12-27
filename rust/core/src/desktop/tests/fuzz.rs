use super::{novel, session};
use crate::{Action::*, Tab, background::PAPERS, theme::Theme as Style};
use std::collections::BTreeSet;

#[test]
fn randomized_reader_sessions() {
    for (seed, mut rng) in crate::fuzz::cases() {
        let dir = tempfile::tempdir().unwrap();
        let path = novel(dir.path());
        let mut reader = session(dir.path());
        reader.dispatch(Open(path.clone()));
        reader.dispatch(Tab(Tab::Marks));

        let mut themes = [
            (Style::Light, 0),
            (Style::Dark, 8),
            (Style::Xp, 6),
            (Style::MacOs, 7),
        ];
        let mut dynamic = false;
        let mut chapter = 1;
        let mut marks = BTreeSet::new();

        // 打乱完整操作集，让每个种子都能跑完一轮主题并重启。
        let mut actions = vec![Chapter(rng.i32(1..=5)), DeleteMark, Theme];
        for _ in 0..4 {
            actions.extend([
                Theme,
                Background,
                Background,
                Dynamic,
                Chapter(1),
                Chapter(-1),
                ToggleMark,
            ]);
        }
        rng.shuffle(&mut actions);
        actions.insert(rng.usize(8..=24), Open(path));
        for (index, action) in actions.into_iter().enumerate() {
            let context = format!("seed={seed} step={} {action:?}", index + 1);
            match action {
                Theme => themes.rotate_left(1),
                Background if !dynamic => themes[0].1 = (themes[0].1 + 1) % PAPERS.len(),
                Dynamic => dynamic = !dynamic,
                Chapter(delta) if (1..=6).contains(&(chapter + delta)) => chapter += delta,
                ToggleMark | DeleteMark => {
                    if !marks.remove(&chapter) && matches!(action, ToggleMark) {
                        marks.insert(chapter);
                    }
                }
                Open(_) => {
                    drop(reader);
                    reader = session(dir.path());
                }
                _ => {}
            }
            let restarted = matches!(action, Open(_));
            reader.dispatch(action);
            if restarted {
                reader.dispatch(Tab(Tab::Marks));
            }
            let screen = reader.screen();
            let (theme, paper) = themes[0];
            assert_eq!(screen.theme, theme, "{context}");
            assert_eq!(screen.dynamic, dynamic, "{context}");
            if dynamic {
                // 渐变色依赖时钟，前景色只取决于纸色的明暗。
                let ink = if paper >= 8 { PAPERS[8].2 } else { PAPERS[0].2 };
                assert_eq!(screen.ink, ink, "{context}");
            } else {
                assert_eq!(screen.paper, PAPERS[paper].1, "{context}");
                assert_eq!(screen.ink, PAPERS[paper].2, "{context}");
            }
            assert!(
                screen.body.starts_with(&format!("第{chapter}章 山海\n")),
                "{context}"
            );
            assert_eq!(screen.items.len(), marks.len(), "{context}");
            for (item, n) in screen.items.iter().zip(&marks) {
                assert!(item.starts_with(&format!("第{n}章 山海")), "{context}");
            }
            assert_eq!(
                screen.selected,
                marks.iter().position(|&n| n == chapter),
                "{context}"
            );
        }
    }
}

#[test]
fn wrapped_bookmarks_survive_search_restart_and_page_round_trip() {
    for (seed, mut rng) in crate::fuzz::cases() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("行舟.txt");
        let mut text = String::from("第1章 归航\n");
        let start = text.len();
        for _ in 0..rng.usize(0..=12) {
            text.push_str(rng.choice(["　\n", "\t \n", "\n"]).unwrap());
        }
        text.push_str(rng.choice(["", "  ", "　\t"]).unwrap());
        let first = text.len();
        let prefix = rng
            .choice(["雪🌉", "风e\u{301}", "𠮷野", "海 🐳"])
            .unwrap()
            .repeat(rng.usize(1..=3));
        text.push_str(&prefix);
        let second = text.len();
        let query = "渡口";
        text.push_str(query);
        text.push_str("  \n\n");
        text.push_str(&"江水东流\n".repeat(32));
        std::fs::write(&path, text).unwrap();

        let mut reader = session(dir.path());
        reader.dispatch(Open(path.clone()));
        reader.dispatch(Search(query.into()));
        let page = reader.screen();
        let hit = start + prefix.len();
        assert_eq!(page.active_hit, Some(hit), "seed={seed}");
        assert_eq!(&page.body[hit..hit + query.len()], query, "seed={seed}");
        for line in [start..hit, hit..hit + query.len()] {
            reader.dispatch(ToggleMarkAt {
                line,
                revision: page.body_revision,
            });
        }
        assert_eq!(reader.recent()[0].bookmarks, [first, second], "seed={seed}");
        reader.dispatch(Tab(Tab::Marks));
        reader.dispatch(Item(1));
        assert_eq!(reader.recent()[0].position, second, "seed={seed}");
        drop(reader);

        let mut reader = session(dir.path());
        reader.dispatch(Open(path));
        reader.dispatch(Resize {
            width: rng.usize(700..=1300) as f32,
            height: rng.usize(320..=650) as f32,
        });
        reader.dispatch(Tab(Tab::Marks));
        let before = reader.screen();
        assert_eq!(before.selected, Some(1), "seed={seed}");
        let turns = rng.usize(1..=3);
        for _ in 0..turns {
            let page = reader.screen();
            if rng.bool() {
                let end = page.body.find('\n').unwrap();
                page.report_visible(end + usize::from(rng.bool()));
            }
            reader.dispatch(Page(1));
        }
        assert_ne!(reader.screen().body, before.body, "seed={seed}");
        for _ in 0..turns {
            reader.dispatch(Page(-1));
        }
        assert_eq!(reader.screen().body, before.body, "seed={seed}");
        assert_eq!(reader.screen().selected, Some(1), "seed={seed}");
        assert_eq!(reader.recent()[0].position, second, "seed={seed}");
        reader.dispatch(DeleteMark);
        assert_eq!(reader.recent()[0].bookmarks, [first], "seed={seed}");
    }
}

#[test]
fn paused_page_survives_unavailable_navigation_and_page_round_trips() {
    use std::time::{Duration, Instant};
    for (seed, mut rng) in crate::fuzz::cases() {
        let dir = tempfile::tempdir().unwrap();
        let mut reader = session(dir.path());
        reader.dispatch(Open(novel(dir.path())));
        reader.dispatch(Resize {
            width: rng.usize(260..=950) as f32,
            height: rng.usize(180..=550) as f32,
        });
        reader.dispatch(Lines(rng.i32(0..=8)));
        reader.dispatch(Auto);
        reader.scroll = Some(Instant::now() - Duration::from_millis(rng.u64(120..=800)));
        reader.dispatch(Tick);
        reader.dispatch(Auto);
        let paused = reader.screen();
        assert!(!paused.scrolling && paused.scroll_y > 0., "seed={seed}");

        let mut actions = [
            Chapter(-1),
            Item(205),
            Search("不存在的文字".into()),
            NextMatch(rng.bool()),
            Search(String::new()),
            Page(1),
        ];
        rng.shuffle(&mut actions);
        for action in actions {
            let context = format!("seed={seed} action={action:?}");
            if matches!(action, Page(1)) {
                let turns = rng.usize(1..=3);
                for _ in 0..turns {
                    reader.dispatch(Page(1));
                }
                assert_ne!(reader.screen().progress, paused.progress, "{context}");
                for _ in 0..turns {
                    reader.dispatch(Page(-1));
                }
            } else {
                reader.dispatch(action);
            }
            let page = reader.screen();
            assert_eq!(page.scroll_y, paused.scroll_y, "{context}");
            assert_eq!(page.body, paused.body, "{context}");
            assert_eq!(page.progress, paused.progress, "{context}");
        }
        reader.dispatch(Home);
        assert_eq!(reader.screen().scroll_y, 0., "seed={seed}");
    }
}

#[test]
fn search_navigation_keeps_the_selected_hit_visible_across_groups_and_reflow() {
    for (seed, mut rng) in crate::fuzz::cases() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("夜航.txt");
        let query = rng.choice(["🌙", "𠮷", "航", "é"]).unwrap();
        let count = rng.usize(201..=230);
        let mut text = String::new();
        for i in 0..count {
            let prefix = rng.choice(["　\n", "海风", "e\u{301}🌉", "江  "]).unwrap();
            text.push_str(&format!("{prefix}{query}{i:03} 船\n"));
        }
        std::fs::write(&path, text).unwrap();
        let mut reader = session(dir.path());
        reader.dispatch(Open(path));
        reader.dispatch(Search(query.into()));
        let mut index = 0;
        for step in 0..10 {
            match step {
                0 => {}
                1 => {
                    reader.dispatch(NextMatch(true));
                    index = count - 1;
                }
                2 => {
                    reader.dispatch(Item(0));
                    index = 200;
                }
                _ => {
                    let backwards = step == 3 || rng.bool();
                    reader.dispatch(NextMatch(backwards));
                    index = (index + if backwards { count - 1 } else { 1 }) % count;
                }
            }
            let width = rng.usize(80..=900);
            let height = rng.usize(80..=580);
            reader.dispatch(Resize {
                width: width as f32,
                height: height as f32,
            });
            let page = reader.screen();
            let context = format!("seed={seed} step={step} index={index} size={width}x{height}");
            assert_eq!(
                page.search_label,
                format!("{} / {count}", index + 1),
                "{context}"
            );
            assert_eq!(page.selected, Some(index % 200), "{context}");
            assert!(
                page.items[index % 200].contains(&format!("{query}{index:03}")),
                "{context}"
            );
            let at = page.active_hit.expect(&context);
            assert!(page.body[at..].starts_with(query), "{context}");
            assert!(
                page.highlights.contains(&(at..at + query.len())),
                "{context}"
            );
        }
    }
}

#[test]
fn replacing_search_resets_the_group_and_keeps_the_new_hit_after_resize() {
    for (seed, mut rng) in crate::fuzz::cases() {
        let dir = tempfile::tempdir().unwrap();
        let mut reader = session(dir.path());
        let path = dir.path().join("换词.txt");
        let count = rng.choice([1, 199, 200, 201, 399, 400, 401]).unwrap();
        let mut text = "灯火\n".repeat(rng.usize(401..=620));
        for i in 0..count {
            let lead = rng
                .choice(["风", "　船边", "夜🌉", "水面\n\n", ""])
                .unwrap();
            text.push_str(&format!("{lead}🌙{i:03}\n"));
        }
        std::fs::write(&path, text).unwrap();
        reader.dispatch(Open(path));
        reader.dispatch(Search("灯".into()));
        reader.dispatch(NextMatch(true));
        assert!(reader.screen().can_prev_group, "seed={seed}");
        reader.dispatch(Search("🌙".into()));
        for (step, index) in [0, count - 1, 0].into_iter().enumerate() {
            if step != 0 {
                reader.dispatch(NextMatch(step == 1));
            }
            reader.dispatch(Resize {
                width: rng.usize(40..=640) as f32,
                height: rng.usize(48..=600) as f32,
            });
            let s = reader.screen();
            let context = format!("seed={seed} index={index} count={count}");
            assert_eq!(
                s.search_label,
                format!("{} / {count}", index + 1),
                "{context}"
            );
            assert_eq!(s.selected, Some(index % 200), "{context}");
            assert!(
                s.items[index % 200].contains(&format!("🌙{index:03}")),
                "{context}"
            );
            let at = s.active_hit.expect(&context);
            assert!(s.body[at..].starts_with('🌙'), "{context}");
        }
    }
}

#[test]
fn keyboard_scroll_returns_to_the_same_row_after_reversing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("回读.txt");
    let text = (1..=80)
        .map(|n| {
            format!("第{n}章 夜航\n\n　月光照在船尾。\n风过，灯火摇曳。🌙\n\n岸边的行人回头看。\n")
        })
        .collect::<String>();
    std::fs::write(&path, text).unwrap();
    for (seed, mut rng) in crate::fuzz::cases() {
        let state = crate::Desktop::with_history(Default::default(), None, String::new());
        let mut reader = super::Session(state);
        reader.dispatch(Open(path.clone()));
        reader.dispatch(Font(rng.i32(-10..=10)));
        reader.dispatch(Spacing(rng.i32(-4..=10)));
        let width = rng.usize(130..=900);
        reader.dispatch(Resize {
            width: width as f32,
            height: 380.,
        });
        reader.dispatch(Home);
        let rows = rng.i32(1..=20);
        reader.dispatch(Lines(rows));
        let initial = reader.screen();
        reader.dispatch(ToggleMark);
        let n = rng.usize(1..=30);
        for key in ["j", "k"] {
            for _ in 0..n {
                assert!(reader.key(key, false, false));
            }
        }
        let after = reader.screen();
        let context = format!(
            "seed={seed} rows={rows} width={width} steps={n} scroll={}",
            after.scroll_y
        );
        reader.dispatch(ToggleMark);
        assert!(reader.recent()[0].bookmarks.is_empty(), "{context}");
        assert_eq!(initial.scroll_y, after.scroll_y, "{context}");
        assert_eq!(initial.progress, after.progress, "{context}");
        assert_eq!(initial.body, after.body, "{context}");
    }
}

#[test]
fn mixed_scroll_keeps_pixel_position_across_height_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("江面.txt");
    // 等长短段落不会折行，可直接用像素累计位移，独立核对行号与行内偏移。
    let text = (0..256).map(|i| format!("灯{i:03}\n")).collect::<String>();
    std::fs::write(&path, &text).unwrap();
    let mut reader = session(dir.path());
    reader.dispatch(Open(path));
    let initial = reader.screen();
    let line = initial.line_height().round();
    let pitch = f64::from(initial.line_height() + initial.paragraph_gap());
    for (seed, mut rng) in crate::fuzz::cases() {
        reader.dispatch(Home);
        let mut y = 0_f64;
        let width = rng.usize(700..=1300) as f32;
        for step in 0..24 {
            let height = rng.usize(80..=800) as f32;
            reader.dispatch(Resize { width, height });
            let half = (height * 0.5).round();
            let (key, ctrl, delta) = rng
                .choice([
                    ("f", true, height),
                    ("b", true, -height),
                    ("d", true, half),
                    ("u", true, -half),
                    ("j", false, line),
                    ("k", false, -line),
                ])
                .unwrap();
            assert!(reader.key(key, ctrl, false));
            y = (y + f64::from(delta)).max(0.);
            let rows = text[..reader.recent()[0].position].lines().count();
            let actual = rows as f64 * pitch + f64::from(reader.screen().scroll_y);
            assert!(
                (actual - y).abs() < 0.01,
                "seed={seed} step={step} height={height} key={key} expected={y} actual={actual}"
            );
        }
    }
}

#[test]
fn paragraph_padding_does_not_change_search_or_scroll_positions() {
    let dir = tempfile::tempdir().unwrap();
    let open = |name: &str, prefix: &str, suffix: &str| {
        let path = dir.path().join(name);
        let mut text = String::new();
        for chapter in 1..=5 {
            text.push_str(&format!("{prefix}第{chapter}章 夜航{suffix}\n"));
            for line in 0..20 {
                text.push_str(&format!("{prefix}灯{chapter}-{line:02}🌙{suffix}\n"));
            }
        }
        std::fs::write(&path, text).unwrap();
        let state = crate::Desktop::with_history(Default::default(), None, String::new());
        let mut reader = super::Session(state);
        reader.dispatch(Open(path));
        reader.dispatch(Search("灯".into()));
        reader
    };
    let mut plain = open("正文.txt", "", "");
    let mut padded = open("留白.txt", "\n　 ", &" \t　".repeat(12));
    for (seed, mut rng) in crate::fuzz::cases() {
        let width = rng.usize(700..=1200) as f32;
        let hit = rng.usize(15..=85);
        for reader in [&mut plain, &mut padded] {
            reader.dispatch(Resize {
                width,
                height: 500.,
            });
            reader.dispatch(Item(hit));
        }
        for step in 0..12 {
            let height = rng.usize(200..=800) as f32;
            let key = rng.choice(["j", "k", "d", "u", "f", "b"]).unwrap();
            for reader in [&mut plain, &mut padded] {
                reader.dispatch(Resize { width, height });
                assert!(reader.key(key, !matches!(key, "j" | "k"), false));
            }
            let a = plain.screen();
            let b = padded.screen();
            let context =
                format!("seed={seed} hit={hit} step={step} key={key} size={width}x{height}");
            assert_eq!(a.scroll_y, b.scroll_y, "{context}");
            assert_eq!(a.body, b.body, "{context}");
            assert_eq!(a.active_hit, b.active_hit, "{context}");
            assert_eq!(a.headings, b.headings, "{context}");
        }
    }
}
