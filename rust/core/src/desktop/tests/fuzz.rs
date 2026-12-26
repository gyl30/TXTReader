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
