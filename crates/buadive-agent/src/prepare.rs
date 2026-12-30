//! Concurrent session preparation (DIVE2.md §1 / Skydive-Neo).
//!
//! Overlaps foreground UIA snapshot capture, scoped provider readiness verification, and
//! lightweight network health checking the moment activation or filler speech begins —
//! skipping work that is already fresh and cancelling cleanly on Stop.

use buadive_core::{AppConfig, NetworkSnapshot, SteeringHub};
use buadive_cursor::ScreenPrint;
use buadive_providers::ProviderEngine;
use buadive_uia::{UiSnapshot, UiaEngine};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const SNAPSHOT_FRESH_MS: u64 = 350;
/// A screen read started while the user was finishing the phrase.
pub(crate) const SPEECH_SNAPSHOT_FRESH_MS: u64 = 700;
/// So long the last reading counts if the window still looks exactly the same. Reading a page
/// takes 0.2 s on an old computer, and comparing the picture a tenth of that.
const SAME_LOOKS: Duration = Duration::from_secs(4);

#[derive(Debug, Clone)]
pub struct PreparedContext {
    pub snapshot: Option<UiSnapshot>,
    pub readiness: Result<(u64, bool), String>,
    pub network: NetworkSnapshot,
    pub prepared_ms: u64,
    pub captured_at: Instant,
}

#[derive(Clone, Default)]
pub struct SessionPreparer {
    cached_snapshot: Arc<Mutex<Option<(Instant, UiSnapshot)>>>,
    /// How the window looked right before that reading, and which reading it was.
    looks: Arc<Mutex<Option<(ScreenPrint, u64)>>>,
    /// Held while reading the screen, so a second reader waits for that result
    /// instead of walking the same window again.
    capture: Arc<tokio::sync::Mutex<()>>,
}

impl SessionPreparer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a cached foreground snapshot if younger than `max_age`, avoiding redundant UIA walks.
    pub fn fresh_snapshot(&self, max_age: Duration) -> Option<UiSnapshot> {
        let guard = self.cached_snapshot.lock();
        guard
            .as_ref()
            .filter(|(t, _)| t.elapsed() <= max_age)
            .map(|(_, s)| s.clone())
    }

    /// Returns a recent snapshot, joins one already in progress, or captures a new one.
    pub async fn snapshot(&self, uia: &UiaEngine, max_age: Duration) -> Option<UiSnapshot> {
        if let Some(snap) = self.fresh_snapshot(max_age) {
            return Some(snap);
        }
        if let Some(mut snap) = self.unchanged_snapshot(uia) {
            // Something may have been opened behind it.
            if let Ok(windows) = uia.list_windows().await { snap.open_windows = windows; }
            return Some(snap);
        }
        let _reading = self.capture.lock().await;
        if let Some(snap) = self.fresh_snapshot(max_age) {
            return Some(snap);
        }
        let before = buadive_cursor::foreground_window_rect().and_then(|w| ScreenPrint::capture(w.0));
        let snap = uia.snapshot_foreground(90).await.ok()?;
        self.store_snapshot(snap.clone());
        *self.looks.lock() = before.filter(|p| p.hwnd == snap.window.hwnd).map(|p| (p, uia.readings()));
        Some(snap)
    }

    /// The last reading, if the same window is in front and nothing on it changed since.
    /// Nor was another list read, because its elements have other numbers.
    fn unchanged_snapshot(&self, uia: &UiaEngine) -> Option<UiSnapshot> {
        let snap = self.fresh_snapshot(SAME_LOOKS)?;
        let looks = self.looks.lock();
        let (then, _) = looks.as_ref().filter(|(p, reading)| *reading == uia.readings() && p.hwnd == snap.window.hwnd && buadive_cursor::window_title(p.hwnd) == snap.window.title)?;
        let now = ScreenPrint::capture(then.hwnd)?;
        (now.changed_tiles(then) & !crate::eye::under_bar(&now) == 0).then_some(snap)
    }

    pub fn store_snapshot(&self, snap: UiSnapshot) {
        *self.cached_snapshot.lock() = Some((Instant::now(), snap));
        *self.looks.lock() = None;
    }

    pub fn invalidate_snapshot(&self) {
        *self.cached_snapshot.lock() = None;
    }

    /// Runs foreground UIA capture, coalesced provider readiness check, and network probe
    /// concurrently, cancelling immediately if `hub` fires Stop.
    pub async fn prepare_concurrent<F>(
        &self,
        uia: &UiaEngine,
        providers: &ProviderEngine,
        cfg: &AppConfig,
        hub: &SteeringHub,
        skip_snapshot: bool,
        validate_reply: F,
    ) -> PreparedContext
    where
        F: Fn(&str) -> bool + Send + Sync,
    {
        let started = Instant::now();
        let ttl = Duration::from_secs(cfg.readiness_ttl_secs.max(15));
        providers.open_connection(&cfg.provider, cfg.api());
        let snap_fut = async {
            if skip_snapshot {
                return None;
            }
            self.snapshot(uia, Duration::from_millis(SNAPSHOT_FRESH_MS)).await
        };

        let ready_fut = providers.ensure_ready(
            &cfg.provider,
            cfg.api(),
            &cfg.model,
            cfg.reasoning_effort,
            ttl,
            validate_reply,
        );

        let net_fut = async {
            if cfg.network_health_monitoring {
                providers.network_monitor().probe(false).await
            } else {
                providers.network_monitor().snapshot()
            }
        };

        tokio::select! {
            biased;
            _ = hub.cancelled() => PreparedContext {
                snapshot: None,
                readiness: Err("Cancelled by user.".into()),
                network: providers.network_monitor().snapshot(),
                prepared_ms: started.elapsed().as_millis() as u64,
                captured_at: Instant::now(),
            },
            (snapshot, readiness, network) = async {
                tokio::join!(snap_fut, ready_fut, net_fut)
            } => PreparedContext {
                snapshot,
                readiness,
                network,
                prepared_ms: started.elapsed().as_millis() as u64,
                captured_at: Instant::now(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_uia::WindowInfo;

    #[test]
    fn reuses_fresh_snapshot_and_drops_stale_or_invalidated_ones() {
        let prep = SessionPreparer::new();
        assert!(prep.fresh_snapshot(Duration::from_millis(350)).is_none());

        let snap = UiSnapshot {
            window: WindowInfo {
                hwnd: 12,
                title: "Calculator".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        prep.store_snapshot(snap);
        assert_eq!(
            prep.fresh_snapshot(Duration::from_secs(2))
                .unwrap()
                .window
                .title,
            "Calculator"
        );
        prep.invalidate_snapshot();
        assert!(prep.fresh_snapshot(Duration::from_secs(2)).is_none());
    }
}
