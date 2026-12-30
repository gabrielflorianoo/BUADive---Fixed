pub mod aim;
pub mod chromium;
pub mod engine;
pub mod types;
pub mod view;
pub mod watcher;

pub use engine::{is_browser_process, is_self_window, score_browser_tab_match, Aim, PageItem, UiaActionResult, UiaEngine};
pub use types::{BrowserTab, Rect, UiAction, UiNode, UiSnapshot, WindowInfo};
pub use watcher::{UiaChangeSignal, UiaEventWatcher};
