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
