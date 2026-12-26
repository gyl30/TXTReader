mod fuzz;

use std::path::Path;

use super::*;
use crate::Action::*;

struct Session(Desktop);

impl std::ops::Deref for Session {
    type Target = Desktop;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Session {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Session {
    fn dispatch(&mut self, action: Action) {
        self.0.dispatch(action);
        self.settle();
    }

    fn settle(&mut self) {
        let start = Instant::now();
        while self.0.busy() {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::yield_now();
            self.0.dispatch(Tick);
        }
    }
}

fn session(dir: &Path) -> Session {
    let (history, store) = Store::load_from(dir).unwrap();
    assert!(store.is_some());
    Session(Desktop::with_history(history, store, String::new()))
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
    d.dispatch(DeleteMark);
    assert!(d.screen().items.is_empty());
    d.dispatch(DeleteMark);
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
    assert!(d.screen().items.is_empty());
    assert!(d.screen().loaded);
    assert_eq!(d.screen().selected, None);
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

#[test]
fn boundary_chapter_commands_preserve_the_current_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    for (place, step) in [(Home, -1), (Chapter(5), 1)] {
        d.dispatch(place);
        d.dispatch(Lines(3));
        let page = d.screen().body;
        d.dispatch(Chapter(step));
        assert_eq!(d.screen().body, page);
    }
}

#[test]
fn hidden_bookmark_delete_is_never_persisted() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = novel(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(ToggleMark);
    d.dispatch(Tab(crate::Tab::Marks));
    assert!(!d.key("delete", false, false));
    assert!(d.screen().marked);
    for hide in [Fullscreen, ToggleSidebar] {
        d.dispatch(hide.clone());
        assert!(!d.screen().enabled(&DeleteMark));
        d.key("delete", false, false);
        d.dispatch(DeleteMark);
        d.dispatch(hide);
        assert!(d.screen().marked);
    }
    drop(d);
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    assert!(d.screen().marked);
    d.dispatch(Tab(crate::Tab::Marks));
    assert!(d.screen().enabled(&DeleteMark));
    d.dispatch(DeleteMark);
    assert!(!d.screen().marked);
}

#[test]
fn context_bookmark_identifies_the_clicked_row_and_rejects_stale_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    let s = d.screen();
    let start = s.body.find('\n').unwrap() + 1;
    let end = start + s.body[start..].find('\n').unwrap();
    let toggle = |line| ToggleMarkAt {
        line,
        revision: s.body_revision,
    };
    for bad in [1..2, 0..end, 0..usize::MAX, 0..0] {
        d.dispatch(toggle(bad));
    }
    assert!(d.screen().bookmarks.is_empty());
    d.dispatch(toggle(start..end));
    assert_eq!(d.screen().bookmarks, [start]);
    assert!(!d.screen().marked);
    d.dispatch(Lines(1));
    assert!(d.screen().marked);
    d.dispatch(toggle(start..end));
    assert_eq!(d.screen().bookmarks, [0]);
}

#[test]
fn clear_current_then_continue_and_reopen_without_resurrecting_recents() {
    let dir = tempfile::tempdir().unwrap();
    let path = novel(dir.path());
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(Tab(crate::Tab::Recent));
    assert_eq!(d.screen().clear_count, 1);
    d.dispatch(ClearRecent);
    d.dispatch(ClearRecent);
    d.dispatch(Chapter(2));
    d.dispatch(ToggleMark);
    assert!(d.screen().items.is_empty());
    let page = d.screen().body;
    drop(d);
    let mut d = session(dir.path());
    assert!(d.screen().items.is_empty());
    d.dispatch(Open(path));
    assert!(d.screen().marked);
    assert_eq!(d.screen().body, page);
}

#[test]
fn only_missing_recent_entries_are_removed_even_when_still_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = novel(dir.path());
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(ToggleMark);
    d.dispatch(Tab(crate::Tab::Recent));
    std::fs::write(&path, "").unwrap();
    d.dispatch(Item(0));
    assert_eq!(d.screen().items.len(), 1);
    std::fs::remove_file(&path).unwrap();
    d.dispatch(Item(0));
    assert!(d.screen().items.is_empty());
    assert!(d.screen().loaded && d.screen().marked);
    d.dispatch(Open(novel(dir.path())));
    assert!(d.screen().marked);
}

#[test]
fn new_books_inherit_only_valid_rules_and_saved_rules_take_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let first = novel(dir.path());
    let mut d = session(dir.path());
    d.dispatch(Open(first.clone()));
    d.dispatch(Rule("溪流 [0-9]".into()));
    d.dispatch(Rule("[".into()));
    drop(d);
    let mut d = session(dir.path());
    let second = dir.path().join("other.txt");
    std::fs::write(&second, "溪流 7\n文字\n溪流 8").unwrap();
    d.dispatch(Open(second));
    assert_eq!(d.screen().rule, "溪流 [0-9]");
    assert_eq!(d.screen().items.len(), 2);
    d.dispatch(Rule(String::new()));
    d.dispatch(Open(first));
    assert_eq!(d.screen().rule, "溪流 [0-9]");
}

#[test]
fn background_work_keeps_only_the_latest_open_and_query() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let large = dir.path().join("large.txt");
    std::fs::write(
        &large,
        format!("甲乙🌉\n{}唯一结尾", "春江潮水连海平\n".repeat(20_000)),
    )
    .unwrap();
    let first = novel(dir.path());
    d.0.dispatch(Open(first.clone()));
    d.0.dispatch(Open(dir.path().join("missing")));
    d.0.dispatch(Open(large.clone()));
    assert!(d.screen().busy);
    d.settle();
    assert_eq!(d.screen().book_revision, 1);
    assert_eq!(d.history.recent.len(), 1);
    assert_eq!(d.history.current().path(), large);
    d.0.dispatch(Search("春".into()));
    d.0.dispatch(Search("江".into()));
    d.0.dispatch(Search("唯一结尾".into()));
    assert!(d.busy());
    d.settle();
    assert_eq!(d.screen().query, "唯一结尾");
    assert_eq!(d.screen().items.len(), 1);
    d.0.dispatch(Search("江".into()));
    d.dispatch(Search(String::new()));
    assert!(!d.screen().has_matches);
    d.0.dispatch(Search("潮水".into()));
    d.dispatch(Open(first));
    assert_eq!(d.screen().book_revision, 2);
    assert!(d.screen().query.is_empty());
    assert_eq!(d.screen().tab, crate::Tab::Chapters);
}

#[test]
fn status_uses_utf16_at_the_first_visible_character_even_on_the_last_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mixed.txt");
    let text = format!("🌉河\n{}", "abcdef\n".repeat(100));
    std::fs::write(&path, &text).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Lines(1));
    let pct = 400. / text.encode_utf16().count() as f64;
    assert!(d.screen().status.starts_with(&format!("{pct:.2}%")));
    d.dispatch(End);
    assert!(!d.screen().status.starts_with("100.00%"));
}

#[test]
fn reflowed_bookmarks_delete_the_selected_anchor_not_its_neighbour() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reflow.txt");
    std::fs::write(&path, "青山绿水风物长宜放眼量\n".repeat(40)).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 72.,
        height: 150.,
    });
    d.dispatch(ToggleMark);
    d.dispatch(Lines(1));
    d.dispatch(ToggleMark);
    d.dispatch(Resize {
        width: 500.,
        height: 150.,
    });
    d.dispatch(Tab(crate::Tab::Marks));
    d.dispatch(Item(1));
    assert_eq!(d.screen().selected, Some(1));
    d.dispatch(DeleteMark);
    assert_eq!(d.history.current().bookmarks, [0]);
}

#[test]
fn scrolling_moves_within_a_row_without_invalidating_text_or_losing_the_tail() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    let original = d.screen();
    d.dispatch(Auto);
    let growing = d.screen();
    assert!(growing.body.starts_with(&original.body));
    assert!(growing.body.len() > original.body.len());
    d.scroll = Some(Instant::now() - std::time::Duration::from_millis(100));
    d.dispatch(Tick);
    let moving = d.screen();
    assert!(moving.scroll_y >= 3.);
    assert_eq!(growing.body_revision, moving.body_revision);
    d.dispatch(Auto);
    assert_eq!(d.screen().scroll_y, 0.);
    assert_eq!(original.body, d.screen().body);
}
