use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

pub struct StoreWatch {
    _watcher: RecommendedWatcher,
    rx: Receiver<notify::Result<Event>>,
    pending: Option<Instant>,
}
impl StoreWatch {
    pub fn new(path: &Path) -> notify::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(move |event| {
            let _ = tx.send(event);
        })?;
        watcher.watch(path, RecursiveMode::NonRecursive)?;
        Ok(Self {
            _watcher: watcher,
            rx,
            pending: None,
        })
    }
    pub fn changed(&mut self) -> bool {
        while let Ok(event) = self.rx.try_recv() {
            if event.map_or(true, |e| {
                !e.kind.is_access()
                    && e.paths.iter().any(|p| {
                        p.extension().and_then(|s| s.to_str()) == Some("md")
                            || p.extension().is_none()
                    })
            }) {
                self.pending = Some(Instant::now());
            }
        }
        if self
            .pending
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(120))
        {
            self.pending = None;
            true
        } else {
            false
        }
    }
}
