mod fuzz;
mod perf;
mod tracking;

use std::path::{Path, PathBuf};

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
        while self.0.pending_work() {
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
fn open_and_search_finish_without_periodic_ticks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("异步.txt");
    std::fs::write(&path, "江水东流。\n".repeat(30000) + "最后一行").unwrap();
    let mut d = session(dir.path());
    let (tx, rx) = std::sync::mpsc::channel();
    d.on_wake(move || tx.send(()).unwrap());
    let wait = || rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap();

    d.0.dispatch(Open(novel(dir.path())));
    d.0.dispatch(Open(path));
    assert!(!d.needs_timer());
    while !d.screen().loaded {
        wait();
        d.0.dispatch(Tick);
    }
    assert_eq!(d.screen().title, "异步");

    d.0.dispatch(Search("流".into()));
    d.0.dispatch(Search(String::new()));
    wait();
    d.0.dispatch(Tick);
    assert!(d.screen().highlights.is_empty());
    d.0.dispatch(Search("最后一行".into()));
    while d.searches.busy() {
        wait();
        d.0.dispatch(Tick);
    }
    let screen = d.screen();
    assert_eq!(screen.search_label, "1 / 1");
    assert_eq!(&screen.body[screen.highlights[0].clone()], "最后一行");
}

#[test]
fn repeating_a_query_steps_through_hits_until_the_query_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("雨夜.txt");
    std::fs::write(
        &path,
        "他说道。\n".to_owned() + &"雨落江面。\n".repeat(20000) + "她说道。",
    )
    .unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.0.dispatch(Search("说道".into()));
    d.dispatch(Search("说道".into()));
    assert_eq!(d.screen().search_label, "1 / 2");
    d.0.dispatch(Search("说道".into()));
    assert_eq!(d.screen().search_label, "2 / 2");
    assert!(d.screen().body.contains("她说道"));
    d.dispatch(Search("说道".into()));
    assert_eq!(d.screen().search_label, "1 / 2");

    d.0.dispatch(Search("雨".into()));
    d.dispatch(Search("说道".into()));
    assert_eq!(d.screen().search_label, "1 / 2");
    d.dispatch(Search("无此词".into()));
    d.0.dispatch(Search("无此词".into()));
    assert_eq!(d.screen().chapter_label, "找到 0 个结果");
    assert!(!d.screen().has_matches);
    d.dispatch(Search(String::new()));
    assert!(d.screen().query.is_empty());
}

#[test]
fn search_can_show_a_first_batch_and_wrap_after_the_full_count_arrives() {
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("长篇.txt");
    let text = "月光照在江面。\n".repeat(240_000);
    std::fs::write(&path, &text).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));

    // 在首批通知处暂停工作线程，让用户操作不依赖线程调度速度。
    let (tx, rx) = mpsc::channel();
    let (resume, paused) = mpsc::channel();
    let paused = Mutex::new(paused);
    let timeout = Duration::from_secs(5);
    d.on_wake(move || {
        if tx.send(()).is_ok() {
            let _ = paused.lock().unwrap().recv_timeout(timeout);
        }
    });
    d.0.dispatch(Search("月光".into()));
    rx.recv_timeout(timeout).unwrap();
    d.0.dispatch(Tick);
    let first = d.screen();
    assert_eq!(first.search_label, "1 / …");
    assert!(first.active_hit.is_some());
    d.0.dispatch(Search("月光".into()));
    assert_eq!(d.screen().search_label, "2 / …");
    d.0.dispatch(NextMatch(true));
    d.0.dispatch(NextMatch(true));
    resume.send(()).unwrap();
    rx.recv_timeout(timeout).unwrap();
    d.0.dispatch(Tick);
    let last = d.screen();
    assert_eq!(last.search_label, "240000 / 240000");
    assert!(last.active_hit.is_some());
}

#[test]
fn dropping_non_txt_keeps_the_book_and_does_not_restrict_manual_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Search("溪流".into()));
    d.dispatch(ToggleMark);
    let before = d.screen();
    for name in ["笔记.txt.md", "无后缀", "文稿.log"] {
        let path = dir.path().join(name);
        std::fs::write(&path, "另一份正文").unwrap();
        d.dispatch(DropFile(path));
        let after = d.screen();
        assert_eq!(after.body, before.body);
        assert_eq!(after.bookmarks, before.bookmarks);
        assert_eq!(after.query, before.query);
        assert_eq!(after.tab, before.tab);
        assert_eq!(d.recent().len(), 1);
        assert!(after.status.contains("txt"));
    }
    d.dispatch(Open(dir.path().join("文稿.log")));
    assert_eq!(d.screen().body.as_ref(), "另一份正文");
}

#[test]
fn dropped_txt_suffix_matches_qt_including_hidden_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    for name in ["正文.TxT", ".TXT", "另一份.txt"] {
        let path = dir.path().join(name);
        std::fs::write(&path, name).unwrap();
        d.dispatch(DropFile(path));
        assert_eq!(d.screen().body.as_ref(), name);
    }
}

#[test]
fn welcome_does_not_change_the_reading_sidebar_preference() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    assert!(!d.screen().enabled(&ToggleSidebar));
    d.dispatch(ToggleSidebar);
    d.dispatch(Open(novel(dir.path())));
    assert!(d.screen().sidebar);
    assert!(d.screen().enabled(&ToggleSidebar));
    d.dispatch(ToggleSidebar);
    assert!(!d.screen().sidebar);
    drop(d);

    let mut d = session(dir.path());
    d.dispatch(ToggleSidebar);
    d.dispatch(Item(0));
    assert!(d.screen().loaded);
    assert!(!d.screen().sidebar);
}

#[test]
fn welcome_keeps_recent_books_when_reading_shortcuts_are_pressed() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.flush();
    drop(d);
    let mut d = session(dir.path());
    let recent = d.screen().items;
    assert_eq!(recent.len(), 1);
    d.key("'", false, false);
    assert_eq!(d.screen().items, recent);
    assert_eq!(d.tab(), crate::Tab::Recent);
}

#[test]
fn searches_keep_trimmed_hits_in_the_list_but_only_paint_complete_matches() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("段落.txt");
    std::fs::write(&path, "　月光\n窗前　月光").unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Search("　月光".into()));
    let screen = d.screen();
    assert_eq!(screen.items.len(), 2);
    assert_eq!(screen.active_hit, None);
    let second = screen.body.find("　月光").unwrap();
    assert_eq!(screen.highlights.len(), 1);
    assert_eq!(screen.highlights[0], second..second + "　月光".len());
    d.dispatch(NextMatch(false));
    let screen = d.screen();
    assert_eq!(
        screen.active_hit.unwrap(),
        screen.body.find("　月光").unwrap()
    );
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
    d.dispatch(Speed(57));
    d.dispatch(Tick);
    assert!(d.screen().progress > 0.);
    d.dispatch(Jump(1.));
    assert!(text.ends_with(d.screen().body.as_ref()));
    assert_eq!(d.screen().progress, 1.);
}

#[test]
fn search_preserves_hidden_sidebar_and_clear_only_leaves_results() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Tab(crate::Tab::Chapters));
    d.dispatch(ToggleSidebar);
    d.dispatch(Search("溪流".into()));
    assert_eq!(d.screen().search_label, "1 / 6");
    assert!(!d.screen().sidebar);
    d.dispatch(NextMatch(true));
    assert_eq!(d.screen().search_label, "6 / 6");
    assert!(!d.screen().sidebar);
    d.dispatch(Search(String::new()));
    assert!(!d.screen().sidebar);
    assert_eq!(d.tab(), crate::Tab::Chapters);
    for tab in [crate::Tab::Marks, crate::Tab::Recent] {
        d.dispatch(Search("溪流".into()));
        d.dispatch(Tab(tab));
        d.dispatch(Search(String::new()));
        assert!(!d.screen().has_matches);
        assert_eq!(d.tab(), tab);
    }
}

#[test]
fn search_reaches_the_last_group_and_wraps_beyond_one_hundred_thousand_hits() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("长篇.txt");
    let text = format!("{}月在江心\n月上船头\n", "月落\n".repeat(100_000));
    std::fs::write(&path, text).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Search("月".into()));
    assert_eq!(d.screen().search_label, "1 / 100002");
    d.dispatch(NextMatch(true));
    let last = d.screen();
    assert_eq!(last.search_label, "100002 / 100002");
    assert_eq!(&**last.items, ["月在江心", "月上船头"]);
    assert_eq!(last.selected, Some(1));
    assert!(last.can_prev_group && !last.can_next_group);
    assert!(last.body[last.active_hit.unwrap()..].starts_with("月上船头"));
    d.dispatch(Item(0));
    assert_eq!(d.screen().search_label, "100001 / 100002");
    d.dispatch(NextMatch(false));
    d.dispatch(NextMatch(false));
    assert_eq!(d.screen().search_label, "1 / 100002");
    assert_eq!(d.screen().selected, Some(0));
}

#[test]
fn browsing_results_survives_reading_until_the_next_match_is_requested() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("导航.txt");
    let text = (1..=3)
        .map(|chapter| format!("第{chapter}章 山海\n{}", "竹林\n".repeat(240)))
        .collect::<String>();
    std::fs::write(&path, text).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Search("竹林".into()));
    d.dispatch(ListPage(1));
    for action in [Page(1), Page(-1), Chapter(1), ToggleMark] {
        d.dispatch(action);
        let s = d.screen();
        assert_eq!(s.tab, crate::Tab::Matches);
        assert!(s.can_prev_group && s.can_next_group);
        assert_eq!(s.search_label, "1 / 720");
        assert_eq!(s.selected, None);
    }
    d.dispatch(NextMatch(false));
    let s = d.screen();
    assert!(!s.can_prev_group);
    assert_eq!(s.search_label, "2 / 720");
    assert_eq!(s.selected, Some(1));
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
fn paper_controls_heading_color_even_when_the_window_theme_differs() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    for _ in 0..6 {
        d.dispatch(Background);
    }
    let s = d.screen();
    assert_eq!(s.theme, crate::theme::Theme::Light);
    assert_eq!(
        (s.paper, s.ink, s.heading_ink),
        (0xFAF8EF, 0x222222, 0x1C4BA0)
    );
    assert_eq!(&s.body[s.heading_ranges().next().unwrap()], "第1章 山海");
    assert_eq!(s.heading_space(), 0.);
    d.dispatch(Dynamic);
    let dynamic = d.screen();
    assert_eq!(dynamic.heading_ink, dynamic.ink);
    d.dispatch(Dynamic);
    assert_eq!(d.screen().heading_ink, s.heading_ink);
}

#[test]
fn sidebar_width_survives_restart_and_invalid_measurements() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(SidebarWidth(348.));
    d.dispatch(SidebarWidth(f32::NAN));
    d.dispatch(ToggleSidebar);
    drop(d);
    let mut d = session(dir.path());
    d.dispatch(ToggleSidebar);
    assert_eq!(d.screen().sidebar_width, 348.);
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
    assert_eq!((s.font_size, s.width), (96., 320.));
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
fn title_omits_only_the_final_extension_and_recent_keeps_the_file_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    assert_eq!(d.screen().title, "TXT 小说阅读器");
    for (file, title) in [
        ("三体.第一部.TXT", "三体.第一部"),
        ("风声.txt.txt", "风声.txt"),
        ("A&B #50%.txt", "A&B #50%"),
        ("无后缀", "无后缀"),
        ("夏夜.卷一.md", "夏夜.卷一"),
    ] {
        let path = dir.path().join(file);
        std::fs::write(&path, "正文").unwrap();
        d.dispatch(Open(path.clone()));
        let screen = d.screen();
        assert_eq!(screen.title, title);
        assert_eq!(screen.recent_files[0].name, file);
        assert_eq!(d.recent()[0].path(), path);
    }
}

#[test]
fn repaired_title_reopens_original_path_with_bookmarks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ÈýÌå.txt");
    std::fs::rename(novel(dir.path()), &path).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    assert_eq!(d.screen().title, "三体");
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
                width: 420.,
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
            width: 420.,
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
fn clicking_the_current_chapter_preserves_the_scrolled_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    for i in [0, 2, 5] {
        d.dispatch(Item(i));
        assert!(d.screen().body.starts_with(&format!("第{}章", i + 1)));
        assert!(d.key("f", true, false));
        assert!(d.key("j", false, false));
        let page = d.screen();
        assert_eq!(page.selected, Some(i));
        assert!(page.progress > 0.);
        d.dispatch(Item(i));
        let same = d.screen();
        assert_eq!(same.progress, page.progress);
        assert_eq!(same.scroll_y, page.scroll_y);
        assert_eq!(same.body, page.body);
    }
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
    d.dispatch(ToggleSidebar);
    assert!(!d.screen().enabled(&DeleteMark));
    d.dispatch(DeleteMark);
    assert!(d.screen().marked);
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
fn empty_recent_book_returns_to_welcome_without_removing_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = novel(dir.path());
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(ToggleMark);
    d.dispatch(Tab(crate::Tab::Recent));
    std::fs::write(&path, "").unwrap();
    d.dispatch(Item(0));
    assert_eq!(d.screen().items.len(), 1);
    assert!(!d.screen().loaded);
    d.dispatch(Open(novel(dir.path())));
    assert!(d.screen().marked);
}

#[test]
fn empty_book_dismisses_old_reader_and_preserves_progress_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let welcome = d.screen();
    let first = novel(dir.path());
    let empty = dir.path().join("空.txt");
    std::fs::write(&empty, "").unwrap();
    d.dispatch(Open(first.clone()));
    d.dispatch(Search("溪流".into()));
    d.dispatch(NextMatch(false));
    d.dispatch(ToggleMark);
    d.dispatch(Auto);
    let reading = d.screen();
    assert!(reading.scrolling && reading.marked && reading.has_matches);
    assert!(reading.progress > 0.);
    d.dispatch(Open(empty));
    let failed = d.screen();
    assert!(!failed.loaded && !failed.scrolling);
    assert_eq!(failed.title, welcome.title);
    assert_eq!(failed.body, welcome.body);
    assert!(failed.query.is_empty() && failed.highlights.is_empty());
    assert_eq!(failed.tab, crate::Tab::Recent);
    assert_eq!(failed.items.len(), 1);
    assert!(failed.status.contains("空.txt"));
    assert_ne!(failed.book_revision, reading.book_revision);
    assert_ne!(failed.body_revision, reading.body_revision);
    assert_ne!(failed.items_revision, reading.items_revision);
    drop(d);
    let mut d = session(dir.path());
    d.dispatch(Open(first));
    assert_eq!(d.screen().bookmarks, reading.bookmarks);
    assert_eq!(d.screen().progress, reading.progress);
}

#[test]
fn only_missing_recent_entries_are_removed_even_when_still_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = novel(dir.path());
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(ToggleMark);
    d.dispatch(Tab(crate::Tab::Recent));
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
    drop(d);
    let mut d = session(dir.path());
    let third = dir.path().join("third.txt");
    std::fs::write(&third, "溪流 1\n正文\n溪流 2").unwrap();
    d.dispatch(Open(third));
    assert_eq!(d.screen().rule, "溪流 [0-9]");
    assert_eq!(d.screen().items.len(), 2);
}

#[test]
fn opening_with_an_invalid_stored_rule_repairs_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.history.default_rule = "第(".into();
    d.dispatch(Open(novel(dir.path())));
    assert_eq!(d.screen().items.len(), 6);
    assert_eq!(d.screen().rule, book::DEFAULT_CHAPTER_RULE);
    drop(d);
    assert!(session(dir.path()).history.default_rule.is_empty());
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
fn scrolling_uses_the_qt_interval_and_remembers_adjustments() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Auto);
    let interval = |d: &Desktop| (1000. / d.preferences().speed).round() as i32;
    assert_eq!(interval(&d), 60);
    d.dispatch(Speed(1));
    assert_eq!(interval(&d), 59);
    d.dispatch(Speed(-1));
    d.dispatch(Speed(-1));
    assert_eq!(interval(&d), 61);
    d.dispatch(Auto);
    assert!(d.screen().enabled(&Speed(1)));
    d.dispatch(Speed(1));
    assert!(!d.screen().scrolling);
    drop(d);
    let mut d = session(dir.path());
    assert_eq!(interval(&d), 60);
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Auto);
    d.dispatch(Speed(i32::MAX));
    assert_eq!(interval(&d), 3);
}

#[test]
fn scrolling_waits_for_the_heading_and_paragraph_space() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Auto);
    let start = d.screen();
    let step = start.line_height() + start.paragraph_gap();
    let first_step = start.heading_space() + step;
    for (offset, expected) in [
        (step - 1., 0),
        (first_step + 1., 1),
        (step - 1., 1),
        (step + 1., 2),
    ] {
        d.reading.as_mut().unwrap().pixels = f64::from(offset);
        d.scroll = Some(Instant::now());
        d.dispatch(Tick);
        let top = d.reading.as_ref().unwrap().position;
        assert_eq!(start.body[..top].lines().count(), expected);
    }
}

#[test]
fn automatic_scrolling_follows_the_rendered_row_after_an_indent() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("夜航.txt");
    let text = "　　李清风哈哈一笑，说道：“渡口的最后一盏灯还亮着。”\n";
    std::fs::write(&path, text.repeat(30)).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Auto);
    let page = d.screen();
    let next = page.body.find("道").unwrap();
    d.report_rows(page.body_revision, 600., vec![(next, 120.)]);
    d.reading.as_mut().unwrap().pixels = 115.;
    d.scroll = Some(Instant::now());
    d.dispatch(Tick);
    assert_eq!(d.screen().body, page.body);
    d.reading.as_mut().unwrap().pixels = 122.;
    d.scroll = Some(Instant::now());
    d.dispatch(Tick);
    let wrapped = d.screen();
    assert!(wrapped.body.starts_with("道：“渡口"));
    assert!(!wrapped.indent);
    assert!((2.0..3.0).contains(&wrapped.scroll_y));

    let next = wrapped.body.find('\n').unwrap() + 1;
    d.report_rows(wrapped.body_revision, 600., vec![(next, 150.)]);
    d.report_rows(page.body_revision, 600., vec![(3, 120.)]);
    d.reading.as_mut().unwrap().pixels = 152.;
    d.scroll = Some(Instant::now());
    d.dispatch(Tick);
    assert!(d.screen().body.starts_with("李清风"));
    assert!(d.screen().indent);
}

#[test]
fn manual_scroll_uses_visible_wraps_and_reverses_each_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("换行.txt");
    let text = "　　李清风哈哈一笑，说道：“渡口的最后一盏灯还亮着。”\n\n　　船头雨声渐密。\n";
    std::fs::write(&path, text.repeat(30)).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 900.,
        height: 660.,
    });
    for (action, reverse, expected, residual) in [
        (Lines(1), Lines(-1), "道：“", 0.),
        (Lines(3), Lines(-3), "船头", 0.),
        (
            Scroll {
                unit: ScrollUnit::HalfPage,
                backwards: false,
            },
            Scroll {
                unit: ScrollUnit::HalfPage,
                backwards: true,
            },
            "还亮着",
            108.,
        ),
    ] {
        let page = d.screen();
        let rows = [("道", 111.), ("还亮着", 222.), ("船头", 371.)]
            .map(|(word, top)| (page.body.find(word).unwrap(), top));
        d.report_rows(page.body_revision, 900., rows.to_vec());
        d.dispatch(action);
        assert!(d.screen().body.starts_with(expected));
        assert_eq!(d.screen().scroll_y, residual);
        d.dispatch(reverse);
        assert_eq!(d.screen().body, page.body);
        assert_eq!(d.screen().scroll_y, 0.);
    }
}

#[test]
fn saving_uses_the_scroll_timer_until_scrolling_stops() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Auto);
    d.feedback = None;
    d.last_save = Instant::now() - std::time::Duration::from_secs(3);
    d.scroll = Some(Instant::now() - std::time::Duration::from_millis(250));
    d.0.dispatch(Tick);
    assert!(d.saving());
    assert!(!d.needs_timer());
    d.dispatch(Auto);
    assert!(!d.saving());
    let expected = d.screen().scroll_y;
    assert!(expected > 0.);
    drop(d);
    let mut reopened = session(dir.path());
    reopened.dispatch(Open(novel(dir.path())));
    assert_eq!(reopened.screen().scroll_y, expected);
}

#[test]
fn a_delayed_timer_does_not_scroll_through_unread_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Auto);
    d.dispatch(Speed(57));
    let before = d.screen();
    d.scroll = Some(Instant::now() - std::time::Duration::from_secs(3));
    d.dispatch(Tick);
    let resumed = d.screen();
    assert_eq!(resumed.body, before.body);
    assert_eq!(resumed.scroll_y, before.scroll_y);
    assert!(resumed.scrolling);
    d.scroll = Some(Instant::now() - std::time::Duration::from_millis(24));
    d.dispatch(Tick);
    assert!(d.screen().scroll_y > resumed.scroll_y);
}

#[test]
fn suspended_ticks_preserve_the_reading_position_and_auto_scroll_intent() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Auto);
    d.set_suspended(true);
    d.scroll = Some(Instant::now() - std::time::Duration::from_secs(5));
    d.dispatch(Tick);
    assert_eq!(d.screen().scroll_y, 0.);
    assert!(d.screen().scrolling);

    let resumed = Instant::now();
    d.set_suspended(false);
    assert!(d.scroll.unwrap() >= resumed);
    d.dispatch(Auto);
    d.set_suspended(true);
    d.set_suspended(false);
    assert!(!d.screen().scrolling);
}

#[test]
fn partial_scroll_reuses_the_page_only_when_the_next_row_fits() {
    let height = 660.;
    let step = 150.;
    for (extra, reuse) in [(step - 1., false), (step, true)] {
        let dir = tempfile::tempdir().unwrap();
        let mut d = session(dir.path());
        d.dispatch(Open(novel(dir.path())));
        d.dispatch(Resize {
            width: 900.,
            height,
        });
        let page = d.screen();
        let next = page.body.find('\n').unwrap() + 1;
        d.report_rows(
            page.body_revision,
            height + extra,
            vec![(next, f64::from(step))],
        );
        d.dispatch(ScrollPixels(80.));
        let after = d.screen();
        assert_eq!(after.scroll_y, 80.);
        if reuse {
            assert_eq!(after.body_revision, page.body_revision);
        } else {
            assert!(after.body.len() > page.body.len());
        }
    }
}

#[test]
fn scrolling_moves_within_a_row_without_invalidating_text_or_losing_the_tail() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    let original = d.screen();
    d.dispatch(Auto);
    let growing = d.screen();
    assert!(growing.body.starts_with(original.body.as_ref()));
    assert!(growing.body.len() > original.body.len());
    d.scroll = Some(Instant::now() - std::time::Duration::from_millis(100));
    d.dispatch(Tick);
    let moving = d.screen();
    assert!(moving.scroll_y > 0.);
    assert_eq!(growing.body_revision, moving.body_revision);
    d.dispatch(Auto);
    let paused = d.screen();
    assert!(!paused.scrolling);
    assert_eq!(paused.scroll_y, moving.scroll_y);
    assert_eq!(paused.body, moving.body);
    d.dispatch(Auto);
    assert_eq!(d.screen().scroll_y, paused.scroll_y);
    d.dispatch(Auto);
    d.dispatch(Home);
    assert_eq!(d.screen().scroll_y, 0.);
    assert_eq!(original.body, d.screen().body);
}

#[test]
fn page_turns_follow_the_rendered_wraps_and_ignore_old_frames() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("夜航.txt");
    let text = "第1章 夜航\n001 WELCOME TO MOONLIGHT BAY 夜\n002 江水\n003 新月\n";
    std::fs::write(&path, text).unwrap();
    d.dispatch(Open(path));
    let first = d.screen();
    let second = text.find("BAY").unwrap();
    first.report_visible(second);
    d.dispatch(Page(1));
    let page = d.screen();
    assert_eq!(page.body.as_ref(), &text[second..]);
    assert!(!page.indent);
    assert_eq!(first.headings.as_ref(), [0]);
    let third = page.body.find("002").unwrap();
    page.report_visible(third);
    first.report_visible(1);
    d.report_visible(first.body_revision, 1);
    d.dispatch(Page(1));
    assert!(d.screen().body.starts_with("002"));
    assert!(d.screen().indent);
    d.dispatch(Page(-1));
    assert_eq!(d.screen().body, page.body);
    d.dispatch(Page(-1));
    assert_eq!(d.screen().body, first.body);
}

#[test]
fn rendering_preserves_source_offsets_across_indents_and_heading_changes() {
    use crate::tracking::TrackedText;
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let text = "第1章 山\n风起🌉\n第2章 海\n浪涌\n";
    let path = dir.path().join("短篇.txt");
    std::fs::write(&path, text).unwrap();
    d.dispatch(Open(path));
    let screen = d.screen();
    let page = TrackedText::for_screen(&screen);
    assert_eq!(
        page.text,
        "　　第1章 山\n　　风起🌉\n　　第2章 海\n　　浪涌\n"
    );
    let start = text.find("风起").unwrap();
    let range = start..start + "风起🌉".len();
    let shown = page.display(range.clone());
    assert_eq!(&page.text[shown.clone()], "风起🌉");
    assert_eq!(page.source(shown), range);
    d.dispatch(Search("浪".into()));
    assert_eq!(d.screen().items[0], "浪涌");
    d.dispatch(Fullscreen);
    assert!(d.screen().sidebar);
    d.dispatch(ToggleSidebar);
    assert!(!d.screen().sidebar);
}

#[test]
fn measured_match_keeps_context_and_does_not_follow_manual_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("查找.txt");
    std::fs::write(&path, "甲\n乙\n丙\n月光\n河流\n岸边\n雾散\n").unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 380.,
        height: 260.,
    });
    d.dispatch(Search("月光".into()));
    let first = d.screen();
    assert!(first.body.starts_with("丙\n月光"));
    first.report_visible(first.body.len());
    d.report_match(first.body_revision.wrapping_sub(1), 160, 260);
    assert!(!d.needs_reflow());
    d.report_match(first.body_revision, 160, 260);
    assert!(d.needs_reflow());
    d.dispatch(Tick);
    let aligned = d.screen();
    assert_eq!(aligned.scroll_y, 30.);
    assert_eq!(aligned.active_hit, first.active_hit);
    assert_eq!(aligned.progress, first.progress);
    aligned.report_visible(aligned.body.len());
    d.report_match(aligned.body_revision, 160, 260);
    assert!(!d.needs_reflow());

    d.dispatch(Lines(1));
    let manual = d.screen();
    assert!(manual.active_hit.is_some());
    manual.report_visible(manual.body.len());
    d.report_match(manual.body_revision, 160, 260);
    assert!(!d.needs_reflow());
}

#[test]
fn measured_clipping_reveals_the_active_match_and_book_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("查找.txt");
    let text = "甲乙\n丙丁\n最后一行\n";
    std::fs::write(&path, text).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Search("丙丁".into()));
    let first = d.screen();
    first.report_visible("甲乙\n丙".len());
    assert!(d.needs_reflow());
    d.dispatch(Tick);
    assert_eq!(d.screen().active_hit, Some(0));
    d.dispatch(End);
    d.screen().report_visible("甲乙\n丙丁\n".len());
    assert!(d.needs_reflow());
    d.dispatch(Tick);
    assert_eq!(d.screen().body.as_ref(), "最后一行\n");
    assert_eq!(d.screen().progress, 1.);
}

#[test]
fn invalid_measurements_cannot_split_a_utf8_character_or_escape_a_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    for end in [0, 1, usize::MAX] {
        d.dispatch(Home);
        let page = d.screen();
        let expected = page.body.len();
        d.report_visible(page.body_revision, end);
        d.dispatch(Page(1));
        assert_eq!(d.history.current().position, expected);
    }
}

#[test]
fn blank_paragraphs_do_not_fill_pages_or_shift_bookmarks_and_matches() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("间隔.txt");
    let gap = "\n　 \t\n".repeat(5000);
    let text = format!("{gap}第1章 天\n{gap}　 风🌉  \n{gap}第2章 海\n　浪起\n{gap}");
    std::fs::write(&path, &text).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    let first = d.screen();
    assert_eq!(first.body.as_ref(), "第1章 天\n风🌉\n第2章 海\n浪起\n");
    let sea = first.body.find("第2章").unwrap();
    let wind = first.body.find('风').unwrap();
    assert_eq!(first.headings.as_ref(), [0, sea]);
    d.dispatch(ToggleMark);
    assert_eq!(d.recent()[0].bookmarks, [text.find('第').unwrap()]);
    d.dispatch(ToggleMark);
    d.dispatch(ToggleMarkAt {
        line: wind..wind + "风🌉".len(),
        revision: first.body_revision,
    });
    assert_eq!(d.recent()[0].bookmarks, [text.find('风').unwrap()]);
    assert_eq!(d.screen().bookmarks, [wind]);
    first.report_visible(wind);
    d.dispatch(Page(1));
    assert_eq!(d.screen().body.as_ref(), &first.body[wind..]);
    assert!(d.screen().marked);
    assert_eq!(d.recent()[0].position, text.find('风').unwrap());
    d.dispatch(Page(-1));
    assert_eq!(d.screen().body, first.body);
    d.dispatch(Search("浪起".into()));
    let s = d.screen();
    assert_eq!(s.active_hit, s.body.find("浪起"));
    assert_eq!(&s.body[s.highlights[0].clone()], "浪起");
    d.dispatch(Tab(crate::Tab::Chapters));
    d.dispatch(Item(1));
    assert_eq!(d.screen().body.as_ref(), "第2章 海\n浪起\n");
    d.dispatch(End);
    assert_eq!(d.screen().progress, 1.);
    assert!(d.screen().body.ends_with("浪起\n"));
}

#[test]
fn single_row_pages_step_over_empty_paragraphs_in_both_directions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("行.txt");
    std::fs::write(&path, "  \n甲\n　\n \n乙\n\n丙\n\n").unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 360.,
        height: 32.,
    });
    assert_eq!(d.screen().body.as_ref(), "甲\n");
    d.screen().report_visible("甲".len());
    for (action, row) in [
        (Page(1), "乙"),
        (Page(1), "丙"),
        (Lines(-1), "乙"),
        (Lines(-1), "甲"),
        (Lines(1), "乙"),
        (End, "丙"),
    ] {
        d.dispatch(action);
        assert_eq!(d.screen().body.trim(), row);
    }
}

#[test]
fn long_chapter_titles_keep_their_suffix_in_lists_and_status() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let title = format!("第1章 {}尾声", "山🌊".repeat(90));
    let path = dir.path().join("长章名.txt");
    std::fs::write(&path, format!("{title}\n正文")).unwrap();
    d.dispatch(Open(path));
    let s = d.screen();
    assert_eq!(s.items[0], title);
    assert!(s.status.contains(&title));
    assert!(s.heading_ranges().next().is_none());
    d.dispatch(ToggleMark);
    d.dispatch(Tab(crate::Tab::Marks));
    assert!(d.screen().items[0].starts_with(&title));
}

#[test]
fn whole_book_rules_do_not_copy_the_entire_book_into_each_label() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("长匹配.txt");
    let text = "溪流🌊\n".repeat(2000);
    std::fs::write(&path, &text).unwrap();
    d.dispatch(Rule("(?s).+".into()));
    d.dispatch(Open(path));
    let s = d.screen();
    assert_eq!(s.items.len(), 1);
    assert!(text.starts_with(&s.items[0]));
    assert!(s.items[0].len() <= 4096);
    assert!(s.status.len() < 4200);
}

#[test]
fn bookmark_labels_identify_the_chapter_even_with_repeated_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(ToggleMark);
    d.dispatch(Lines(1));
    d.dispatch(ToggleMark);
    d.dispatch(Chapter(1));
    d.dispatch(Lines(1));
    d.dispatch(ToggleMark);
    d.dispatch(Tab(crate::Tab::Marks));
    let list = d.screen();
    assert_eq!(list.items.len(), 3);
    assert!(list.items[0].contains("本章开头"), "{:?}", list.items);
    for (i, title) in [(1, "第1章 山海"), (2, "第2章 山海")] {
        assert!(list.items[i].contains(title));
        assert!(list.items[i].contains("山色空濛。"));
    }
    assert_eq!(list.items[1], "第1章 山海\n山色空濛。");
    assert_eq!(list.item_hints[0], "第1章 山海\n本章开头\n进度: 0.00%");
    let position = d.history.current().position;
    d.dispatch(DeleteMarkAt(usize::MAX));
    assert_eq!(d.screen().items.len(), 3);
    let current = d.screen().items_revision;
    d.delete_bookmark(0, current);
    d.delete_bookmark(0, current);
    assert_eq!(d.history.current().position, position);
    assert_eq!(d.screen().items[0], list.items[1]);
    d.dispatch(Item(0));
    d.feedback.as_mut().unwrap().until = Instant::now();
    d.dispatch(Tick);
    assert_eq!(d.screen().chapter_label, "第1章 山海");
    d.dispatch(DeleteMark);
    assert_eq!(d.screen().items[0], list.items[2]);
}

#[test]
fn bookmarks_keep_the_opening_text_under_synthetic_titles() {
    for (text, title) in [
        ("风从河面吹来。\n船尾的灯亮了。", "[全文]"),
        ("风从河面吹来。\n第1章 夜航\n船尾的灯亮了。", "[前言]"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("夜航.txt");
        std::fs::write(&path, text).unwrap();
        let mut d = session(dir.path());
        d.dispatch(Open(path));
        d.dispatch(ToggleMark);
        d.dispatch(Tab(crate::Tab::Marks));
        let marks = d.screen();
        assert_eq!(marks.items[0], format!("{title}\n风从河面吹来。"));
    }
}

#[test]
fn empty_lists_give_guidance_without_selectable_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Tab(crate::Tab::Marks));
    let marks = d.screen();
    assert!(marks.items.is_empty());
    assert!(marks.empty_hint.contains("按 M"));
    assert!(!marks.enabled(&DeleteMark));
    d.dispatch(ToggleMark);
    assert!(d.screen().empty_hint.is_empty());
    d.dispatch(Search("找不到的词".into()));
    let matches = d.screen();
    assert!(matches.items.is_empty());
    assert!(matches.empty_hint.contains("没有搜索结果"));
    assert!(!matches.enabled(&NextMatch(false)));
    assert!(matches.search_label.is_empty());
    assert_eq!(matches.chapter_label, "找到 0 个结果");
    assert!(matches.search_feedback);
    d.feedback.as_mut().unwrap().until = Instant::now();
    d.dispatch(Tick);
    assert!(!d.screen().search_feedback);
    d.dispatch(Search("溪流".into()));
    assert!(d.screen().empty_hint.is_empty());
    assert!(d.screen().enabled(&NextMatch(false)));
}

#[test]
fn pixel_scroll_keeps_fractional_motion_across_paragraphs() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    let origin = d.screen();
    let step = f64::from(origin.line_height() + origin.paragraph_gap());
    d.dispatch(Auto);
    d.dispatch(ScrollPixels(0.25));
    assert!(!d.screen().scrolling);
    assert_eq!(d.screen().scroll_y, 0.25);
    let revision = d.screen().body_revision;
    d.dispatch(ScrollPixels(0.5));
    assert_eq!(d.screen().scroll_y, 0.75);
    assert_eq!(d.screen().body_revision, revision);
    d.dispatch(ScrollPixels(step));
    assert!(d.screen().body.starts_with("山色空濛。"));
    assert_eq!(d.screen().scroll_y, 0.75);
    d.dispatch(ScrollPixels(-step));
    assert!(d.screen().body.starts_with("第1章 山海"));
    assert_eq!(d.screen().scroll_y, 0.75);
    d.dispatch(ScrollPixels(-0.75));
    assert_eq!(d.screen().body, origin.body);
    assert_eq!(d.screen().scroll_y, 0.);
}

#[test]
fn pixel_scroll_ignores_horizontal_or_invalid_input_and_bounds_large_deltas() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Resize {
        width: 800.,
        height: 501.,
    });
    d.dispatch(Auto);
    assert!(matches!(Action::wheel_step(120.), Some(Lines(3))));
    assert!(matches!(Action::wheel_step(-1.), Some(Lines(-3))));
    d.dispatch(Lines(0));
    assert!(d.screen().scrolling);
    for dy in [0., -0., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(Action::wheel_step(dy).is_none());
        d.dispatch(ScrollPixels(dy));
        assert!(d.screen().scrolling);
        assert_eq!(d.screen().scroll_y, 0.);
    }
    d.dispatch(ScrollPixels(501.));
    let page = d.screen();
    d.dispatch(Home);
    d.dispatch(ScrollPixels(f64::MAX));
    assert_eq!(d.screen().body, page.body);
    assert_eq!(d.screen().scroll_y, page.scroll_y);
    d.dispatch(ScrollPixels(-f64::MAX));
    assert_eq!(d.recent()[0].position, 0);
    assert_eq!(d.screen().scroll_y, 0.);
}

#[test]
fn reopening_restores_a_partially_scrolled_first_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = novel(dir.path());
    for pixels in [35.5, 0.] {
        let mut reader = session(dir.path());
        reader.dispatch(Open(path.clone()));
        reader.dispatch(Home);
        reader.dispatch(ScrollPixels(pixels));
        let page = reader.screen();
        assert_eq!(reader.recent()[0].position, 0);
        assert_eq!(page.scroll_y, pixels as f32);
        drop(reader);

        let mut reopened = session(dir.path());
        reopened.dispatch(Open(path.clone()));
        assert_eq!(reopened.screen().body, page.body);
        assert_eq!(reopened.screen().scroll_y, page.scroll_y);
    }
}

#[test]
fn keyboard_scroll_counts_pixels_through_chapter_and_paragraph_space() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("夜航.txt");
    let text = (1..=3)
        .map(|i| {
            format!(
                "第{i}章 夜航\n风从河面吹来。\n船尾的灯亮了。\n岸边有人招手。\n钟声传到对岸。\n"
            )
        })
        .collect::<String>();
    std::fs::write(&path, &text).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 800.,
        height: 605.,
    });
    for i in 1..=2 {
        let start = text.find(&format!("第{i}章")).unwrap();
        let second = start + text[start..].find("船尾").unwrap();
        let origin = d.screen();
        for _ in 0..1 {
            assert!(d.key("j", false, false));
        }
        d.key("m", false, false);
        assert_eq!(d.recent()[0].bookmarks.last(), Some(&start));
        assert_eq!(d.screen().scroll_y, origin.line_height().round());
        for _ in 0..2 {
            d.key("j", false, false);
        }
        d.key("m", false, false);
        assert_eq!(d.recent()[0].bookmarks.last(), Some(&second));
        for _ in 0..3 {
            d.key("k", false, false);
        }
        assert_eq!(d.screen().body, origin.body);
        assert_eq!(d.screen().scroll_y, 0.);
        d.key("]", false, false);
        d.key("]", false, false);
    }
}

#[test]
fn control_page_motions_use_the_reading_height_and_keep_partial_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("江面.txt");
    let text = format!(
        "第1章 江面\n{}",
        (1..=50).map(|n| format!("灯{n}\n")).collect::<String>()
    );
    std::fs::write(&path, &text).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    for (height, full, half) in [(501., 501., 251.), (380., 380., 190.), (99., 99., 50.)] {
        d.dispatch(Resize {
            width: 800.,
            height,
        });
        d.dispatch(Home);
        for (forward, back, step) in [("f", "b", full), ("d", "u", half)] {
            let initial = d.screen();
            assert!(d.key(forward, true, false));
            let shifted = d.screen();
            let offset = d.recent()[0].position;
            let rows = text[..offset].lines().count();
            let gap = if rows > 0 {
                initial.heading_space()
            } else {
                0.
            };
            let moved = gap
                + rows as f32 * (initial.line_height() + initial.paragraph_gap())
                + shifted.scroll_y;
            assert!(
                (moved - step).abs() < 0.01,
                "height={height} Ctrl+{forward}: moved={moved} expected={step}"
            );
            assert!(d.key(back, true, false));
            assert_eq!(d.screen().body, initial.body);
            assert_eq!(d.screen().scroll_y, initial.scroll_y);
        }
    }
}

#[test]
fn control_page_motions_do_not_scroll_past_a_measured_wrap() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("折行.txt");
    let text = format!(
        "{}风从河面吹来。船尾灯亮。\n{}",
        "岸边\n".repeat(12),
        "江上\n".repeat(20)
    );
    std::fs::write(&path, text).unwrap();
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 900.,
        height: 601.,
    });
    for _ in 0..12 {
        d.dispatch(Lines(1));
    }
    let before = d.screen();
    let wrap = before.body.find("船尾").unwrap();
    before.report_visible(wrap);
    assert!(d.key("f", true, false));
    let page = d.screen();
    assert!(page.body.starts_with("船尾"));
    assert!(
        page.scroll_y < page.line_height(),
        "offset={} line={}",
        page.scroll_y,
        page.line_height()
    );
    assert!(d.key("b", true, false));
    assert_eq!(d.screen().body, before.body);
}

#[test]
fn height_change_preserves_the_native_wrap_at_the_top() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = dir.path().join("折行.txt");
    std::fs::write(
        &path,
        format!("风从河面吹来。船尾灯亮。\n{}", "江上\n".repeat(20)),
    )
    .unwrap();
    d.dispatch(Open(path.clone()));
    d.dispatch(Resize {
        width: 900.,
        height: 300.,
    });
    let first = d.screen();
    first.report_visible(first.body.find("船尾").unwrap());
    d.dispatch(Page(1));
    let page = d.screen();
    assert!(page.body.starts_with("船尾"));
    d.dispatch(Resize {
        width: 900.,
        height: 600.,
    });
    let taller = d.screen();
    assert!(taller.body.starts_with(&*page.body));
    assert!(taller.body.len() > page.body.len());

    drop(d);
    let mut reopened = session(dir.path());
    reopened.dispatch(Open(path));
    reopened.dispatch(Resize {
        width: 900.,
        height: 600.,
    });
    assert_eq!(reopened.screen().body, taller.body);
}

#[test]
fn mixed_page_shortcuts_never_restore_a_stale_scroll_offset() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    // The entire sequence stays within the opening heading and its paragraph gap.
    d.dispatch(Resize {
        width: 800.,
        height: 61.,
    });
    let ctrl = |d: &mut Session, key| assert!(d.key(key, true, false));
    ctrl(&mut d, "f");
    ctrl(&mut d, "d");
    assert_eq!(d.screen().scroll_y, 92.);
    ctrl(&mut d, "u");
    assert_eq!(d.screen().scroll_y, 61.);
    ctrl(&mut d, "u");
    assert_eq!(d.screen().scroll_y, 30.);
    ctrl(&mut d, "f");
    assert!(d.key("j", false, false));
    ctrl(&mut d, "b");
    assert_eq!(d.screen().scroll_y, 30. + d.screen().line_height().round());
}

#[test]
fn fullscreen_bookmarks_can_be_managed_without_leaving_reading_mode() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(ToggleMark);
    d.dispatch(ToggleSidebar);
    d.dispatch(Fullscreen);
    assert!(d.key("'", false, false));
    let list = d.screen();
    assert!(list.fullscreen && list.sidebar);
    assert_eq!(list.tab, crate::Tab::Marks);
    assert!(list.enabled(&DeleteMark));
    assert!(!d.key("delete", false, false));
    assert!(d.screen().marked);
    d.dispatch(DeleteMark);
    assert!(!d.screen().marked);
    assert!(d.screen().fullscreen);
}

#[test]
fn welcome_rule_survives_restart_and_invalid_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Rule("^溪流".into()));
    assert_eq!(d.screen().rule, "^溪流");
    d.dispatch(Rule("[".into()));
    assert!(d.screen().status.contains("规则无效"));
    drop(d);
    let mut d = session(dir.path());
    assert_eq!(d.screen().rule, "^溪流");
    d.dispatch(Open(novel(dir.path())));
    assert_eq!(d.screen().items[0], "[前言]");
    assert_eq!(d.screen().items[1], "溪流");
}

#[test]
fn only_a_changed_valid_rule_resets_search_and_auto_scroll() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Chapter(1));
    d.dispatch(ToggleMark);
    d.dispatch(Search("溪流".into()));
    d.dispatch(Auto);
    let before = d.screen();
    for rule in ["", "("] {
        d.dispatch(Rule(rule.into()));
        let page = d.screen();
        assert!(page.scrolling && page.has_matches);
        assert_eq!(page.tab, crate::Tab::Matches);
        assert_eq!(page.body_revision, before.body_revision);
    }
    d.dispatch(Rule("^溪流".into()));
    let page = d.screen();
    assert_eq!(page.tab, crate::Tab::Chapters);
    assert!(!page.scrolling && !page.has_matches);
    assert!(page.query.is_empty() && page.highlights.is_empty());
    assert_eq!(page.progress, before.progress);
    assert!(before.body.starts_with(page.body.as_ref()));
    assert_eq!(d.recent()[0].bookmarks.len(), 1);
}

#[test]
fn changing_rule_discards_pending_search_results() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("夜航.txt");
    std::fs::write(&path, format!("开篇\n{}", "灯火阑珊。\n".repeat(20000))).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.0.dispatch(Search("灯火".into()));
    d.dispatch(Rule("^开篇".into()));
    assert!(!d.screen().has_matches);
    assert!(d.screen().query.is_empty());
    assert_eq!(d.tab(), crate::Tab::Chapters);
}

#[test]
fn reader_notices_reflect_successful_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    assert_eq!(d.screen().chapter_label, "找到 6 个章节");
    assert!(d.busy());
    d.feedback.as_mut().unwrap().until = Instant::now();
    d.dispatch(Tick);
    assert!(!d.busy());
    assert_eq!(d.screen().chapter_label, "第1章 山海");
    d.dispatch(ToggleMark);
    assert_eq!(d.screen().chapter_label, "已添加书签");
    d.dispatch(ToggleMark);
    assert!(d.screen().chapter_label.contains("已删除书签"));
    d.dispatch(Search("溪流".into()));
    assert_eq!(d.screen().chapter_label, "找到 6 个结果");
    d.dispatch(Theme);
    assert_eq!(d.screen().chapter_label, "主题：暗色");
    d.dispatch(Background);
    assert_eq!(d.screen().chapter_label, "背景：墨蓝");
}

#[test]
fn typography_steps_and_minima_match_qt_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Font(-1));
    d.dispatch(Spacing(-1));
    d.dispatch(LetterSpacing(-1));
    let s = d.screen();
    assert!((s.font_size - 48.).abs() < 0.001);
    assert!((s.line_spacing - 1.4).abs() < 0.001);
    assert_eq!(s.letter_spacing, 1.);
    d.dispatch(Font(-40));
    d.dispatch(Spacing(-40));
    d.dispatch(LetterSpacing(-40));
    drop(d);
    let mut reopened = session(dir.path());
    let s = reopened.screen();
    assert!((s.font_size - 8. * 96. / 72.).abs() < 0.001);
    assert_eq!(s.line_spacing, 0.5);
    assert_eq!(s.letter_spacing, 0.);
    reopened.dispatch(Font(1));
    reopened.dispatch(Spacing(1));
    let s = reopened.screen();
    assert!((s.font_size - 10. * 96. / 72.).abs() < 0.001);
    assert!((s.line_spacing - 0.6).abs() < 0.001);
}

#[test]
fn column_width_uses_available_space_until_manually_adjusted() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Font(-1));
    assert!((d.screen().width - 8192.).abs() < 0.001);
    d.dispatch(LetterSpacing(-1));
    assert!((d.screen().width - 8192.).abs() < 0.001);
    drop(d);

    let mut d = session(dir.path());
    d.dispatch(Width(-1));
    assert!((d.screen().width - 1920.).abs() < 0.001);
    d.dispatch(Font(-1));
    drop(d);
    let mut d = session(dir.path());
    assert!((d.screen().width - 1920.).abs() < 0.001);
    d.dispatch(Font(1));
    d.dispatch(Width(1));
    d.dispatch(LetterSpacing(1));
    assert!((d.screen().width - 8192.).abs() < 0.001);
}

#[test]
fn legacy_column_width_preserves_custom_values_and_upgrades_the_default() {
    let dir = tempfile::tempdir().unwrap();
    for (old, expected) in [(960., 960.), (2086.6667, 8192.)] {
        std::fs::write(
            dir.path().join("history.json"),
            format!(r#"{{"preferences":{{"font_size":20,"width":{old}}},"recent":[]}}"#),
        )
        .unwrap();
        assert_eq!(session(dir.path()).screen().width, expected);
    }
}

#[test]
fn wide_column_uses_more_than_forty_cjk_characters_per_line() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("列宽.txt");
    std::fs::write(&path, "字".repeat(40) + "山" + &"川".repeat(3000)).unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(path));
    d.dispatch(Resize {
        width: 3600.,
        height: 600.,
    });
    for change in [Font(-1), LetterSpacing(1), Font(-6)] {
        d.dispatch(change);
        d.dispatch(Lines(1));
        assert!(d.screen().body.starts_with('川'));
        d.dispatch(Lines(-1));
    }
}

#[test]
fn unfinished_jump_does_not_trigger_another_shortcut() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    for key in ["]", "m", "g", "j", "[", "]"] {
        assert!(d.key(key, false, false));
    }
    assert!(d.screen().bookmarks.is_empty());
    assert_eq!(d.screen().progress, 0.);
    assert!(!d.key("m", false, true));
    assert!(!d.key("j", false, true));
    assert!(d.screen().bookmarks.is_empty());
    assert_eq!(d.screen().progress, 0.);
    assert!(d.key("]", false, false));
    assert_eq!(d.screen().progress, 0.);
    assert!(d.key("]", false, false));
    assert!(d.screen().body.starts_with("第2章"));
}

#[test]
fn toolbar_and_shortcuts_follow_the_same_theme_and_availability_rules() {
    use crate::{theme::Theme, toolbar::Tool};
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let empty = d.screen();
    assert!(empty.body.is_empty());
    assert!(!empty.tool_enabled(Tool::Dynamic));
    d.activate_tool(Tool::Dynamic);
    d.activate_tool(Tool::Background);
    assert!(!d.screen().dynamic);
    assert_eq!(d.screen().paper, empty.paper);
    assert!(!d.key("t", false, false));
    assert!(d.key("t", true, false));
    assert_eq!(d.screen().theme, Theme::Dark);
    for theme in [Theme::Xp, Theme::MacOs, Theme::Light] {
        d.activate_tool(Tool::Theme);
        assert_eq!(d.screen().theme, theme);
    }
    d.dispatch(Open(novel(dir.path())));
    assert!(!d.screen().show_tabs());
    d.activate_tool(Tool::Dynamic);
    assert!(d.screen().dynamic);
    let before = d.preferences().background();
    d.activate_tool(Tool::Background);
    assert_eq!(before, d.preferences().background());
    d.activate_tool(Tool::Dynamic);
    d.activate_tool(Tool::Background);
    assert_ne!(before, d.preferences().background());
    d.dispatch(Action::Tab(crate::Tab::Marks));
    assert!(d.screen().show_tabs());
}

#[test]
fn recent_popup_preserves_sidebar_and_cancels_destructive_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let first = novel(dir.path());
    let second = dir.path().join("second.txt");
    std::fs::write(&second, "新书\n春意盎然").unwrap();
    assert!(d.screen().recent_files.is_empty());
    d.dispatch(Open(first.clone()));
    d.dispatch(Open(second));
    d.dispatch(ToggleMark);
    d.dispatch(Tab(crate::Tab::Marks));
    let before = d.screen();
    assert_eq!(before.recent_files[1].name, "山海.txt");
    assert_eq!(before.recent_files[1].path, first.display().to_string());
    assert!(!before.enabled(&OpenRecent(2)));
    d.dispatch(OpenRecent(2));
    d.dispatch(ClearRecent);
    assert!(d.screen().clear_pending);
    d.dispatch(CancelClearRecent);
    d.dispatch(ClearRecent);
    assert!(d.key("escape", false, false));
    let after = d.screen();
    assert_eq!(after.tab, crate::Tab::Marks);
    assert_eq!(after.body_revision, before.body_revision);
    assert!(Arc::ptr_eq(&before.recent_files, &after.recent_files));
    assert!(after.marked && after.sidebar && !after.clear_pending);
    d.dispatch(OpenRecent(1));
    assert_eq!(d.screen().recent_files[0].name, "山海.txt");
    d.dispatch(ClearRecent);
    d.dispatch(ClearRecent);
    assert!(d.screen().recent_files.is_empty() && d.screen().loaded);
    assert_eq!(d.tab(), crate::Tab::Chapters);
    d.dispatch(Open(first));
    assert_eq!(d.screen().recent_files.len(), 1);
}

#[test]
fn changed_rule_reloads_appended_text_and_ignores_blank_or_failed_edits() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let path = novel(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(Chapter(1));
    d.dispatch(ToggleMark);
    let start = d.recent()[0].position;
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("新卷 山河\n新内容");
    std::fs::write(&path, &text).unwrap();
    d.dispatch(Rule("^新卷.*".into()));
    let page = d.screen();
    assert_eq!(page.items[1], "新卷 山河");
    assert!(page.marked);
    assert_eq!(d.recent()[0].position, start);
    assert_eq!(d.reading.as_ref().unwrap().book.text.as_str(), text);
    d.dispatch(Rule(String::new()));
    d.dispatch(Rule(page.rule.clone()));
    assert_eq!(d.screen().book_revision, page.book_revision);
    assert_eq!(d.screen().rule, page.rule);
    d.dispatch(Rule(book::DEFAULT_CHAPTER_RULE.into()));
    assert_eq!(d.screen().items.len(), 6);
    assert!(d.history.current().rule.is_empty());
    let before = d.screen();
    std::fs::remove_file(&path).unwrap();
    d.dispatch(Rule("^失效".into()));
    let after = d.screen();
    assert_eq!(after.book_revision, before.book_revision);
    assert_eq!(after.rule, before.rule);
    assert_eq!(after.body, before.body);
    assert_eq!(after.recent_files.len(), 1);
    assert!(after.marked && after.status.contains("读取文件失败"));
}

#[test]
fn sidebar_resize_survives_restart_without_changing_page_or_visibility() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    let before = d.screen();
    d.dispatch(SidebarWidth(15.));
    assert_eq!(d.screen().sidebar_width, 160.);
    d.dispatch(SidebarWidth(280.));
    let first = d.sidebar_save_at.unwrap();
    d.dispatch(SidebarWidth(314.));
    assert!(d.sidebar_save_at.unwrap() >= first);
    d.dispatch(SidebarWidth(f32::NAN));
    assert!(d.dirty && d.busy());
    d.sidebar_save_at = Some(Instant::now());
    d.dispatch(Tick);
    assert!(!d.dirty && d.sidebar_save_at.is_none());
    let after = d.screen();
    assert_eq!(after.sidebar, before.sidebar);
    assert_eq!(after.body_revision, before.body_revision);
    drop(d);
    let d = session(dir.path());
    assert_eq!(d.preferences().sidebar_width, 314.);
}

#[test]
fn only_recent_open_restores_the_books_rule() {
    for from_recent in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let a = novel(dir.path());
        let b = dir.path().join("other.txt");
        std::fs::write(&b, "溪流 1\n正文\n溪流 2").unwrap();
        let mut d = session(dir.path());
        d.dispatch(Open(a.clone()));
        d.dispatch(Open(b.clone()));
        d.dispatch(Rule("溪流 [0-9]".into()));
        if from_recent {
            d.dispatch(OpenRecent(1));
            assert_eq!(d.screen().rule, book::DEFAULT_CHAPTER_RULE);
            d.dispatch(Tab(crate::Tab::Recent));
            d.dispatch(Item(1));
            assert_eq!(d.screen().rule, "溪流 [0-9]");
        }
        d.dispatch(DropFile(a));
        assert_eq!(d.screen().rule, "溪流 [0-9]");
        d.dispatch(Rule("^第".into()));
        d.dispatch(Open(b));
        assert_eq!(d.screen().rule, "^第");
    }
}

#[test]
fn wide_sidebar_leaves_space_for_reading_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(SidebarWidth(790.));
    d.flush();
    drop(d);
    let width = session(dir.path()).preferences().sidebar_width;
    assert_eq!(width, 790.);
    assert_eq!(history::sidebar_width(width, 1024.), 790.);
    assert_eq!(history::sidebar_width(width, 800.), 640.);
}

#[test]
fn deleting_other_bookmarks_stays_in_the_current_group_until_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let file = dir.path().join("分页.txt");
    let text = (0..LIST_SIZE + 2)
        .map(|i| format!("第{i}行。\n"))
        .collect::<String>();
    std::fs::write(&file, &text).unwrap();
    d.dispatch(Open(file));
    d.history.current_mut().bookmarks = text.match_indices('第').map(|(at, _)| at).collect();
    d.dispatch(Tab(crate::Tab::Marks));
    d.dispatch(ListPage(1));
    let page = d.screen();
    assert_eq!(page.items.len(), 2);
    d.dispatch(DeleteMarkAt(0));
    assert_eq!(d.screen().items.as_slice(), &page.items[1..]);
    d.dispatch(DeleteMarkAt(0));
    assert_eq!(d.screen().items.len(), LIST_SIZE);
    assert!(!d.screen().can_next_group);
}

#[test]
fn autosave_reports_write_failure_and_flush_retries_the_latest_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut desktop = session(dir.path());
    let path = dir.path().join("history.json");
    std::fs::create_dir(&path).unwrap();
    desktop.dispatch(SidebarWidth(310.));
    desktop.sidebar_save_at = Some(Instant::now());
    desktop.dispatch(Tick);
    assert!(desktop.screen().status.contains("保存记录失败"));
    std::fs::remove_dir(&path).unwrap();
    assert!(!desktop.busy());
    desktop.flush();
    let (history, writer) = Store::load_from(dir.path()).unwrap();
    assert!(writer.is_none());
    assert_eq!(history.preferences.sidebar_width, 310.);
}

#[test]
fn exiting_after_rapid_updates_keeps_the_latest_bookmarks_and_progress() {
    let dir = tempfile::tempdir().unwrap();
    let mut desktop = session(dir.path());
    desktop.dispatch(Open(novel(dir.path())));
    for _ in 0..25 {
        desktop.0.dispatch(ToggleMark);
    }
    desktop.0.dispatch(Page(1));
    let position = desktop.history.current().position;
    assert!(position > 0);
    drop(desktop);
    let (history, writer) = Store::load_from(dir.path()).unwrap();
    assert!(writer.is_some());
    assert_eq!(history.current().bookmarks, [0]);
    assert_eq!(history.current().position, position);
}

#[test]
fn screen_refresh_shares_the_same_page_until_its_content_changes() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(Search("溪流".into()));
    let first = d.screen();
    assert!(!first.body.is_empty() && !first.headings.is_empty() && !first.highlights.is_empty());
    d.dispatch(ToggleMark);
    let marked = d.screen();
    assert!(!first.marked && marked.marked);
    assert!(Arc::ptr_eq(&first.body, &marked.body));
    assert!(Arc::ptr_eq(&first.headings, &marked.headings));
    assert!(Arc::ptr_eq(&first.highlights, &marked.highlights));
    assert!(marked.body[marked.headings[0]..].starts_with('第'));
    assert_eq!(&marked.body[marked.highlights[0].clone()], "溪流");
    d.dispatch(Search(String::new()));
    assert!(d.screen().highlights.is_empty());
    assert!(!first.highlights.is_empty());
}

#[test]
fn manual_navigation_pauses_automatic_scrolling() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    for action in [
        Home,
        Page(-1),
        Lines(-1),
        Jump(0.),
        Lines(1),
        Page(1),
        Home,
        Chapter(1),
        Jump(0.25),
        Search("溪流".into()),
        NextMatch(false),
    ] {
        d.dispatch(Auto);
        d.dispatch(Speed(1));
        assert!(d.screen().scrolling);
        d.dispatch(action);
        assert!(!d.screen().scrolling);
    }
}

#[test]
fn undo_restores_the_deleted_offset_after_reflow_without_moving_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let path = novel(dir.path());
    let mut d = session(dir.path());
    d.dispatch(Open(path.clone()));
    d.dispatch(ToggleMark);
    d.dispatch(Lines(5));
    let offset = d.history.current().position;
    assert!(offset > 0);
    d.dispatch(ToggleMark);
    d.dispatch(Home);
    d.dispatch(Tab(crate::Tab::Marks));
    let list = d.screen();
    d.delete_bookmark(1, list.items_revision);
    let removed = d.screen();
    assert_eq!(removed.items.len(), 1);
    assert!(removed.chapter_label.contains("撤销"));
    d.dispatch(Font(1));
    assert!(!d.key("z", true, true));
    assert!(d.key("z", true, false));
    d.settle();
    let restored = d.screen();
    assert_eq!(d.history.current().bookmarks, [0, offset]);
    assert_eq!(restored.items.len(), 2);
    assert_eq!(d.history.current().position, 0);
    assert_eq!(restored.chapter_label, "已恢复书签");
    d.delete_bookmark(0, removed.items_revision);
    assert!(!d.key("z", true, false));
    drop(d);
    let mut reopened = session(dir.path());
    reopened.dispatch(Open(path));
    assert_eq!(reopened.history.current().bookmarks, [0, offset]);
}

#[test]
fn undo_applies_only_once_to_the_last_removal_in_the_open_book() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    d.dispatch(Open(novel(dir.path())));
    d.dispatch(ToggleMark);
    d.dispatch(ToggleMark);
    assert!(d.key("z", true, false));
    assert!(d.screen().marked);
    d.dispatch(Tab(crate::Tab::Marks));
    d.dispatch(DeleteMark);
    assert!(!d.screen().marked);
    let other = dir.path().join("海.txt");
    std::fs::write(&other, "海上明月").unwrap();
    d.dispatch(Open(other));
    assert!(!d.key("z", true, false));
    assert!(d.history.current().bookmarks.is_empty());
    d.dispatch(OpenRecent(1));
    assert!(!d.key("z", true, false));
    assert!(d.history.current().bookmarks.is_empty());
}

#[test]
fn chapters_follow_across_groups_without_interrupting_manual_browsing() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = session(dir.path());
    let file = dir.path().join("长目录.txt");
    let text = (1..=LIST_SIZE * 2 + 5)
        .map(|i| format!("第{i}章 山海\n明月\n"))
        .collect::<String>();
    std::fs::write(&file, text).unwrap();
    d.dispatch(Open(file));
    d.dispatch(Tab(crate::Tab::Chapters));
    assert_eq!(d.screen().selected, Some(0));
    d.dispatch(ListPage(1));
    let browsing = d.screen();
    assert!(browsing.can_prev_group && browsing.can_next_group);
    for action in [Page(1), Page(-1), Chapter(1), ToggleMark] {
        d.dispatch(action);
        assert_eq!(d.screen().items_revision, browsing.items_revision);
        assert_eq!(d.screen().selected, None);
    }
    d.dispatch(Tab(crate::Tab::Chapters));
    assert_eq!(d.screen().selected, Some(1));
    d.dispatch(Item(LIST_SIZE - 1));
    d.dispatch(Chapter(1));
    assert!(d.screen().can_prev_group);
    assert_eq!(d.screen().selected, Some(0));
    d.dispatch(Chapter(-1));
    assert_eq!(d.screen().selected, Some(LIST_SIZE - 1));
    d.dispatch(ListPage(1));
    d.dispatch(ToggleSidebar);
    d.dispatch(ToggleSidebar);
    assert_eq!(d.screen().selected, Some(LIST_SIZE - 1));
}
