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
