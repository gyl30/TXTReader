mod fuzz;

use std::path::Path;

use super::*;
use crate::Action::*;

fn session(dir: &Path) -> Desktop {
    let (history, store) = Store::load_from(dir).unwrap();
    assert!(store.is_some());
    Desktop::with_history(history, store, String::new())
}

fn novel(dir: &Path) -> PathBuf {
    let path = dir.join("山海.txt");
    let text = (1..=6)
        .map(|n| format!("第{n}章 山海\n{}溪流 {n} 🌉\n", "山色空濛。\n".repeat(40)))
        .collect::<String>();
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn navigation_search_bookmark_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = novel(dir.path());
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    assert_eq!(d.screen().items.len(), 6);
    for key in ["]", "]", "m"] {
        assert!(d.key(key, false, false));
    }
    assert!(d.screen().body.starts_with("第2章"));
    d.dispatch(Search("溪流".into()));
    assert!(d.key("n", false, false));
    let screen = d.screen();
    let hit = screen.active_hit.unwrap();
    assert!(screen.body[hit..].starts_with("溪流 2"));
    assert!(hit > 0);
    assert_eq!(screen.highlights.len(), 1);
    assert_eq!(screen.highlights[0], hit..hit + "溪流".len());
    assert_eq!(screen.selected, Some(1));
    d.key("n", false, true);
    d.key("n", false, true);
    let last = d.screen();
    assert!(last.body[last.active_hit.unwrap()..].starts_with("溪流 6"));
    d.dispatch(Rule("^第[0-9]+章".into()));
    d.dispatch(Rule("(".into()));
    assert!(d.screen().status.contains("规则无效"));
    drop(d);
    let mut d = session(dir.path());
    d.dispatch(Item(0));
    assert_eq!(d.screen().rule, "^第[0-9]+章");
    assert_eq!(d.screen().body, last.body);
    d.key("'", false, false);
    assert_eq!(d.screen().items.len(), 1);
    d.dispatch(Item(0));
    assert!(d.screen().body.starts_with("第2章"));
    d.key("delete", false, false);
    assert!(d.screen().items.is_empty());
    d.key("delete", false, false);
    assert!(d.screen().items.is_empty());
}

#[test]
fn paging_visits_every_byte_once_and_stops_at_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = novel(dir.path());
    let text = std::fs::read_to_string(&path).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 120.,
        height: 174.,
    });
    let mut collected = String::new();
    for _ in 0..text.len() {
        let screen = d.screen();
        assert!(!screen.body.is_empty());
        collected.push_str(&screen.body);
        if screen.progress == 1. {
            break;
        }
        d.dispatch(Page(1));
    }
    assert_eq!(text, collected);
    d.dispatch(Auto);
    assert!(!d.screen().scrolling);
    d.dispatch(Home);
    d.dispatch(Auto);
    d.scroll = Some(Instant::now() - std::time::Duration::from_secs(1));
    d.dispatch(Speed(2));
    d.dispatch(Tick);
    assert!(d.screen().progress > 0.);
    d.dispatch(Jump(1.));
    assert!(text.ends_with(&d.screen().body));
    assert_eq!(d.screen().progress, 1.);
}

#[test]
fn list_pages_resolve_absolute_offsets_and_invalid_items_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("导航.txt");
    let text = (0..407).map(|n| format!("条目 {n}\n")).collect::<String>();
    std::fs::write(&path, text).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Search("条目".into()));
    d.dispatch(ListPage(1));
    d.dispatch(Item(200));
    assert!(d.screen().body.starts_with("条目 0\n"));
    d.dispatch(Item(3));
    let page = d.screen();
    assert!(page.body[page.active_hit.unwrap()..].starts_with("条目 203\n"));
    d.dispatch(ListPage(i32::MAX));
    assert_eq!(d.screen().items.len(), 7);
    d.dispatch(Item(6));
    d.dispatch(NextMatch(false));
    assert_eq!(d.screen().selected, Some(0));
}

#[test]
fn failed_open_and_clearing_recent_keep_progress_and_marks() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = novel(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(Chapter(3));
    d.dispatch(ToggleMark);
    let old = d.screen().body;
    let other = dir.path().join("另一本.txt");
    d.dispatch(Open(other.clone()));
    assert_eq!(old, d.screen().body);
    std::fs::write(&other, "小册子").unwrap();
    d.dispatch(Open(other));
    d.dispatch(Tab(crate::Tab::Recent));
    d.dispatch(ClearRecent);
    assert!(d.screen().clear_pending);
    assert_eq!(d.screen().items.len(), 2);
    assert!(d.key("escape", false, false));
    assert!(!d.screen().clear_pending);
    d.dispatch(ClearRecent);
    d.dispatch(Tick);
    d.dispatch(ClearRecent);
    assert_eq!(d.screen().items.as_slice(), ["另一本.txt"]);
    d.dispatch(Open(path));
    assert_eq!(old, d.screen().body);
    d.dispatch(Tab(crate::Tab::Marks));
    assert_eq!(d.screen().selected, Some(0));
}

#[test]
fn palettes_layout_and_chrome_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    for &(_, paper, ink) in &background::PAPERS {
        assert_eq!((d.screen().paper, d.screen().ink), (paper, ink));
        d.dispatch(Background);
    }
    d.dispatch(Dynamic);
    let prefs = &d.history.preferences;
    assert_ne!(
        background::colors(prefs, 0.),
        background::colors(prefs, 2.5)
    );
    assert_eq!(
        background::colors(prefs, 0.),
        background::colors(prefs, 55.)
    );
    d.key("p", true, false);
    assert!(d.screen().fullscreen);
    d.key("escape", false, false);
    d.dispatch(Font(i32::MAX));
    d.dispatch(Width(i32::MIN));
    drop(d);
    let s = session(dir.path()).screen();
    assert!(s.dynamic);
    assert!(!s.fullscreen);
    assert_eq!((s.font_size, s.width), (48., 320.));
}

#[test]
fn each_theme_remembers_its_own_paper_after_restart() {
    use crate::theme::Theme as Style;
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    for (theme, index) in Style::ALL.into_iter().zip([0, 8, 6, 7]) {
        let (paper, ink) = (background::PAPERS[index].1, background::PAPERS[index].2);
        let screen = d.screen();
        assert_eq!(screen.theme, theme);
        assert_eq!((screen.paper, screen.ink), (paper, ink));
        d.dispatch(Background);
        d.dispatch(Theme);
    }
    drop(d);
    let mut d = session(dir.path());
    for (theme, index) in Style::ALL.into_iter().zip([1, 9, 7, 8]) {
        assert_eq!(d.screen().theme, theme);
        assert_eq!(d.screen().paper, background::PAPERS[index].1);
        d.dispatch(Theme);
    }
    d.dispatch(Dynamic);
    d.dispatch(Background);
    d.dispatch(Theme);
    assert_eq!(d.screen().ink, background::PAPERS[8].2);
    d.dispatch(Dynamic);
    assert_eq!(d.screen().paper, background::PAPERS[9].1);
}

#[test]
fn legacy_theme_numbers_migrate_to_stable_ids() {
    for (old, id) in [
        ("0", "light"),
        ("1", "light"),
        ("2", "dark"),
        ("99", "light"),
        ("\"gone\"", "light"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        std::fs::write(
            &path,
            format!(r#"{{"preferences":{{"theme":{old},"background":4}},"recent":[]}}"#),
        )
        .unwrap();
        let mut d = session(dir.path());
        assert_eq!(d.screen().theme.id(), id);
        assert_eq!(d.screen().paper, background::PAPERS[4].1);
        d.dispatch(Font(1));
        drop(d);
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let prefs = &saved["preferences"];
        assert_eq!(prefs["theme"], id);
        assert_eq!(prefs["backgrounds"][id], 4);
        assert!(prefs.get("background").is_none());
    }
}

#[test]
fn page_and_list_invalidate_independently() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    let initial = d.screen();
    assert!(!initial.paged());
    for action in [Theme, Background, Dynamic, Tick] {
        d.dispatch(action);
        let current = d.screen();
        assert_eq!(current.body_revision, initial.body_revision);
        assert_eq!(current.items_revision, initial.items_revision);
        assert!(Arc::ptr_eq(&current.items, &initial.items));
    }
    d.dispatch(Page(1));
    let next = d.screen();
    assert_ne!(next.body, initial.body);
    assert_ne!(next.body_revision, initial.body_revision);
    assert!(Arc::ptr_eq(&initial.items, &next.items));
    d.dispatch(Tab(crate::Tab::Marks));
    d.dispatch(ToggleMark);
    let saved = d.screen();
    assert!(saved.marked);
    assert_eq!(saved.items.len(), 1);
    assert_ne!(next.items_revision, saved.items_revision);
    assert_eq!(next.body_revision, saved.body_revision);
    d.dispatch(DeleteMark);
    assert!(!d.screen().marked);
    assert!(d.screen().items.is_empty());
}

#[test]
fn result_navigation_uses_hit_count_and_page_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Search("不存在".into()));
    assert!(!d.screen().enabled(&NextMatch(false)));
    d.dispatch(Search("山色".into()));
    let first = d.screen();
    assert_eq!(first.active_hit, first.body.find("山色"));
    assert!(first.enabled(&NextMatch(false)));
    assert!(first.paged() && !first.can_prev_group && first.can_next_group);
    d.dispatch(ListPage(1));
    let last = d.screen();
    assert!(last.paged() && last.can_prev_group && !last.can_next_group);
    assert_eq!(first.body_revision, last.body_revision);
    assert_ne!(first.items_revision, last.items_revision);
}

#[test]
fn wider_lines_reveal_existing_bookmarks_instead_of_duplicating_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("折行.txt");
    std::fs::write(&path, "江河万里山川日月\n".repeat(20)).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 70.,
        height: 150.,
    });
    d.dispatch(Lines(1));
    d.dispatch(ToggleMark);
    let saved = d.history.recent[0].bookmarks[0];
    assert!(saved > 0 && saved < "江河万里山川日月".len());
    d.dispatch(Home);
    assert!(!d.screen().marked);
    d.dispatch(Resize {
        width: 550.,
        height: 150.,
    });
    assert!(d.screen().marked);
    d.dispatch(Tab(crate::Tab::Marks));
    assert_eq!(d.screen().selected, Some(0));
    d.dispatch(ToggleMark);
    assert!(d.screen().items.is_empty());
    d.dispatch(ToggleMark);
    d.dispatch(DeleteMark);
    assert!(d.screen().items.is_empty());
}

#[test]
fn search_centers_the_hit_and_resizing_stops_following_after_manual_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("查找.txt");
    std::fs::write(&path, "风\n".repeat(30)).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    let row = d.preferences().font_size * d.preferences().line_spacing;
    d.dispatch(Resize {
        width: 300.,
        height: 5.1 * row,
    });
    d.dispatch(Search("风".into()));
    d.dispatch(Item(14));
    assert_eq!(d.screen().active_hit, Some(2 * "风\n".len()));
    d.dispatch(Resize {
        width: 300.,
        height: 3.1 * row,
    });
    assert_eq!(d.screen().active_hit, Some("风\n".len()));
    d.dispatch(Home);
    d.dispatch(Resize {
        width: 300.,
        height: 5.1 * row,
    });
    assert_eq!(d.screen().active_hit, None);
    assert_eq!(d.screen().progress, 0.);
    d.dispatch(Item(29));
    assert_eq!(d.screen().active_hit, Some(4 * "风\n".len()));
}

#[test]
fn repaired_title_reopens_original_path_with_bookmarks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ÈýÌå.txt");
    std::fs::rename(novel(dir.path()), &path).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    assert_eq!(d.screen().title, "三体.txt · TXTReader");
    d.dispatch(Chapter(2));
    d.dispatch(ToggleMark);
    let page = d.screen().body;
    drop(d);

    let mut d = session(dir.path());
    assert_eq!(d.screen().items.as_slice(), ["三体.txt"]);
    assert_eq!(d.history.recent[0].path(), path);
    d.dispatch(Item(0));
    assert_eq!(d.screen().body, page);
    assert!(d.screen().marked);
    assert!(!dir.path().join("三体.txt").exists());
}

#[test]
fn font_family_can_be_changed_and_reset_without_losing_position() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Chapter(1));
    let page = d.screen();
    d.dispatch(FontFamily("Noto Serif CJK SC".into()));
    assert_eq!(d.screen().body, page.body);
    assert_eq!(d.screen().font_size, page.font_size);
    drop(d);
    let mut d = session(dir.path());
    assert_eq!(d.screen().font_family, "Noto Serif CJK SC");
    d.dispatch(FontFamily(String::new()));
    drop(d);
    assert!(session(dir.path()).screen().font_family.is_empty());
}

#[test]
fn end_tracks_the_last_page_until_the_reader_moves_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    for action in [End, Jump(1.)] {
        d.dispatch(action);
        for height in [230., 84., 396.] {
            d.dispatch(Resize {
                width: 140.,
                height,
            });
            assert_eq!(d.screen().progress, 1.);
            assert!(d.screen().body.ends_with("溪流 6 🌉\n"));
            let last = d.screen().body;
            d.dispatch(Lines(1));
            assert_eq!(d.screen().body, last);
        }
        d.dispatch(Page(-1));
        d.dispatch(Resize {
            width: 140.,
            height: 140.,
        });
        assert!(d.screen().progress < 1.);
    }
}

#[test]
fn reflow_keeps_the_same_word_and_reopens_at_the_original_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("断行.txt");
    let text = "星河月色远山苍茫".repeat(150);
    std::fs::write(&path, &text).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(Jump(0.413));
    let offset = d.history.recent[0].position;
    assert!(text.is_char_boundary(offset));
    for width in [109., 487., 112., 900., 109.] {
        d.dispatch(Resize {
            width,
            height: 250.,
        });
        let r = d.reading.as_ref().unwrap();
        let layout = Layout::new(d.size, d.preferences());
        assert!(r.top_line(&layout).contains(&offset));
        let start = r.position;
        d.dispatch(Lines(-1));
        d.dispatch(Lines(1));
        assert_eq!(d.reading.as_ref().unwrap().position, start);
        d.dispatch(Jump(0.413));
    }
    d.dispatch(Font(4));
    drop(d);
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    assert_eq!(d.history.recent[0].position, offset);
    let layout = Layout::new(d.size, d.preferences());
    assert!(
        d.reading
            .as_ref()
            .unwrap()
            .top_line(&layout)
            .contains(&offset)
    );
}
