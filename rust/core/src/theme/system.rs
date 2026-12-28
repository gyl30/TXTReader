//! OS callbacks run outside the UI loop. Coalesce changes and let the UI
//! thread apply the latest one alongside the other preference updates.
use crate::history::Preferences;
use mundy::{ColorScheme, Interest};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

#[derive(Default)]
struct Pending {
    scheme: Mutex<Option<ColorScheme>>,
    ready: Condvar,
    wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

pub struct SystemTheme {
    pending: Arc<Pending>,
    _subscription: mundy::Subscription,
}

impl SystemTheme {
    pub fn watch() -> Self {
        let pending = Arc::new(Pending::default());
        let state = pending.clone();
        let subscription = mundy::Preferences::subscribe(Interest::ColorScheme, move |prefs| {
            *state.scheme.lock().unwrap() = Some(prefs.color_scheme);
            state.ready.notify_one();
            if let Some(wake) = state.wake.get() {
                wake();
            }
        });
        // Usually the first notification arrives before the window opens.
        // A slow or unavailable desktop portal must not block startup.
        #[cfg(not(target_os = "macos"))]
        drop(pending.ready.wait_timeout_while(
            pending.scheme.lock().unwrap(),
            std::time::Duration::from_millis(60),
            |s| s.is_none(),
        ));
        Self {
            pending,
            _subscription: subscription,
        }
    }

    pub fn on_change(&self, wake: impl Fn() + Send + Sync + 'static) {
        if self.pending.wake.set(Box::new(wake)).is_ok() && self.pending() {
            self.pending.wake.get().unwrap()();
        }
    }

    pub(crate) fn pending(&self) -> bool {
        self.pending.scheme.lock().unwrap().is_some()
    }

    pub fn apply(&self, prefs: &mut Preferences) -> bool {
        let Some(scheme) = self.pending.scheme.lock().unwrap().take() else {
            return false;
        };
        prefs.follow_system(scheme)
    }
}
