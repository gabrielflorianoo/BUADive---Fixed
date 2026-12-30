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
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const SNAPSHOT_FRESH_MS: u64 = 350;
/// A screen read started while the user was finishing the phrase.
pub(crate) const SPEECH_SNAPSHOT_FRESH_MS: u64 = 700;
/// So long the last reading counts if the window still looks exactly the same. Reading a page
/// takes 0.3 s on an old computer, and comparing the picture a tenth of that.
const SAME_LOOKS: Duration = Duration::from_secs(8);
/// A browser shows a change first and tells about it a moment later. Only what was read this long
/// after the last change is sure to have it.
const CALM: Duration = Duration::from_millis(180);

/// How the window looked right before a reading.
struct Look {
    print: ScreenPrint,
    /// Which reading that was. The numbers of the elements belong to the newest one.
    reading: u64,
    /// Since when it looks like this, and when it was read.
    since: Instant,
    read: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trust {
    /// Read in any case.
    Nothing,
    /// The last reading will do if nothing changed since and it was made after things had calmed down.
    Calm,
    /// The last reading will do if nothing changed since.
    SameLooks,
}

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
    looks: Arc<Mutex<Option<Look>>>,
    /// Held while reading the screen, so a second reader waits for that result
    /// instead of walking the same window again.
    capture: Arc<tokio::sync::Mutex<()>>,
    /// Windows of browsers that were given time to begin telling about their page.
    woken: Arc<Mutex<HashSet<isize>>>,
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

    /// Returns a recent snapshot, one that still holds, joins one in progress, or captures a new one.
    #[track_caller]
    pub fn snapshot<'a>(&'a self, uia: &'a UiaEngine, max_age: Duration) -> impl Future<Output = Option<UiSnapshot>> + Send + 'a {
        self.get(uia, max_age, Trust::Calm, None, std::panic::Location::caller())
    }

    /// The same for something that a moment's delay in the list can't spoil.
    #[track_caller]
    pub fn glance<'a>(&'a self, uia: &'a UiaEngine) -> impl Future<Output = Option<UiSnapshot>> + Send + 'a {
        self.get(uia, Duration::ZERO, Trust::SameLooks, None, std::panic::Location::caller())
    }

    /// Reads now, whatever is known, for example while waiting for something to appear. `print`:
    /// how the window looks right now, if that is known already.
    #[track_caller]
    pub fn read<'a>(&'a self, uia: &'a UiaEngine, print: Option<ScreenPrint>) -> impl Future<Output = Option<UiSnapshot>> + Send + 'a {
        self.get(uia, Duration::ZERO, Trust::Nothing, print, std::panic::Location::caller())
    }

    async fn get(&self, uia: &UiaEngine, max_age: Duration, trust: Trust, print: Option<ScreenPrint>, from: &'static std::panic::Location<'static>) -> Option<UiSnapshot> {
        let recent = || (max_age > Duration::ZERO).then(|| self.fresh_snapshot(max_age)).flatten();
        if let Some(snap) = recent() {
            return Some(snap);
        }
        let print = print.or_else(|| buadive_cursor::foreground_window_rect().and_then(|w| ScreenPrint::capture(w.0)));
        let (since, holds) = self.compare(uia, print.as_ref(), trust == Trust::SameLooks);
        if holds.is_some_and(|calm| trust == Trust::SameLooks || trust == Trust::Calm && calm) {
            if let Some(mut snap) = self.fresh_snapshot(SAME_LOOKS) {
                // Something may have been opened behind it.
                if let Ok(windows) = uia.list_windows().await { snap.open_windows = windows; }
                return Some(snap);
            }
        }
        let _reading = self.capture.lock().await;
        if let Some(snap) = recent() {
            return Some(snap);
        }
        let read = Instant::now();
        let mut snap = uia.snapshot_for(90, from).await.ok()?;
        // A browser begins to tell about its pages only when it is asked for the first time, and
        // needs a moment for that. The frame of the window alone would look like an empty page.
        let silent = |s: &UiSnapshot| buadive_uia::is_browser_process(&s.window.process_name) && matches!(s.window.class_name.as_str(), "Chrome_WidgetWin_1" | "MozillaWindowClass")
            && s.window.rect.width() > 480 && s.window.rect.height() > 360 && !s.nodes.iter().any(|n| n.role == "doc");
        if silent(&snap) && self.woken.lock().insert(snap.window.hwnd) {
            for _ in 0..8 {
                tokio::time::sleep(Duration::from_millis(150)).await;
                let Ok(now) = uia.snapshot_for(90, from).await else { break };
                let there = now.window.hwnd != snap.window.hwnd || !silent(&now);
                snap = now;
                if there { break; }
            }
        }
        self.store_snapshot(snap.clone());
        *self.looks.lock() = print.filter(|p| p.hwnd == snap.window.hwnd).map(|print| Look { print, reading: uia.readings(), since, read });
        Some(snap)
    }

    /// How the window looked when it was read last.
    pub(crate) fn last_look(&self) -> Option<ScreenPrint> {
        self.looks.lock().as_ref().map(|l| l.print.clone())
    }

    /// How long the window in front has not changed, as far as the readings tell.
    pub(crate) fn calm(&self) -> Duration {
        let Some(now) = buadive_cursor::foreground_window_rect().and_then(|w| ScreenPrint::capture(w.0)) else { return Duration::ZERO };
        self.looks.lock().as_ref().filter(|then| then.print.is_same(&now, crate::eye::under_bar(&now), true)).map_or(Duration::ZERO, |then| then.since.elapsed())
    }

    /// Since when the window looks as it does in `now`, and whether the last reading is still about
    /// that: `Some(true)` if it was made when everything had calmed down.
    fn compare(&self, uia: &UiaEngine, now: Option<&ScreenPrint>, caret: bool) -> (Instant, Option<bool>) {
        let looks = self.looks.lock();
        let Some((then, now)) = looks.as_ref().zip(now).filter(|(then, now)| then.print.is_same(now, crate::eye::under_bar(now), caret)) else { return (Instant::now(), None) };
        let same_page = self.cached_snapshot.lock().as_ref().is_some_and(|(_, s)| s.window.hwnd == now.hwnd && buadive_cursor::window_title(now.hwnd) == s.window.title);
        let holds = same_page && then.reading == uia.readings();
        (then.since, holds.then(|| then.read.duration_since(then.since) >= CALM))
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
