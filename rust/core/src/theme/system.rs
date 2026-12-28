//! OS callbacks run outside the UI loop. Coalesce changes and let the UI
//! thread apply the latest one alongside the other preference updates.
use crate::history::Preferences;
use mundy::{ColorScheme, Interest};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Default)]
struct Pending {
    scheme: Mutex<Option<ColorScheme>>,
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
            if let Some(wake) = state.wake.get() {
                wake();
            }
        });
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
