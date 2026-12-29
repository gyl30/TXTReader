use super::*;
use std::hint::black_box;

#[test]
#[ignore = "release reading benchmark"]
fn reading_session() {
    let mib = std::env::var("TXTREADER_BENCH_MIB").map_or(10, |s| s.parse::<usize>().unwrap());
    assert!((1..=128).contains(&mib));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("夜航.txt");
    let heading = "第1章 夜航\n";
    let line = "夜里的船，划过平静的水面。岸边的灯火落在河里。\n";
    let needle = "抵达终点🌉";
    let lines = ((mib << 20) - heading.len() - needle.len()) / line.len();
    std::fs::write(&path, format!("{heading}{}{needle}", line.repeat(lines))).unwrap();

    let mut d = session(dir.path());
    let start = Instant::now();
    d.dispatch(Open(path));
    let first = d.screen();
    let open = start.elapsed();
    assert!(
        first.body.contains("夜航") && first.loaded,
        "{}",
        first.status
    );

    let start = Instant::now();
    for _ in 0..2000 {
        d.0.dispatch(Tick);
        let frame = black_box(d.screen());
        assert_eq!(frame.body_revision, first.body_revision);
    }
    let idle = start.elapsed();

    let start = Instant::now();
    d.0.dispatch(Search("的".into()));
    d.dispatch(Search(needle.into()));
    let last = d.screen();
    let replace = start.elapsed();
    assert_eq!(last.query, needle);
    assert_eq!(last.search_label, "1 / 1");
    assert!(last.body.contains(needle));
    assert!(last.active_hit.is_some());
    println!(
        "reading mib={mib} lines={lines} open_us={} ticks=2000 idle_us={} replace_us={}",
        open.as_micros(),
        idle.as_micros(),
        replace.as_micros()
    );
}

#[test]
#[ignore = "release snapshot benchmark"]
fn highlighted_page() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("满页高亮.txt");
    std::fs::write(
        &path,
        "第1章 夜航\n".to_owned() + &"月光月色月明\n".repeat(5000),
    )
    .unwrap();
    let mut d = session(dir.path());
    d.dispatch(Resize {
        width: 1920.,
        height: 1200.,
    });
    d.dispatch(Open(path));
    d.dispatch(Search("月".into()));
    let first = d.screen();
    assert!(!first.highlights.is_empty());
    let start = Instant::now();
    for _ in 0..5000 {
        let frame = black_box(d.screen());
        assert_eq!(frame.body_revision, first.body_revision);
        black_box(frame.clone());
    }
    println!(
        "snapshot bytes={} hits={} frames=5000 snapshot_us={}",
        first.body.len(),
        first.highlights.len(),
        start.elapsed().as_micros()
    );
}

#[test]
#[ignore = "release multi-chapter benchmark"]
fn large_book() {
    use std::fmt::Write;

    const CHAPTER_BYTES: usize = 16 * 1024;
    const LINE: &str = "渡口的风吹过水面，船头灯火轻轻摇晃。远处有一座小桥，岸边有人正等着归船。\n";
    const END: &str = "抵达终点🌉";
    let mib = std::env::var("TXTREADER_BENCH_MIB").map_or(10, |s| s.parse::<usize>().unwrap());
    assert!((1..=500).contains(&mib));
    let bytes = mib << 20;
    let count = bytes / CHAPTER_BYTES;
    let mut text = String::with_capacity(bytes);
    let mut lines = 0;
    for chapter in 1..=count {
        writeln!(text, "第{chapter}章 夜航").unwrap();
        let suffix = if chapter == count { END } else { "" };
        let end = chapter * CHAPTER_BYTES - 1 - suffix.len();
        while text.len() + LINE.len() <= end {
            text.push_str(LINE);
            lines += 1;
        }
        text.extend(std::iter::repeat_n(' ', end - text.len()));
        writeln!(text, "{suffix}").unwrap();
    }
    assert_eq!(text.len(), bytes);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("夜航.txt");
    std::fs::write(&path, &text).unwrap();
    if mib <= 128 {
        let mut d = session(dir.path());
        let start = Instant::now();
        d.dispatch(Open(path));
        let first = d.screen();
        let open = start.elapsed();
        assert!(
            first.loaded && first.body.contains("第1章 夜航"),
            "{}",
            first.status
        );
        let start = Instant::now();
        d.dispatch(Search(END.into()));
        let last = d.screen();
        let locate = start.elapsed();
        assert_eq!(last.search_label, "1 / 1");
        assert!(last.body.contains(END) && last.active_hit.is_some());
        assert!(
            last.status.contains(&format!("第 {count} / {count} 章")),
            "{}",
            last.status
        );
        println!(
            "file mib={mib} open_us={} locate_us={}",
            open.as_micros(),
            locate.as_micros()
        );
    } else {
        assert!(matches!(
            book::Book::open(&path, "", None),
            Err(book::BookError::TooLarge)
        ));
        println!("file mib={mib} rejected=TooLarge");
    }

    let start = Instant::now();
    let chapters = book::chapters(&text, "").unwrap();
    let parse = start.elapsed();
    assert_eq!(chapters.len(), count);
    for (i, chapter) in chapters.iter().enumerate() {
        assert_eq!(chapter.offset, i * CHAPTER_BYTES);
    }
    let start = Instant::now();
    let dense = crate::search::Search::find(&text, "的");
    let frequent = start.elapsed();
    assert_eq!(dense.hits.len(), lines);
    let start = Instant::now();
    let rare = crate::search::Search::find(&text, END);
    let unique = start.elapsed();
    assert_eq!(rare.hits.len(), 1);
    assert_eq!(rare.active(), Some(bytes - END.len() - 1));
    println!(
        "memory mib={mib} chapters={count} hits={lines} parse_us={} frequent_us={} unique_us={}",
        parse.as_micros(),
        frequent.as_micros(),
        unique.as_micros()
    );
}
