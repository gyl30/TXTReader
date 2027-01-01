use crate::{
    book::{Book, BookError, Chapter},
    history::{History, Record},
    search::{Hits, Search},
};
use encoding_rs::Encoding;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock, mpsc},
};

type Task<T> = Box<dyn FnOnce() -> T + Send>;
pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

/// At most one worker and one replacement per operation. Superseded results
/// never reach the view, even if a worker completes before its next poll.
pub struct Latest<T> {
    worker: Option<mpsc::Receiver<Result<T, &'static str>>>,
    pub(crate) wake: Option<Wake>,
    next: Option<Task<T>>,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self {
            worker: None,
            wake: None,
            next: None,
        }
    }
}

impl<T: Send + 'static> Latest<T> {
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    pub fn submit(&mut self, job: impl FnOnce() -> T + Send + 'static) {
        if self.busy() {
            self.next = Some(Box::new(job));
            // A cancelled search may have finished while there was no query to poll.
            self.poll();
        } else {
            self.start(Box::new(job));
        }
    }

    fn start(&mut self, job: Task<T>) {
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let wake = self.wake.clone();
        let started = std::thread::Builder::new().spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                .map_err(|_| "后台任务中断");
            if tx.send(result).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        });
        if started.is_err()
            && let Some(wake) = &self.wake
        {
            wake();
        }
    }

    pub fn poll(&mut self) -> Option<Result<T, &'static str>> {
        let result = match self.worker.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("无法启动后台任务"),
        };
        self.worker = None;
        if let Some(job) = self.next.take() {
            self.start(job);
            return None;
        }
        Some(result)
    }
}

pub struct Document {
    pub text: Arc<String>,
    pub chapters: Vec<Chapter>,
    pub encoding: &'static str,
    // Qt counts positions in UTF-16 code units. Keep the cost of displaying
    // progress bounded even near the end of a large book.
    units: Vec<(usize, usize)>,
}

fn utf16_units(block: &str) -> usize {
    if block.is_ascii() {
        return block.len();
    }
    // Only four-byte UTF-8 sequences need a second UTF-16 code unit.
    let pairs: u32 = block.as_bytes().iter().map(|&b| u32::from(b >= 0xf0)).sum();
    block.chars().count() + pairs as usize
}

impl From<Book> for Document {
    fn from(book: Book) -> Self {
        let units = progress_index(&book.text);
        Self {
            text: Arc::new(book.text),
            chapters: book.chapters,
            encoding: book.encoding,
            units,
        }
    }
}

fn progress_index(text: &str) -> Vec<(usize, usize)> {
    let mut units = vec![(0, 0)];
    let (mut start, mut total) = (0, 0);
    while start < text.len() {
        let end = text.floor_char_boundary((start + 4096).min(text.len()));
        total += utf16_units(&text[start..end]);
        units.push((end, total));
        start = end;
    }
    units
}

// 后台任务只借用正文。系统无法再创建线程时仍可在当前线程完成开书。
fn alongside<T: Send, U>(
    text: &str,
    worker: impl Fn(&str) -> T + Sync,
    local: impl FnOnce() -> U,
) -> (T, U) {
    if text.len() < 4 * 1024 * 1024 {
        return (worker(text), local());
    }
    std::thread::scope(|scope| {
        let task = std::thread::Builder::new().spawn_scoped(scope, || worker(text));
        let value = local();
        let result = match task {
            Ok(handle) => handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            Err(_) => worker(text),
        };
        (result, value)
    })
}

fn index_and_hash(text: &str) -> (Vec<(usize, usize)>, String) {
    alongside(text, progress_index, || {
        blake3::hash(text.as_bytes()).to_hex().to_string()
    })
}

impl Document {
    pub fn chapter_at(&self, offset: usize) -> usize {
        self.chapters
            .partition_point(|c| c.offset <= offset)
            .saturating_sub(1)
    }

    pub fn bookmark_label(&self, offset: usize) -> String {
        let chapter = &self.chapters[self.chapter_at(offset)];
        let excerpt = crate::search::excerpt_with_context(&self.text, offset, 0);
        let snippet = if excerpt == chapter.title {
            "本章开头"
        } else {
            excerpt
        };
        format!("{}\n{snippet}", chapter.label())
    }

    pub fn offset_at(&self, fraction: f32) -> usize {
        let units =
            (fraction.clamp(0., 1.) as f64 * self.units.last().unwrap().1 as f64).round() as usize;
        let (start, mut seen) = self.units[self.units.partition_point(|&(_, n)| n <= units) - 1];
        for (i, ch) in self.text[start..].char_indices() {
            seen += ch.len_utf16();
            if seen > units {
                return start + i;
            }
        }
        self.text
            .floor_char_boundary(self.text.len().saturating_sub(1))
    }

    pub fn percent(&self, offset: usize) -> f64 {
        let offset = self.text.floor_char_boundary(offset.min(self.text.len()));
        let (start, before) = self.units[self.units.partition_point(|&(pos, _)| pos <= offset) - 1];
        let units = before + utf16_units(&self.text[start..offset]);
        100. * units as f64 / self.units.last().unwrap().1.max(1) as f64
    }
}

enum OpenIntent {
    Open,
    ChangeRule,
}

/// A new rule is committed only after the corresponding file opens successfully.
pub enum RuleChange {
    Unchanged,
    Default(String),
    Reload(OpenRequest),
}

impl RuleChange {
    pub fn prepare(history: &History, reading: bool, mut rule: String) -> Result<Self, BookError> {
        let current = if reading {
            &history.current().rule
        } else {
            &history.default_rule
        };
        if rule.is_empty() || rule == crate::book::editor_rule(current) {
            return Ok(Self::Unchanged);
        }
        if rule == crate::book::DEFAULT_CHAPTER_RULE {
            rule.clear();
        } else {
            // Validate new input with the strict dialect before reading the file.
            crate::book::chapters("", &rule)?;
        }
        if !reading {
            return Ok(Self::Default(rule));
        }
        let mut request = OpenRequest::new(history, history.current().path().to_owned());
        request.rule = rule;
        request.intent = OpenIntent::ChangeRule;
        Ok(Self::Reload(request))
    }
}

pub struct OpenRequest {
    path: PathBuf,
    rule: String,
    encoding: Option<&'static Encoding>,
    intent: OpenIntent,
}

pub enum OpenFailure {
    KeepReading(String),
    Welcome(String),
}

pub struct OpenResult<Index> {
    request: OpenRequest,
    result: Result<(Document, String, Index), BookError>,
}

impl OpenRequest {
    pub fn new(history: &History, path: PathBuf) -> Self {
        let path = std::path::absolute(&path).unwrap_or(path);
        let record = history.lookup(&path);
        Self::with_rule(path, history.default_rule.clone(), record)
    }

    pub(crate) fn same_file(&self, record: &Record) -> bool {
        self.path == record.path()
    }

    pub fn recent(record: &Record) -> Self {
        Self::with_rule(record.path().to_owned(), record.rule.clone(), Some(record))
    }

    fn with_rule(path: PathBuf, rule: String, record: Option<&Record>) -> Self {
        let encoding = record
            .and_then(|r| r.encoding.as_ref())
            .and_then(|s| Encoding::for_label(s.as_bytes()));
        Self {
            path,
            rule,
            encoding,
            intent: OpenIntent::Open,
        }
    }

    fn chapters(&mut self, text: &str) -> Result<Vec<Chapter>, BookError> {
        match Book::saved_chapters(text, &self.rule) {
            Err(BookError::Rule(_) | BookError::TooManyChapters)
                if !self.rule.is_empty() && !matches!(self.intent, OpenIntent::ChangeRule) =>
            {
                self.rule.clear();
                Book::saved_chapters(text, "")
            }
            result => result,
        }
    }

    pub fn run<Index>(self, index: impl FnOnce(&str) -> Index) -> OpenResult<Index> {
        self.run_with_previous(None, index)
    }

    pub(crate) fn run_with_previous<Index>(
        mut self,
        previous: Option<Arc<String>>,
        index: impl FnOnce(&str) -> Index,
    ) -> OpenResult<Index> {
        let result =
            Book::read_text(&self.path, self.encoding, previous).and_then(|(text, encoding)| {
                let ((units, digest), chapters) =
                    alongside(&text, index_and_hash, || self.chapters(&text));
                let chapters = chapters?;
                let index = index(&text);
                let document = Document {
                    text,
                    encoding,
                    chapters,
                    units,
                };
                Ok((document, digest, index))
            });
        OpenResult {
            request: self,
            result,
        }
    }
}

impl<Index> OpenResult<Index> {
    pub fn apply(
        result: Result<Self, &'static str>,
        history: &mut History,
        reading: bool,
    ) -> Result<(Document, Index), OpenFailure> {
        let opened = result.map_err(|err| OpenFailure::KeepReading(err.into()))?;
        let OpenRequest {
            path,
            rule,
            encoding,
            intent,
        } = opened.request;
        let (document, digest, index) = opened.result.map_err(|err| {
            let message = format!("{} · {err}", crate::display_name(&path));
            if matches!(intent, OpenIntent::ChangeRule) {
                OpenFailure::KeepReading(message)
            } else if matches!(err, BookError::Read(ref e) if e.kind() == std::io::ErrorKind::NotFound) {
                history.remove_missing(&path, reading);
                OpenFailure::KeepReading(message)
            } else {
                OpenFailure::Welcome(message)
            }
        })?;
        history.default_rule.clone_from(&rule);
        history.open_hashed(path, &document.text, rule, digest);
        history.current_mut().encoding = encoding.map(|e| e.name().to_owned());
        Ok((document, index))
    }
}

struct PendingSearch {
    book: Arc<String>,
    query: Arc<str>,
    result: Arc<OnceLock<Search>>,
    first: Option<mpsc::Receiver<Search>>,
}

#[derive(Default)]
pub struct Searches {
    jobs: Latest<()>,
    pending: Option<PendingSearch>,
}

impl Searches {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn on_ready(&mut self, wake: Wake) {
        self.jobs.wake = Some(wake);
    }

    pub(crate) fn cancel(&mut self) {
        self.pending = None;
        self.jobs.next = None;
    }

    pub fn find(&mut self, book: &Document, query: &str) -> Option<Search> {
        if query.is_empty() || book.text.len() < 256 * 1024 {
            self.cancel();
            return Some(Search::find(&book.text, query));
        }
        let (tx, first) = mpsc::channel();
        let result = Arc::new(OnceLock::new());
        let request = Arc::downgrade(&result);
        let query = Arc::<str>::from(query);
        self.pending = Some(PendingSearch {
            book: book.text.clone(),
            query: query.clone(),
            result,
            first: Some(first),
        });
        let text = book.text.clone();
        let mut wake = self.jobs.wake.clone().filter(|_| query.len() <= 64 * 1024);
        self.jobs.submit(move || {
            let progress = |hits: &Hits, remaining| {
                if request.strong_count() == 0 {
                    return false;
                }
                // 只发布首次命中的一块。即将结束的短搜索直接等待完整结果。
                if !hits.is_empty()
                    && remaining >= 4 * 1024 * 1024
                    && let Some(notify) = wake.take()
                {
                    let first = Search {
                        query: query.to_string(),
                        hits: hits.clone(),
                        selected: 0,
                    };
                    if tx.send(first).is_err() {
                        return false;
                    }
                    notify();
                }
                true
            };
            if let Some(search) = Search::find_while(&text, &query, progress)
                && let Some(result) = request.upgrade()
            {
                let _ = result.set(search);
            }
        });
        None
    }

    pub(crate) fn showing_first_batch(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.first.is_none())
    }

    pub(crate) fn awaiting_first_batch(&self) -> Option<&str> {
        let pending = self.pending.as_ref()?;
        pending.first.as_ref().map(|_| pending.query.as_ref())
    }

    pub fn poll(&mut self, book: &Document) -> Option<Result<Search, &'static str>> {
        if !Arc::ptr_eq(&self.pending.as_ref()?.book, &book.text) {
            self.cancel();
            return None;
        }
        if let Some(done) = self.jobs.poll() {
            let pending = self.pending.take()?;
            return Some(done.and_then(|()| {
                Arc::into_inner(pending.result)
                    .and_then(OnceLock::into_inner)
                    .ok_or("后台任务中断")
            }));
        }
        let pending = self.pending.as_mut()?;
        let first = pending.first.as_ref()?.try_recv().ok()?;
        pending.first = None;
        Some(Ok(first))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn document(text: String) -> Document {
        Document::from(Book {
            text,
            chapters: Vec::new(),
            encoding: "UTF-8",
        })
    }

    #[test]
    fn large_book_index_and_hash_match_the_normalized_text() {
        let text = "江🌊\n".repeat(512 * 1024);
        let (units, digest) = index_and_hash(&text);
        assert_eq!(digest, blake3::hash(text.as_bytes()).to_hex().as_str());
        assert_eq!(
            units.last(),
            Some(&(text.len(), text.encode_utf16().count()))
        );
        assert_eq!(units, progress_index(&text));
    }

    #[test]
    fn invalid_saved_rule_falls_back_to_the_same_text_and_progress() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let text =
            "第1章 夜航\n".to_owned() + &"江上明月🌙\n".repeat(300_000) + "第2章 渡口\n尾声。";
        std::fs::write(file.path(), &text).unwrap();
        let request = OpenRequest::with_rule(file.path().to_owned(), "[".into(), None);
        let opened = request.run(str::len);
        assert!(opened.request.rule.is_empty());
        let (book, digest, bytes) = opened.result.unwrap();
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[1].title, "第2章 渡口");
        assert_eq!(bytes, text.len());
        assert_eq!(digest, blake3::hash(text.as_bytes()).to_hex().as_str());
        assert_eq!(
            book.units.last(),
            Some(&(bytes, text.encode_utf16().count()))
        );
    }

    #[test]
    fn progress_counts_surrogate_pairs_across_index_boundaries() {
        let book = document("a".repeat(4095) + &"🌉船é𐀀".repeat(700) + "终");
        let total = book.text.encode_utf16().count();
        for at in [0, 4094, 4095, 4099, 8192, 12288, book.text.len() - 3] {
            let offset = book.text.floor_char_boundary(at);
            let units = book.text[..offset].encode_utf16().count();
            let expected = 100. * units as f64 / total as f64;
            assert_eq!(book.percent(at), expected);
            assert_eq!(book.offset_at((expected / 100.) as f32), offset);
        }
    }

    #[test]
    fn interrupted_job_wakes_the_reader_and_allows_retry() {
        let (tx, rx) = mpsc::channel();
        let mut jobs = Latest {
            wake: Some(Arc::new(move || tx.send(()).unwrap())),
            ..Default::default()
        };
        jobs.submit(|| panic!("interrupted"));
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(jobs.poll(), Some(Err("后台任务中断")));
        jobs.submit(|| 42);
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(jobs.poll(), Some(Ok(42)));
    }

    #[test]
    fn clearing_search_releases_the_book_without_polling() {
        let book = document("月亮".repeat(100_000));
        let text = Arc::downgrade(&book.text);
        let mut searches = Searches::default();
        assert!(searches.find(&book, "月").is_none());
        assert!(searches.find(&book, "亮").is_none());
        assert!(searches.find(&book, "").unwrap().hits.is_empty());
        assert!(!searches.busy());
        drop(book);

        let deadline = Instant::now() + Duration::from_secs(3);
        while text.strong_count() > 0 {
            assert!(
                Instant::now() < deadline,
                "cleared search kept the book alive"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn search_only_returns_the_latest_query_for_the_current_book() {
        let old = document("日".repeat(300_000));
        let book = document("月".repeat(100_000) + "月亮");
        let mut searches = Searches::default();
        assert!(searches.find(&old, "日").is_none());
        assert!(searches.poll(&book).is_none());
        assert!(!searches.busy());

        for query in ["月", "无", "月亮"] {
            assert!(searches.find(&book, query).is_none());
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let search = loop {
            if let Some(result) = searches.poll(&book) {
                break result.unwrap();
            }
            assert!(Instant::now() < deadline, "latest search did not finish");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(search.query, "月亮");
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.active(), Some(300_000));
        assert!(!searches.busy());
        assert!(searches.poll(&book).is_none());
    }
}
