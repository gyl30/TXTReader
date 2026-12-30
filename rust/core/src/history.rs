mod autosave;
mod revision;

pub use autosave::Autosave;

use crate::{background::PAPERS, theme::Theme};
use revision::{Revision, Samples};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

const RECENT_LIMIT: usize = 10;
pub(crate) const UNDO_WINDOW: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct DeletedBookmark {
    offset: usize,
    until: Instant,
}

pub const MIN_SIDEBAR_WIDTH: f32 = 160.;
pub const MIN_READING_WIDTH: f32 = 160.;

pub fn sidebar_width(requested: f32, available: f32) -> f32 {
    let maximum = (available - MIN_READING_WIDTH).max(MIN_SIDEBAR_WIDTH);
    requested.clamp(MIN_SIDEBAR_WIDTH, maximum)
}

pub const SIDEBAR_SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub font_size: f32,
    pub font_family: String,
    pub line_spacing: f32,
    pub letter_spacing: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_width: Option<f32>,
    #[serde(rename = "width", skip_serializing)]
    legacy_width: Option<f32>,
    #[serde(deserialize_with = "read_theme")]
    pub theme: Theme,
    #[serde(skip_serializing_if = "Option::is_none")]
    theme_before_dark: Option<Theme>,
    #[serde(rename = "background", skip_serializing)]
    legacy_background: Option<usize>,
    backgrounds: BTreeMap<Theme, usize>,
    pub dynamic: bool,
    pub speed: f32,
    pub sidebar: bool,
    pub sidebar_width: f32,
}

// Persist pixels per second for existing profiles. Qt changes the interval per pixel.
const MIN_INTERVAL_MS: i32 = 3;
const DEFAULT_SPEED: f32 = 1000. / 60.;
pub const PX_PER_POINT: f32 = 96. / 72.;
const DEFAULT_FONT_SIZE: f32 = 38. * PX_PER_POINT;

/// Shared bounds and button steps for the reading controls and saved settings.
#[derive(Clone, Copy)]
pub struct TextMetric {
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

impl TextMetric {
    pub fn adjust(self, value: f32, steps: i32) -> f32 {
        (value + steps as f32 * self.step).clamp(self.min, self.max)
    }
}

pub const FONT_SIZE: TextMetric = TextMetric {
    min: 8. * PX_PER_POINT,
    max: 96.,
    step: 2. * PX_PER_POINT,
};
pub const LINE_SPACING: TextMetric = TextMetric {
    min: 0.5,
    max: 3.,
    step: 0.1,
};
pub const LETTER_SPACING: TextMetric = TextMetric {
    min: 0.,
    max: 12.,
    step: 0.5,
};
pub const COLUMN_WIDTH: TextMetric = TextMetric {
    min: 320.,
    max: 4096.,
    step: 40.,
};
pub const MAX_VIEWPORT: f32 = 8192.;
const DEFAULT_COLUMNS: f32 = 40.;
pub const FONT_LINE_RATIO: f32 = 1.46;

pub fn paragraph_gap(font_size: f32) -> f32 {
    font_size * 0.75
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            font_family: String::new(),
            line_spacing: 1.5,
            letter_spacing: 1.5,
            fixed_width: None,
            legacy_width: None,
            theme: Theme::Light,
            theme_before_dark: None,
            legacy_background: None,
            backgrounds: BTreeMap::new(),
            dynamic: false,
            speed: DEFAULT_SPEED,
            sidebar: true,
            sidebar_width: 250.0,
        }
    }
}

// Older Rust builds saved 0 (warm), 1 (bright) or 2 (night) and a single paper.
fn read_theme<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Theme, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Current(Theme),
        Legacy(usize),
        Unknown(String),
    }
    Ok(match Stored::deserialize(deserializer)? {
        Stored::Current(t) => t,
        Stored::Legacy(2) => Theme::Dark,
        Stored::Legacy(_) => Theme::Light,
        Stored::Unknown(_id) => Theme::Light,
    })
}

impl Preferences {
    pub fn cycle_theme(&mut self) {
        self.theme = self.theme.next();
        self.theme_before_dark = None;
    }

    pub(crate) fn follow_system(&mut self, scheme: mundy::ColorScheme) -> bool {
        let before = (self.theme, self.theme_before_dark);
        if scheme.is_dark() {
            // A manual or legacy dark selection has no recorded daytime theme.
            if self.theme == Theme::Dark {
                self.theme_before_dark.get_or_insert(Theme::Light);
            } else {
                self.theme_before_dark = Some(self.theme);
                self.theme = Theme::Dark;
            }
        } else if self.theme == Theme::Dark {
            // Linux desktops commonly report "no preference" when leaving
            // night mode. Preserve manually selected dark on unsupported hosts.
            if let Some(theme) = self.theme_before_dark.take() {
                self.theme = theme;
            } else if scheme.is_light() {
                self.theme = Theme::Light;
            }
        }
        (self.theme, self.theme_before_dark) != before
    }

    pub fn scroll_interval_ms(&self) -> i32 {
        (1000. / self.speed).round() as i32
    }

    pub fn adjust_speed(&mut self, steps: i32) {
        let interval = self
            .scroll_interval_ms()
            .saturating_sub(steps)
            .max(MIN_INTERVAL_MS);
        self.speed = 1000. / interval as f32;
    }

    fn automatic_width(&self) -> f32 {
        (DEFAULT_COLUMNS * (self.font_size + self.letter_spacing)).min(COLUMN_WIDTH.max)
    }

    pub fn column_width(&self) -> f32 {
        self.fixed_width.unwrap_or(MAX_VIEWPORT)
    }

    pub fn adjust_width(&mut self, steps: i32) {
        let current = self.fixed_width.unwrap_or_else(|| self.automatic_width());
        let next = COLUMN_WIDTH.adjust(current, steps);
        let auto = self.automatic_width();
        let crosses_auto = (current < auto && next >= auto) || (current > auto && next <= auto);
        self.fixed_width = (next != auto && !crosses_auto).then_some(next);
    }

    pub fn line_height(&self) -> f32 {
        self.font_size * FONT_LINE_RATIO * self.line_spacing
    }

    pub fn background(&self) -> usize {
        self.backgrounds
            .get(&self.theme)
            .copied()
            .filter(|&i| i < PAPERS.len())
            .unwrap_or_else(|| self.theme.default_background())
    }
    pub fn set_background(&mut self, index: usize) {
        if index < PAPERS.len() {
            self.backgrounds.insert(self.theme, index);
        }
    }
}

mod native_path {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
    };

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Unicode(String),
        Native(OsString),
    }

    pub fn serialize<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        match path.to_str() {
            Some(name) => serializer.serialize_str(name),
            None => path.as_os_str().serialize(serializer),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Unicode(s) => s.into(),
            Stored::Native(path) => path.into(),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct SavedLine {
    pub columns: usize,
    pub pixels: f64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    #[serde(with = "native_path")]
    path: PathBuf,
    #[serde(skip)]
    display_name: std::sync::OnceLock<String>,
    pub position: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) line: Option<SavedLine>,
    pub bookmarks: Vec<usize>,
    pub rule: String,
    pub encoding: Option<String>,
    pub(crate) digest: String,
    length: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    samples: Option<Samples>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    content_only: bool,
}

/// Like binary search, return the first bookmark on this visual line, or its insertion point.
/// An empty line owns its start offset, but never that of the following line.
pub fn bookmark_slot(bookmarks: &[usize], line: Range<usize>) -> Result<usize, usize> {
    let i = bookmarks.partition_point(|&offset| offset < line.start);
    if bookmarks
        .get(i)
        .is_some_and(|&offset| offset == line.start || offset < line.end)
    {
        Ok(i)
    } else {
        Err(i)
    }
}

impl Record {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn display_name(&self) -> &str {
        self.display_name
            .get_or_init(|| crate::display_name(&self.path))
    }

    pub fn book_title(&self) -> &str {
        let name = self.display_name();
        match name.rsplit_once('.') {
            Some((base, _)) if !base.is_empty() => base,
            _ => name,
        }
    }

    pub fn bookmark_on_line(&self, line: Range<usize>) -> Option<usize> {
        bookmark_slot(&self.bookmarks, line).ok()
    }

    pub fn bookmark_in_view(&self, line: Range<usize>, offset: usize) -> Option<usize> {
        if (line.contains(&offset) || offset == line.start)
            && let Ok(index) = self.bookmarks.binary_search(&offset)
        {
            return Some(index);
        }
        self.bookmark_on_line(line)
    }

    fn clear_reading_state(&mut self) {
        self.position = 0;
        self.line = None;
        self.bookmarks.clear();
    }

    fn has_state(&self) -> bool {
        self.position != 0
            || self.line.is_some()
            || !self.bookmarks.is_empty()
            || !self.rule.is_empty()
            || self.encoding.is_some()
    }

    fn was_extended(&self, path: &Path, text: &str) -> bool {
        self.path == path
            && self.length > 0
            && self.length < text.len()
            && blake3::hash(&text.as_bytes()[..self.length])
                .to_hex()
                .as_str()
                == self.digest
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(skip)]
    deleted: Option<DeletedBookmark>,
    pub preferences: Preferences,
    pub recent: Vec<Record>,
    #[serde(default)]
    archive: Arc<Vec<Record>>,
    #[serde(default)]
    pub default_rule: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detached: Option<Record>,
}

pub struct Store {
    path: PathBuf,
    _lock: fs::File,
}

impl Store {
    pub fn load() -> io::Result<(History, Option<Self>)> {
        let dirs = ProjectDirs::from("", "", "txtreader-rust")
            .ok_or_else(|| io::Error::other("找不到用户配置目录"))?;
        Self::load_from(dirs.config_dir())
    }

    pub(crate) fn load_from(dir: &Path) -> io::Result<(History, Option<Self>)> {
        fs::create_dir_all(dir)?;
        let path = dir.join("history.json");
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("history.lock"))?;
        let writer = match lock.try_lock() {
            Ok(()) => Some(Self {
                path: path.clone(),
                _lock: lock,
            }),
            Err(fs::TryLockError::WouldBlock) => None,
            Err(fs::TryLockError::Error(e)) => return Err(e),
        };
        Ok((History::read_from(&path)?, writer))
    }

    pub fn save(&self, history: &History) -> io::Result<()> {
        history.write_to(&self.path)
    }
}

impl History {
    fn read_from(path: &Path) -> io::Result<Self> {
        let data = match fs::read(path) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut history: Self = serde_json::from_slice(&data)?;
        let prefs = &mut history.preferences;
        if prefs.theme != Theme::Dark || prefs.theme_before_dark == Some(Theme::Dark) {
            prefs.theme_before_dark = None;
        }
        prefs.font_size = prefs.font_size.clamp(FONT_SIZE.min, FONT_SIZE.max);
        prefs.line_spacing = prefs.line_spacing.clamp(LINE_SPACING.min, LINE_SPACING.max);
        prefs.letter_spacing = prefs
            .letter_spacing
            .clamp(LETTER_SPACING.min, LETTER_SPACING.max);
        let legacy = prefs
            .legacy_width
            .take()
            .filter(|&w| w != 40. * (DEFAULT_FONT_SIZE + 1.5));
        prefs.fixed_width = prefs
            .fixed_width
            .or(legacy)
            .map(|w| w.clamp(COLUMN_WIDTH.min, COLUMN_WIDTH.max));
        if let Some(index) = prefs.legacy_background.take() {
            prefs.set_background(index);
        }
        prefs.speed = if prefs.speed > 0. {
            prefs
                .speed
                .clamp(1000. / i32::MAX as f32, 1000. / MIN_INTERVAL_MS as f32)
        } else {
            DEFAULT_SPEED
        };
        prefs.sidebar_width = prefs.sidebar_width.max(MIN_SIDEBAR_WIDTH);
        // Older versions could archive stale progress even while a newer copy
        // was still listed or open. Reconcile those copies before detaching it.
        history.reconcile_archive(RECENT_LIMIT);
        history.archive_detached();
        Ok(history)
    }

    fn write_to(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let mut file = NamedTempFile::new_in(dir)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    pub fn lookup(&self, path: &Path) -> Option<&Record> {
        self.detached
            .iter()
            .chain(&self.recent)
            .chain(self.archive.iter().rev())
            .find(|r| !r.content_only && r.path == path)
    }

    pub fn open(&mut self, path: PathBuf, text: &str, rule: String) {
        self.open_hashed(
            path,
            text,
            rule,
            blake3::hash(text.as_bytes()).to_hex().to_string(),
        );
    }

    pub(crate) fn open_hashed(&mut self, path: PathBuf, text: &str, rule: String, digest: String) {
        self.archive_detached();
        let latest = |digest: &str| {
            self.recent
                .iter()
                .chain(self.archive.iter().rev())
                .find(|record| record.digest == digest)
        };
        let previous = latest(&digest)
            .map(|r| (r, Revision::default()))
            .or_else(|| {
                let original = self.lookup(&path)?;
                let record = latest(&original.digest)?;
                let revision = if original.was_extended(&path, text) {
                    Revision::default()
                } else {
                    record.samples.as_ref()?.revision(record.length, text)?
                };
                Some((record, revision))
            });
        let mut position = 0;
        let mut line = None;
        let mut bookmarks = Vec::new();
        if let Some((record, revision)) = previous {
            position = text.floor_char_boundary(
                revision
                    .map(text, record.position)
                    .min(text.len().saturating_sub(1)),
            );
            if record.digest == digest && position == record.position {
                line = record.line;
            }
            bookmarks.extend(
                record
                    .bookmarks
                    .iter()
                    .map(|&offset| revision.map(text, offset))
                    .filter(|&offset| offset < text.len() && text.is_char_boundary(offset)),
            );
            bookmarks.sort_unstable();
            bookmarks.dedup();
        }
        if let Some(i) = self.recent.iter().position(|record| record.path == path) {
            let displaced = self.recent.remove(i);
            if displaced.digest != digest {
                self.archive_record(displaced, i);
            }
        }
        Arc::make_mut(&mut self.archive).retain_mut(|record| {
            if record.path == path {
                record.content_only = true;
                record.rule.clear();
                record.encoding = None;
            }
            record.digest != digest && record.has_state()
        });
        self.recent.retain(|record| {
            record.digest != digest || !matches!(record.path.try_exists(), Ok(false))
        });
        self.deleted = None;
        self.recent.insert(
            0,
            Record {
                path,
                display_name: Default::default(),
                position,
                line,
                bookmarks,
                rule,
                encoding: None,
                digest,
                length: text.len(),
                samples: Samples::capture(text),
                content_only: false,
            },
        );
        if self.recent.len() > RECENT_LIMIT {
            self.reconcile_archive(RECENT_LIMIT);
        }
    }

    /// Returns true when a bookmark was added.
    pub fn toggle_bookmark(&mut self, line: Range<usize>) -> bool {
        let record = self.current();
        if let Some(i) = record.bookmark_in_view(line.clone(), record.position) {
            self.remove_bookmark(i);
            false
        } else {
            let i = record.bookmarks.partition_point(|&at| at < line.start);
            self.current_mut().bookmarks.insert(i, line.start);
            self.deleted = None;
            true
        }
    }

    pub fn remove_bookmark(&mut self, index: usize) {
        self.deleted = Some(DeletedBookmark {
            offset: self.current_mut().bookmarks.remove(index),
            until: Instant::now() + UNDO_WINDOW,
        });
    }

    pub fn can_undo_bookmark(&self) -> bool {
        self.deleted
            .as_ref()
            .is_some_and(|d| Instant::now() < d.until)
    }

    pub fn undo_bookmark(&mut self) -> bool {
        let Some(deleted) = self.deleted.take().filter(|d| Instant::now() < d.until) else {
            return false;
        };
        let marks = &mut self.current_mut().bookmarks;
        let Err(index) = marks.binary_search(&deleted.offset) else {
            return false;
        };
        marks.insert(index, deleted.offset);
        true
    }

    pub fn current(&self) -> &Record {
        self.detached.as_ref().unwrap_or_else(|| &self.recent[0])
    }

    pub fn current_mut(&mut self) -> &mut Record {
        self.detached
            .as_mut()
            .unwrap_or_else(|| &mut self.recent[0])
    }

    pub fn current_is_listed(&self) -> bool {
        self.detached.is_none() && !self.recent.is_empty()
    }

    fn archive_detached(&mut self) {
        if let Some(record) = self.detached.take() {
            self.archive_record(record, 0);
        }
    }

    // Opening by content checks recent copies before the archive. If their newest
    // copy leaves the list, the next copy inherits even an explicitly empty state.
    fn archive_record(&mut self, mut record: Record, former_index: usize) {
        let same = |r: &Record| r.digest == record.digest;
        if self
            .detached
            .iter()
            .chain(&self.recent[..former_index])
            .any(same)
        {
            record.clear_reading_state();
        } else if let Some(next) = self.recent[former_index..].iter_mut().find(|r| same(r)) {
            next.position = std::mem::take(&mut record.position);
            next.line = record.line.take();
            next.bookmarks = std::mem::take(&mut record.bookmarks);
        }
        if record.has_state() {
            Arc::make_mut(&mut self.archive).push(record);
        }
    }

    pub fn remove_missing(&mut self, path: &Path, reading: bool) -> bool {
        let Some(i) = self.recent.iter().position(|r| r.path == path) else {
            return false;
        };
        let record = self.recent.remove(i);
        if reading && i == 0 && self.detached.is_none() {
            self.detached = Some(record);
        } else {
            self.archive_record(record, i);
        }
        true
    }

    pub fn clear_recent(&mut self, reading: bool) {
        if reading && self.current_is_listed() {
            self.detached = Some(self.recent.remove(0));
        }
        self.reconcile_archive(0);
    }

    fn reconcile_archive(&mut self, keep: usize) {
        let keep = keep.min(self.recent.len());
        // The archive is read back-to-front. Only the newest copy owns reading state.
        let (kept, retired) = self.recent.split_at_mut(keep);
        let mut seen = self
            .detached
            .iter()
            .chain(kept.iter())
            .map(|r| &r.digest)
            .collect::<std::collections::HashSet<_>>();
        for record in retired {
            if seen.contains(&record.digest) {
                record.clear_reading_state();
            } else {
                seen.insert(&record.digest);
            }
        }
        let archive = Arc::make_mut(&mut self.archive);
        for record in &mut *archive {
            if seen.contains(&record.digest) {
                record.clear_reading_state();
            }
        }
        archive.extend(self.recent.drain(keep..).rev().filter(Record::has_state));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmark_undo_expires_and_never_enters_the_history_file() {
        let mut history = History::default();
        history.open("山.txt".into(), "山水", String::new());
        history.toggle_bookmark(0..3);
        history.remove_bookmark(0);
        assert!(history.can_undo_bookmark());
        let saved = serde_json::to_vec(&history).unwrap();
        let mut restored: History = serde_json::from_slice(&saved).unwrap();
        assert!(!restored.undo_bookmark());
        history.deleted.as_mut().unwrap().until = Instant::now();
        assert!(!history.undo_bookmark());
        assert!(history.current().bookmarks.is_empty());
    }

    #[test]
    fn night_mode_restores_each_day_theme_and_its_paper_after_restart() {
        use mundy::ColorScheme::{Dark, Light, NoPreference};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        for day in [Theme::Light, Theme::Xp, Theme::MacOs] {
            let mut history = History::default();
            let prefs = &mut history.preferences;
            prefs.theme = day;
            prefs.set_background(9); // A dark paper is still a daytime theme.
            prefs.dynamic = true;
            assert!(!prefs.follow_system(Light));
            assert!(prefs.follow_system(Dark));
            assert_eq!(prefs.theme, Theme::Dark);
            assert_eq!(prefs.background(), 8);
            prefs.set_background(2);
            assert!(!prefs.follow_system(Dark));
            history.write_to(&path).unwrap();
            for scheme in [Light, NoPreference] {
                let mut restored = History::read_from(&path).unwrap().preferences;
                assert!(!restored.follow_system(Dark));
                assert!(restored.follow_system(scheme));
                assert_eq!(restored.theme, day);
                assert_eq!(restored.background(), 9);
                assert!(restored.dynamic);
                assert!(!restored.follow_system(scheme));
                assert!(restored.follow_system(Dark));
                assert_eq!(restored.background(), 2);
            }
        }
    }

    #[test]
    fn manual_theme_cycle_replaces_the_day_theme_without_changing_order() {
        use mundy::ColorScheme::{Dark, Light, NoPreference};
        let mut prefs = Preferences::default();
        for theme in [Theme::Dark, Theme::Xp, Theme::MacOs, Theme::Light] {
            prefs.cycle_theme();
            assert_eq!(prefs.theme, theme);
            assert!(!prefs.follow_system(NoPreference));
        }
        prefs.follow_system(Dark);
        prefs.cycle_theme();
        assert_eq!(prefs.theme, Theme::Xp);
        assert!(!prefs.follow_system(Light));
        prefs.follow_system(Dark);
        prefs.follow_system(Light);
        assert_eq!(prefs.theme, Theme::Xp);
    }

    #[test]
    fn system_night_can_start_while_already_manually_dark() {
        use mundy::ColorScheme::{Dark, NoPreference};
        let mut prefs = Preferences::default();
        prefs.cycle_theme();
        assert!(!prefs.follow_system(NoPreference));
        assert_eq!(prefs.theme, Theme::Dark);
        assert!(prefs.follow_system(Dark));
        assert!(!prefs.follow_system(Dark));
        assert!(prefs.follow_system(NoPreference));
        assert_eq!(prefs.theme, Theme::Light);
    }

    #[test]
    fn missing_or_invalid_day_theme_never_restores_dark_on_explicit_light() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.json");
        for stored in [
            r#"{"theme":2}"#,
            r#"{"theme":"dark","theme_before_dark":"dark"}"#,
        ] {
            fs::write(&file, format!(r#"{{"preferences":{stored},"recent":[]}}"#)).unwrap();
            let mut prefs = History::read_from(&file).unwrap().preferences;
            assert_eq!(prefs.theme, Theme::Dark);
            assert!(prefs.follow_system(mundy::ColorScheme::Light));
            assert_eq!(prefs.theme, Theme::Light);
        }
    }

    #[test]
    fn persisted_scroll_speed_keeps_legacy_values_and_qt_limits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        for speed in [1., 32., 300., 1000. / 3.] {
            let mut history = History::default();
            history.preferences.speed = speed;
            history.write_to(&path).unwrap();
            let restored = History::read_from(&path).unwrap();
            assert_eq!(restored.preferences.speed, speed);
        }
    }

    #[test]
    fn bookmark_lookup_handles_blank_lines_and_reflowed_anchors() {
        let marks = [3, 6, 9];
        assert_eq!(bookmark_slot(&marks, 0..3), Err(0));
        assert_eq!(bookmark_slot(&marks, 0..9), Ok(0));
        assert_eq!(bookmark_slot(&marks, 6..6), Ok(1));
        assert_eq!(bookmark_slot(&marks, 7..7), Err(2));
        assert_eq!(bookmark_slot(&marks, 10..12), Err(3));
    }

    #[test]
    fn corrected_chapter_preserves_reading_but_another_book_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("same.txt");
        let saved = dir.path().join("history.json");
        let text = format!(
            "第1章 江畔\n{}第2章 江畔\n{}",
            "清晨小路上的风。\n".repeat(70),
            "第二章的内容。\n".repeat(70)
        );
        let mut history = History::default();
        history.open(file.clone(), &text, String::new());
        let offset = text.find("第2章").unwrap();
        history.current_mut().position = offset;
        history.current_mut().bookmarks = vec![0, offset];
        history.write_to(&saved).unwrap();
        for replacement in ["傍晚", "夜", "一个清晨"] {
            let changed = text.replacen("清晨", replacement, 1);
            let mut restored = History::read_from(&saved).unwrap();
            restored.open(file.clone(), &changed, String::new());
            let expected = changed.find("第2章").unwrap();
            assert_eq!(restored.current().position, expected);
            assert_eq!(restored.current().bookmarks, [0, expected]);
        }
        let other = text.replace("清晨", "海上").replace("内容", "片段");
        history.open(file, &other, String::new());
        assert_eq!(history.current().position, 0);
        assert!(history.current().bookmarks.is_empty());
    }

    #[test]
    fn edits_before_a_short_chapter_do_not_split_multibyte_bookmarks() {
        let text = format!(
            "第1章 风起\n草木含烟。\n第2章 江湖\n{}",
            "舟行千里。\n".repeat(300)
        );
        let second = text.find("第2章").unwrap();
        for edit in ["草木!", "草木!!", "草"] {
            let mut history = History::default();
            history.open("甲".into(), &text, String::new());
            history.current_mut().position = second;
            history.current_mut().bookmarks = vec![0, second];
            let revised = text.replace("草木", edit);
            let new = revised.find("第2章").unwrap();
            history.open("甲".into(), &revised, String::new());
            assert_eq!(history.current().position, new);
            assert_eq!(history.current().bookmarks, [0, new]);
        }
    }

    #[test]
    fn revising_an_older_copy_respects_bookmark_deletion_in_the_newer_copy() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("甲.txt");
        let b = dir.path().join("乙.txt");
        let text = "灯下读书。".repeat(300);
        fs::write(&a, &text).unwrap();
        fs::write(&b, &text).unwrap();
        let mut history = History::default();
        history.open(a.clone(), &text, String::new());
        history.current_mut().bookmarks.push(0);
        history.open(b, &text, String::new());
        history.current_mut().bookmarks.clear();
        history.open(a, &text.replacen("灯下", "窗前", 1), String::new());
        assert!(history.current().bookmarks.is_empty());
    }

    #[test]
    fn rename_and_append_keep_progress_but_replacement_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("旧名.txt");
        let new = dir.path().join("新名.txt");
        let mut history = History::default();
        history.open(old, "一二", String::new());
        history.recent[0].position = 3;
        history.recent[0].bookmarks.push(3);
        history.open(new.clone(), "一二", String::new());
        assert_eq!(history.recent.len(), 1);
        history.open(new.clone(), "一二三", String::new());
        assert_eq!(history.recent[0].position, 3);
        assert_eq!(history.recent[0].bookmarks, [3]);
        history.open(new, "一三三", String::new());
        assert_eq!(history.recent[0].position, 0);
        assert!(history.recent[0].bookmarks.is_empty());
    }

    #[test]
    fn appending_to_a_copy_keeps_the_latest_progress_for_the_original_text() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("原书.txt");
        let copy = dir.path().join("副本.txt");
        let path = dir.path().join("history.json");
        fs::write(&original, "abcde").unwrap();
        let open = |history: &mut History, book: &Path| {
            let text = fs::read_to_string(book).unwrap();
            history.open(book.to_owned(), &text, String::new());
        };
        for clear in [false, true] {
            let mut history = History::default();
            fs::copy(&original, &copy).unwrap();
            open(&mut history, &original);
            history.current_mut().position = 1;
            history.toggle_bookmark(1..2);
            open(&mut history, &copy);
            history.current_mut().position = 3;
            history.toggle_bookmark(1..2);
            if clear {
                history.clear_recent(false);
            }
            fs::write(&copy, "abcdef").unwrap();
            open(&mut history, &copy);
            assert_eq!(history.current().position, 3);
            assert!(history.current().bookmarks.is_empty());
            history.current_mut().position = 4;
            history.toggle_bookmark(4..5);

            history.write_to(&path).unwrap();
            let mut restored = History::read_from(&path).unwrap();
            open(&mut restored, &original);
            assert_eq!(restored.current().position, 3, "clear={clear}");
            assert!(restored.current().bookmarks.is_empty(), "clear={clear}");
        }
    }

    #[test]
    fn clearing_recent_does_not_restore_old_progress_after_an_append() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let book = dir.path().join("连载.txt");
        let mut history = History::default();
        history.open(book.clone(), "甲乙", String::new());
        history.current_mut().position = 3;
        history.toggle_bookmark(3..6);
        history.open(book.clone(), "甲乙丙", String::new());
        history.current_mut().position = 0;
        history.toggle_bookmark(3..6);
        history.clear_recent(false);
        history.write_to(&path).unwrap();

        let mut restored = History::read_from(&path).unwrap();
        restored.open(book, "甲乙丙", String::new());
        assert_eq!(restored.current().position, 0);
        assert!(restored.current().bookmarks.is_empty());
    }

    #[test]
    fn keeps_existing_copies_and_distinguishes_books_with_a_shared_opening() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("原书.txt");
        fs::write(&original, "第一卷").unwrap();
        let mut history = History::default();
        history.open(original.clone(), "第一卷", String::new());
        history.recent[0].position = 3;
        history.open(dir.path().join("副本.txt"), "第一卷", String::new());
        assert_eq!(history.recent[0].position, 3);
        assert_eq!(history.recent[1].path, original);
        history.open(dir.path().join("另一册.txt"), "第一卷 开篇", String::new());
        assert_eq!(history.recent[0].position, 0);
    }

    #[test]
    fn clearing_recent_keeps_the_latest_state_across_existing_copies() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("原书.txt");
        let copy = dir.path().join("副本.txt");
        let text = "甲乙丙丁";
        fs::write(&original, text).unwrap();
        fs::write(&copy, text).unwrap();
        for position in [6, 0] {
            let mut history = History::default();
            history.open(original.clone(), text, String::new());
            history.current_mut().position = 3;
            history.current_mut().bookmarks.push(3);
            history.open(copy.clone(), text, String::new());
            history.current_mut().position = position;
            history.current_mut().bookmarks.clear();
            history.clear_recent(false);
            let path = dir.path().join("history.json");
            history.write_to(&path).unwrap();
            let mut history = History::read_from(&path).unwrap();
            assert!(history.recent.is_empty());
            history.open(original.clone(), text, String::new());
            assert_eq!(history.current().position, position);
            assert!(history.current().bookmarks.is_empty());
        }
    }

    #[test]
    fn fuzz_missing_copies_keep_the_latest_position_and_bookmarks() {
        use std::collections::BTreeSet;

        for (seed, mut rng) in crate::fuzz::cases() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("history.json");
            let text = "甲\n乙\n丙\n丁\n";
            let mut history = History::default();
            let mut marks = BTreeSet::new();
            let mut position = 0;
            let mut copies = Vec::new();
            for i in 0..rng.usize(2..=5) {
                let copy = dir.path().join(format!("副本{i}.txt"));
                fs::write(&copy, text).unwrap();
                history.open(copy.clone(), text, String::new());
                copies.push(copy);
                position = rng.usize(0..4) * 4;
                let book = history.current_mut();
                book.position = position;
                if !marks.insert(position) {
                    marks.remove(&position);
                }
                history.toggle_bookmark(position..position + 3);
            }
            let reading = rng.bool();
            if !reading {
                history.write_to(&path).unwrap();
                history = History::read_from(&path).unwrap();
            }
            let mut removed = Vec::new();
            for _ in 1..rng.usize(2..=copies.len()) {
                let missing = copies.remove(rng.usize(0..copies.len()));
                fs::remove_file(&missing).unwrap();
                assert!(history.remove_missing(&missing, reading));
                removed.push(missing);
            }
            if rng.bool() {
                history.clear_recent(reading);
            }
            history.write_to(&path).unwrap();
            let mut restored = History::read_from(&path).unwrap();
            let context = format!("seed={seed} reading={reading} removed={removed:?}");
            assert!(
                restored.recent.iter().all(|r| !removed.contains(&r.path)),
                "{context}"
            );
            let copy = rng.choice(copies).unwrap();
            let text = fs::read_to_string(&copy).unwrap();
            restored.open(copy, &text, String::new());
            assert_eq!(restored.current().position, position, "{context}");
            assert_eq!(
                restored.current().bookmarks,
                Vec::from_iter(marks),
                "{context}"
            );
        }
    }

    #[test]
    fn legacy_archive_cannot_restore_an_old_copy_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        let original = dir.path().join("原书.txt");
        let latest = dir.path().join("副本.txt");
        let text = "甲乙丙丁";
        fs::write(&original, text).unwrap();
        fs::write(&latest, text).unwrap();
        let mut history = History::default();
        history.open(original.clone(), text, String::new());
        history.current_mut().position = 3;
        history.toggle_bookmark(3..6);
        history.open(latest.clone(), text, String::new());
        history.current_mut().position = 0;
        history.current_mut().bookmarks.clear();
        // Earlier versions archived an evicted copy with its stale reading state.
        Arc::make_mut(&mut history.archive).push(history.recent.pop().unwrap());
        history.write_to(&path).unwrap();
        let mut history = History::read_from(&path).unwrap();
        fs::remove_file(&latest).unwrap();
        assert!(history.remove_missing(&latest, false));
        history.open(original, text, String::new());
        assert_eq!(history.current().position, 0);
        assert!(history.current().bookmarks.is_empty());
    }

    #[test]
    fn evicted_copy_cannot_restore_deleted_bookmarks() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("原书.txt");
        let latest = dir.path().join("副本.txt");
        let text = "甲乙丙丁";
        fs::write(&original, text).unwrap();
        fs::write(&latest, text).unwrap();
        let mut history = History::default();
        history.open(original.clone(), text, String::new());
        history.toggle_bookmark(0..3);
        history.open(latest.clone(), text, String::new());
        history.toggle_bookmark(0..3);
        for i in 1..RECENT_LIMIT {
            let other = dir.path().join(format!("书{i}.txt"));
            let content = format!("其他书{i}");
            fs::write(&other, &content).unwrap();
            history.open(other, &content, String::new());
        }
        fs::remove_file(&latest).unwrap();
        assert!(history.remove_missing(&latest, false));
        history.open(original, text, String::new());
        assert!(history.current().bookmarks.is_empty());
    }

    #[test]
    fn recent_limit_does_not_erase_bookmarks_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.json");
        let mut history = History::read_from(&file).unwrap();
        history.open("book".into(), "原书", String::new());
        history.recent[0].bookmarks.push(3);
        history.write_to(&file).unwrap();
        for i in 0..12 {
            history.open(i.to_string().into(), &i.to_string(), String::new());
        }
        history.preferences.theme = Theme::Dark;
        history.write_to(&file).unwrap();
        let mut loaded = History::read_from(&file).unwrap();
        assert_eq!(loaded.recent.len(), 10);
        assert_eq!(loaded.preferences.theme, Theme::Dark);
        loaded.open("book".into(), "原书", String::new());
        assert_eq!(loaded.recent[0].bookmarks, [3]);
    }

    #[test]
    fn invalid_offsets_are_repaired_before_display() {
        let mut history = History::default();
        history.open("book".into(), "一二", String::new());
        history.recent[0].position = 4;
        history.recent[0].bookmarks = vec![1, 3, 3, 0, 6, usize::MAX];
        history.open("book".into(), "一二", String::new());
        assert_eq!(history.recent[0].position, 3);
        assert_eq!(history.recent[0].bookmarks, [0, 3]);
    }

    #[test]
    fn changing_decoding_and_back_keeps_the_original_bookmarks() {
        let mut history = History::default();
        history.open("book".into(), "你好", String::new());
        history.recent[0].bookmarks.push(3);
        history.open("book".into(), "乱码", String::new());
        assert!(history.recent[0].bookmarks.is_empty());
        history.open("book".into(), "你好", String::new());
        assert_eq!(history.recent[0].bookmarks, [3]);
    }

    #[test]
    fn a_shorter_prefix_does_not_hide_the_original_book() {
        let mut history = History::default();
        history.open("book".into(), "第一章\n第二章", String::new());
        history.recent[0].bookmarks.push(10);
        history.open("book".into(), "第一章", String::new());
        history.open("book".into(), "第一章\n第二章", String::new());
        assert_eq!(history.recent[0].bookmarks, [10]);
    }

    #[test]
    fn second_window_reads_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, writer) = Store::load_from(dir.path()).unwrap();
        let writer = writer.unwrap();
        history.open("book".into(), "正文", String::new());
        writer.save(&history).unwrap();
        let (second, other_writer) = Store::load_from(dir.path()).unwrap();
        assert!(other_writer.is_none());
        assert_eq!(second.recent[0].path, Path::new("book"));
        drop(writer);
        assert!(Store::load_from(dir.path()).unwrap().1.is_some());
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_paths_round_trip() {
        use std::os::unix::ffi::OsStringExt;
        let path = PathBuf::from(std::ffi::OsString::from_vec(vec![0xfe, 0xee]));
        let dir = tempfile::tempdir().unwrap();
        let (mut history, writer) = Store::load_from(dir.path()).unwrap();
        history.open(path.clone(), "正文", String::new());
        writer.unwrap().save(&history).unwrap();
        let (loaded, _) = Store::load_from(dir.path()).unwrap();
        assert_eq!(loaded.recent[0].path, path);
    }

    #[test]
    fn broken_file_is_reported_and_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("history.json");
        fs::write(&file, b"{").unwrap();
        assert!(History::read_from(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");
    }
}
