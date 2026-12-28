use super::{History, Store};
use std::{
    io,
    sync::Arc,
    thread::{self, JoinHandle},
};

/// The UI owns the latest history. Keep one snapshot in flight and coalesce
/// further requests until the next poll, without blocking on the filesystem.
pub struct Autosave {
    store: Arc<Store>,
    worker: Option<JoinHandle<io::Result<()>>>,
    pending: bool,
    retry_on_flush: bool,
}

impl Store {
    pub fn background(self) -> Autosave {
        Autosave {
            store: Arc::new(self),
            worker: None,
            pending: false,
            retry_on_flush: false,
        }
    }
}

impl Autosave {
    pub fn busy(&self) -> bool {
        self.worker.is_some() || self.pending
    }

    pub fn update(&mut self, history: &History, requested: bool) -> io::Result<()> {
        if self.worker.as_ref().is_some_and(|job| !job.is_finished()) {
            self.pending |= requested;
            return Ok(());
        }
        let due = std::mem::take(&mut self.pending) || requested;
        if !due && self.worker.is_none() {
            return Ok(());
        }
        let result = self.wait().and_then(|()| {
            if due {
                let store = self.store.clone();
                let snapshot = history.clone();
                self.worker = Some(thread::Builder::new().spawn(move || store.save(&snapshot))?);
            }
            Ok(())
        });
        // A persistent I/O error must not keep an idle window awake.
        self.retry_on_flush = result.is_err();
        result
    }

    fn wait(&mut self) -> io::Result<()> {
        if let Some(job) = self.worker.take() {
            job.join()
                .map_err(|_| io::Error::other("后台保存任务中断"))??;
        }
        Ok(())
    }

    pub fn flush(&mut self, history: &History, dirty: bool) -> io::Result<()> {
        let pending = std::mem::take(&mut self.pending);
        if self.wait().is_err() || pending || dirty || self.retry_on_flush {
            let result = self.store.save(history);
            self.retry_on_flush = result.is_err();
            return result;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    #[test]
    fn requests_during_a_stalled_write_keep_only_the_latest_state() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, store) = Store::load_from(dir.path()).unwrap();
        let mut autosave = store.unwrap().background();
        let first = history.clone();
        let writer = autosave.store.clone();
        let (release, gate) = mpsc::channel();
        autosave.worker = Some(thread::spawn(move || {
            gate.recv_timeout(Duration::from_secs(5)).unwrap();
            writer.save(&first)
        }));

        for width in 300..=350 {
            history.preferences.sidebar_width = width as f32;
            autosave.update(&history, true).unwrap();
        }
        assert!(Store::load_from(dir.path()).unwrap().1.is_none());
        assert!(!dir.path().join("history.json").exists());
        release.send(()).unwrap();
        autosave.flush(&history, false).unwrap();
        let (after, _) = Store::load_from(dir.path()).unwrap();
        assert_eq!(after.preferences.sidebar_width, 350.);
    }
}
