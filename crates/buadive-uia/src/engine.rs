use crate::aim::{follow, places};
use crate::chromium::wake_chromium_accessibility;
use crate::types::{BrowserTab, Rect, UiAction, UiNode, UiSnapshot, WindowInfo};
use anyhow::{anyhow, Context, Result};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;
use windows::core::{BSTR, Interface, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded, IUIAutomation, IUIAutomation2,
    IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
    IUIAutomationInvokePattern, IUIAutomationLegacyIAccessiblePattern, IUIAutomationScrollPattern,
    UIA_E_TIMEOUT, IUIAutomationScrollItemPattern, IUIAutomationSelectionItemPattern, IUIAutomationTextPattern, IUIAutomationTogglePattern, IUIAutomationValuePattern,
    ScrollAmount_LargeDecrement, ScrollAmount_LargeIncrement, ScrollAmount_NoAmount,
    ToggleState_On, TreeScope_Children, TreeScope_Element, TreeScope_Subtree,
    UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_DataItemControlTypeId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId, UIA_ExpandCollapsePatternId,
    UIA_GroupControlTypeId, UIA_HasKeyboardFocusPropertyId, UIA_HyperlinkControlTypeId,
    UIA_ImageControlTypeId, UIA_InvokePatternId, UIA_IsEnabledPropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsControlElementPropertyId, UIA_IsOffscreenPropertyId, UIA_IsScrollPatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId, UIA_IsTogglePatternAvailablePropertyId,
    UIA_FrameworkIdPropertyId, UIA_IsPasswordPropertyId, UIA_IsValuePatternAvailablePropertyId, UIA_LegacyIAccessiblePatternId, UIA_ListControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuBarControlTypeId, UIA_MenuControlTypeId,
    UIA_MenuItemControlTypeId, UIA_NamePropertyId, UIA_PaneControlTypeId,
    UIA_RadioButtonControlTypeId, UIA_ScrollPatternId, UIA_SelectionItemIsSelectedPropertyId,
    UIA_SelectionItemPatternId, UIA_SliderControlTypeId, UIA_SplitButtonControlTypeId,
    UIA_ScrollItemPatternId, UIA_TabControlTypeId, UIA_TabItemControlTypeId, UIA_TextControlTypeId, UIA_TextPatternId, UIA_TogglePatternId,
    UIA_ToggleToggleStatePropertyId, UIA_ToolBarControlTypeId, UIA_TreeControlTypeId,
    UIA_TreeItemControlTypeId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
    UIA_WindowControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, IsZoomed, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_GETTEXT,
};

#[derive(Debug, Clone)]
pub struct UiaActionResult {
    pub used_pattern: bool,
    pub message: String,
    pub center: Option<(i32, i32)>,
}

/// One text of a page, and where it leads if it is a link.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageItem {
    pub text: String,
    pub link: Option<String>,
}

enum UiaCommand {
    ReadTextRows {
        element_id: String,
        reply: oneshot::Sender<Result<Vec<String>>>,
    },
    QueryFocused {
        reply: oneshot::Sender<Result<Option<UiNode>>>,
    },
    PageItems {
        hwnd: isize,
        reply: oneshot::Sender<Result<Vec<PageItem>>>,
    },
    PageJump {
        hwnd: isize,
        text: String,
        nth: usize,
        reply: oneshot::Sender<Result<Rect>>,
    },
    FocusedText {
        reply: oneshot::Sender<Result<Option<String>>>,
    },
    QueryControls {
        hwnd: isize,
        roles: Vec<String>,
        name_hint: Option<String>,
        limit: usize,
        reply: oneshot::Sender<Result<Vec<UiNode>>>,
    },
    QueryRegion {
        hwnd: isize,
        region: Rect,
        limit: usize,
        reply: oneshot::Sender<Result<Vec<UiNode>>>,
    },
    ExpandSubtree {
        element_id: String,
        limit: usize,
        reply: oneshot::Sender<Result<Vec<UiNode>>>,
    },
    SnapshotForeground {
        observe_only: bool,
        max_nodes: usize,
        reply: oneshot::Sender<Result<UiSnapshot>>,
    },
    SnapshotWindow {
        hwnd: isize,
        max_nodes: usize,
        reply: oneshot::Sender<Result<UiSnapshot>>,
    },
    ListWindows {
        reply: oneshot::Sender<Result<Vec<WindowInfo>>>,
    },
    ListBrowserTabs {
        hwnd: isize,
        reply: oneshot::Sender<Result<Vec<BrowserTab>>>,
    },
    ActivateBrowserTab {
        hwnd: isize,
        queries: Vec<String>,
        reply: oneshot::Sender<Result<Option<BrowserTab>>>,
    },
    Invoke {
        element_id: String,
        reply: oneshot::Sender<Result<UiaActionResult>>,
    },
    Aim {
        node: Box<UiNode>,
        inside: Vec<Rect>,
        by_place: bool,
        reply: oneshot::Sender<Result<Aim>>,
    },
    At {
        x: i32,
        y: i32,
        reply: oneshot::Sender<Result<Option<(String, String)>>>,
    },
    SetValue {
        element_id: String,
        value: String,
        reply: oneshot::Sender<Result<UiaActionResult>>,
    },
    Toggle {
        element_id: String,
        reply: oneshot::Sender<Result<UiaActionResult>>,
    },
    Select {
        element_id: String,
        reply: oneshot::Sender<Result<UiaActionResult>>,
    },
    Expand {
        element_id: String,
        expand: bool,
        reply: oneshot::Sender<Result<UiaActionResult>>,
    },
    Focus {
        element_id: String,
        reply: oneshot::Sender<Result<UiaActionResult>>,
    },
    Scroll {
        element_id: String,
        direction: String,
        reply: oneshot::Sender<Result<UiaActionResult>>,
    },
}

/// Where an element of the list is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aim {
    /// `id` is its number in the latest snapshot. Clicking `point` reaches it and nothing on it.
    Ready { id: String, point: (i32, i32), rect: Rect },
    /// Something else is over every part of it.
    Covered { id: String, by: String },
    /// It is not on the screen any more.
    Gone,
    /// The latest snapshot does not have it, so nothing is known.
    Unknown,
}

/// Thread-safe handle to a dedicated COM MTA Windows UI Automation worker.
#[derive(Clone)]
pub struct UiaEngine {
    tx: mpsc::Sender<UiaCommand>,
    /// How often the numbers "e1", "e2" were given out anew.
    readings: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Who wanted each reading, and how long it took in milliseconds.
    #[allow(clippy::type_complexity)]
    spent: std::sync::Arc<parking_lot::Mutex<Vec<(&'static str, u32, u64)>>>,
    alone: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl UiaEngine {
    pub fn start() -> Result<Self> {
        let (tx, rx) = mpsc::channel::<UiaCommand>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();

        std::thread::Builder::new()
            .name("buadive-uia-worker".into())
            .spawn(move || {
                before_others();
                unsafe {
                    let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                    if hr.is_err() {
                        let _ = ready_tx.send(Err(anyhow!("CoInitializeEx failed: {:?}", hr)));
                        return;
                    }
                }

                let init_res = (|| -> Result<(IUIAutomation, IUIAutomationCacheRequest, Few)> {
                    let automation: IUIAutomation = unsafe {
                        CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                            .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
                            .context("CoCreateInstance(CUIAutomation) failed")?
                    };
                    // A program that does not answer held up everything for up to 20 seconds, also
                    // the readings of the windows after it.
                    if let Ok(patient) = automation.cast::<IUIAutomation2>() {
                        unsafe {
                            let _ = patient.SetConnectionTimeout(1_000);
                            let _ = patient.SetTransactionTimeout(3_000);
                        }
                    }
                    let cache_req = build_cache_request(&automation)?;
                    let few = Few::new(&automation)?;
                    Ok((automation, cache_req, few))
                })();

                let (automation, cache_req, few) = match init_res {
                    Ok(v) => {
                        let _ = ready_tx.send(Ok(()));
                        v
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        unsafe { CoUninitialize() };
                        return;
                    }
                };

                let mut element_cache: HashMap<String, (IUIAutomationElement, Rect)> = HashMap::new();
                let mut woken_hwnds: HashSet<isize> = HashSet::new();

                // When the places in the cache were read last.
                let mut read_at = Instant::now();

                while let Ok(cmd) = rx.recv() {
                    let reads = matches!(cmd, UiaCommand::QueryFocused { .. } | UiaCommand::QueryControls { .. } | UiaCommand::QueryRegion { .. }
                        | UiaCommand::ExpandSubtree { .. } | UiaCommand::SnapshotForeground { .. } | UiaCommand::SnapshotWindow { .. });
                    match cmd {
                        UiaCommand::ReadTextRows { element_id, reply } => {
                            let result = (|| -> Result<Vec<String>> {
                                let (root, _) = element_cache.get(&element_id)
                                    .ok_or_else(|| anyhow!("Text container is no longer available"))?;
                                unsafe {
                                    let cond = automation.CreatePropertyCondition(
                                        UIA_ControlTypePropertyId,
                                        &windows::core::VARIANT::from(UIA_TextControlTypeId.0),
                                    )?;
                                    let rows = root.FindAllBuildCache(TreeScope_Subtree, &cond, &cache_req)?;
                                    let mut names = Vec::new();
                                    for i in 0..rows.Length()?.min(640) {
                                        let name = rows.GetElement(i)?.CachedName()?.to_string();
                                        if !name.is_empty() && name.len() <= 96 {
                                            names.push(name);
                                        }
                                    }
                                    Ok(names)
                                }
                            })();
                            let _ = reply.send(result);
                        }
                        UiaCommand::PageJump { hwnd, text, nth, reply } => {
                            let _ = reply.send(page_jump(&automation, HWND(hwnd as *mut core::ffi::c_void), &text, nth));
                        }
                        UiaCommand::PageItems { hwnd, reply } => {
                            let _ = reply.send(page_items(&automation, HWND(hwnd as *mut core::ffi::c_void)));
                        }
                        UiaCommand::FocusedText { reply } => {
                            let _ = reply.send(Ok(focused_text(&automation, &few)));
                        }
                        UiaCommand::QueryFocused { reply } => {
                            let res = query_focused_element(&automation, &cache_req, &mut element_cache);
                            let _ = reply.send(res);
                        }
                        UiaCommand::QueryControls {
                            hwnd,
                            roles,
                            name_hint,
                            limit,
                            reply,
                        } => {
                            let h = if hwnd == 0 {
                                unsafe { GetForegroundWindow() }
                            } else {
                                HWND(hwnd as *mut core::ffi::c_void)
                            };
                            let res = query_controls_targeted(
                                &automation,
                                &cache_req,
                                h,
                                &roles,
                                name_hint.as_deref(),
                                limit,
                                &mut element_cache,
                            );
                            let _ = reply.send(res);
                        }
                        UiaCommand::QueryRegion {
                            hwnd,
                            region,
                            limit,
                            reply,
                        } => {
                            let h = if hwnd == 0 {
                                unsafe { GetForegroundWindow() }
                            } else {
                                HWND(hwnd as *mut core::ffi::c_void)
                            };
                            let res = query_region_elements(
                                &automation,
                                &cache_req,
                                h,
                                region,
                                limit,
                                &mut element_cache,
                            );
                            let _ = reply.send(res);
                        }
                        UiaCommand::ExpandSubtree {
                            element_id,
                            limit,
                            reply,
                        } => {
                            let res = expand_element_subtree(
                                &automation,
                                &cache_req,
                                &element_id,
                                limit,
                                &mut element_cache,
                            );
                            let _ = reply.send(res);
                        }
                        UiaCommand::SnapshotForeground { observe_only, max_nodes, reply } => {
                            let hwnd = unsafe { GetForegroundWindow() };
                            let mut scratch = HashMap::new();
                            let res = capture_window_snapshot(
                                &automation,
                                &cache_req,
                                hwnd,
                                max_nodes,
                                if observe_only { &mut scratch } else { &mut element_cache },
                                &mut woken_hwnds,
                            );
                            let _ = reply.send(res);
                        }
                        UiaCommand::SnapshotWindow {
                            hwnd,
                            max_nodes,
                            reply,
                        } => {
                            let h = HWND(hwnd as *mut core::ffi::c_void);
                            let res = capture_window_snapshot(
                                &automation,
                                &cache_req,
                                h,
                                max_nodes,
                                &mut element_cache,
                                &mut woken_hwnds,
                            );
                            let _ = reply.send(res);
                        }
                        UiaCommand::ListWindows { reply } => {
                            let _ = reply.send(Ok(enumerate_visible_windows()));
                        }
                        UiaCommand::ListBrowserTabs { hwnd, reply } => {
                            let h = HWND(hwnd as *mut core::ffi::c_void);
                            let win = window_info_from_hwnd(h, false);
                            let res = collect_browser_tab_elements(
                                &automation,
                                &cache_req,
                                h,
                                &win.process_name,
                            )
                            .map(|items| items.into_iter().map(|(tab, _, _)| tab).collect());
                            let _ = reply.send(res);
                        }
                        UiaCommand::ActivateBrowserTab {
                            hwnd,
                            queries,
                            reply,
                        } => {
                            let h = HWND(hwnd as *mut core::ffi::c_void);
                            let win = window_info_from_hwnd(h, false);
                            let res = activate_browser_tab_for_hwnd(
                                &automation,
                                &cache_req,
                                h,
                                &win.process_name,
                                &queries,
                            );
                            let _ = reply.send(res);
                        }
                        UiaCommand::Invoke { element_id, reply } => {
                            let res = exec_invoke(&element_cache, &element_id);
                            let _ = reply.send(res);
                        }
                        UiaCommand::SetValue {
                            element_id,
                            value,
                            reply,
                        } => {
                            let res = exec_set_value(&element_cache, &element_id, &value);
                            let _ = reply.send(res);
                        }
                        UiaCommand::Aim { node, inside, by_place, reply } => {
                            let _ = reply.send(Ok(exec_aim(&automation, &few, &element_cache, &node, &inside, by_place && read_at.elapsed() < STILL_THERE)));
                        }
                        UiaCommand::At { x, y, reply } => {
                            let _ = reply.send(Ok(exec_at(&automation, &few, x, y)));
                        }
                        UiaCommand::Toggle { element_id, reply } => {
                            let res = exec_toggle(&element_cache, &element_id);
                            let _ = reply.send(res);
                        }
                        UiaCommand::Select { element_id, reply } => {
                            let res = exec_select(&element_cache, &element_id);
                            let _ = reply.send(res);
                        }
                        UiaCommand::Expand {
                            element_id,
                            expand,
                            reply,
                        } => {
                            let res = exec_expand(&element_cache, &element_id, expand);
                            let _ = reply.send(res);
                        }
                        UiaCommand::Focus { element_id, reply } => {
                            let res = exec_focus(&element_cache, &element_id);
                            let _ = reply.send(res);
                        }
                        UiaCommand::Scroll {
                            element_id,
                            direction,
                            reply,
                        } => {
                            let res = exec_scroll(&element_cache, &element_id, &direction);
                            let _ = reply.send(res);
                        }
                    }
                    if reads { read_at = Instant::now(); }
                }

                // All of these have to go before COM does.
                drop(element_cache);
                drop((cache_req, few));
                drop(automation);
                unsafe { CoUninitialize() };
            })?;

        ready_rx
            .recv()
            .map_err(|_| anyhow!("UIA worker failed during startup"))??;

        Ok(Self { tx, readings: Default::default(), spent: Default::default(), alone: Default::default() })
    }

    async fn await_reply<T>(
        rx: oneshot::Receiver<Result<T>>,
        op: &str,
        limit: Duration,
    ) -> Result<T> {
        match tokio::time::timeout(limit, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(anyhow!("UIA {op} cancelled")),
            Err(_) => Err(anyhow!("UIA {op} timed out after {}ms", limit.as_millis())),
        }
    }

    /// Read short text rows including scrolled history without exposing offscreen click targets.
    pub async fn read_text_rows(&self, element_id: String) -> Result<Vec<String>> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(UiaCommand::ReadTextRows { element_id, reply })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "read_text_rows", Duration::from_millis(2500)).await
    }

    /// Instant O(1) query for the currently keyboard-focused control across Windows.
    pub async fn query_focused(&self) -> Result<Option<UiNode>> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::QueryFocused { reply })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "query_focused", Duration::from_millis(1200)).await
    }

    /// All the text of the page in a browser window, in its order, also what is not on the screen.
    pub async fn page_text(&self, hwnd: isize) -> Result<Vec<String>> {
        Ok(self.page_items(hwnd).await?.into_iter().map(|i| i.text).collect())
    }

    /// Like [`Self::page_text`], with the address behind every link.
    pub async fn page_items(&self, hwnd: isize) -> Result<Vec<PageItem>> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(UiaCommand::PageItems { hwnd, reply }).map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "page_items", Duration::from_millis(5000)).await
    }

    /// Brings one text of the page into view, however far down it is, and tells where it is then.
    /// `text` is one of [`Self::page_text`], and `nth` which one of those that are the same.
    pub async fn page_jump(&self, hwnd: isize, text: &str, nth: usize) -> Result<Rect> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(UiaCommand::PageJump { hwnd, text: text.to_owned(), nth, reply }).map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "page_jump", Duration::from_millis(3000)).await
    }

    /// All the text in the field that has the focus. `None` when it doesn't tell, as games and
    /// canvas programs do, and for passwords.
    pub async fn focused_text(&self) -> Option<String> {
        let (reply, rx) = oneshot::channel();
        self.tx.send(UiaCommand::FocusedText { reply }).ok()?;
        Self::await_reply(rx, "focused_text", Duration::from_millis(400)).await.ok().flatten()
    }

    /// Targeted native C++ UIA role query (e.g. `["edit", "combo", "btn"]` + optional name hint).
    /// Finds message composers, dialogs, and primary buttons even when a huge list sidebar
    /// exceeds the default snapshot budget.
    pub async fn query_controls(
        &self,
        hwnd: isize,
        roles: Vec<String>,
        name_hint: Option<String>,
        limit: usize,
    ) -> Result<Vec<UiNode>> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::QueryControls {
                hwnd,
                roles,
                name_hint,
                limit,
                reply,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "query_controls", Duration::from_millis(2500)).await
    }

    /// Spatial UIA query returning visible controls intersecting `region`, sorted smallest-area
    /// first so Dive Lens resolves the exact button/control under a user's circle or point.
    pub async fn query_region(
        &self,
        hwnd: isize,
        region: Rect,
        limit: usize,
    ) -> Result<Vec<UiNode>> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::QueryRegion {
                hwnd,
                region,
                limit,
                reply,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "query_region", Duration::from_millis(2500)).await
    }

    /// Expands direct/descendant controls under an ambiguous element before falling back to a screenshot.
    pub async fn expand_subtree(&self, element_id: &str, limit: usize) -> Result<Vec<UiNode>> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::ExpandSubtree {
                element_id: element_id.to_string(),
                limit,
                reply,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "expand_subtree", Duration::from_millis(2000)).await
    }

    #[track_caller]
    pub fn snapshot_foreground(&self, max_nodes: usize) -> impl Future<Output = Result<UiSnapshot>> + Send + '_ {
        self.snapshot_for(max_nodes, std::panic::Location::caller())
    }

    /// `from`: the place in the code that wants it, for the log.
    pub async fn snapshot_for(&self, max_nodes: usize, from: &'static std::panic::Location<'static>) -> Result<UiSnapshot> {
        let begun = Instant::now();
        let read = self.capture_foreground(max_nodes, false).await;
        self.spent.lock().push((from.file().rsplit(['/', '\\']).next().unwrap_or(""), from.line(), begun.elapsed().as_millis() as u64));
        read
    }

    // Watcher snapshots must never replace the agent's ID -> element bindings.
    pub(crate) async fn capture_foreground(&self, max_nodes: usize, observe_only: bool) -> Result<UiSnapshot> {
        if !observe_only { self.readings.fetch_add(1, std::sync::atomic::Ordering::SeqCst); }
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::SnapshotForeground {
                observe_only,
                max_nodes,
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "snapshot_foreground", Duration::from_millis(4500)).await
    }

    /// What the readings since the last call of this took, with the place in the code that wanted
    /// each: "3 readings, 310 ms (harness 740: 110, ...)".
    pub fn effort(&self) -> String {
        let all = std::mem::take(&mut *self.spent.lock());
        let each: Vec<String> = all.iter().map(|(file, line, ms)| format!("{} {line}: {ms}", file.trim_end_matches(".rs"))).collect();
        format!("{} readings of the screen, {} ms ({})", all.len(), all.iter().map(|a| a.2).sum::<u64>(), each.join(", "))
    }

    /// Every program is read through one thread, so a reading by the watcher holds up the agent's
    /// own. While the agent looks for itself, the watcher only tells that something moved.
    pub fn read_alone(&self, alone: bool) {
        self.alone.store(alone, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn is_read_alone(&self) -> bool {
        self.alone.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The numbers of the elements in a list are only good until the next one is read.
    pub fn readings(&self) -> u64 {
        self.readings.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub async fn snapshot_window(&self, hwnd: isize, max_nodes: usize) -> Result<UiSnapshot> {
        self.readings.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::SnapshotWindow {
                hwnd,
                max_nodes,
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "snapshot_window", Duration::from_millis(4500)).await
    }

    pub async fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::ListWindows { reply: tx })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "list_windows", Duration::from_millis(3000)).await
    }

    pub async fn list_browser_tabs(&self, hwnd: isize) -> Result<Vec<BrowserTab>> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::ListBrowserTabs { hwnd, reply: tx })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "list_browser_tabs", Duration::from_millis(2500)).await
    }

    pub async fn activate_browser_tab(
        &self,
        hwnd: isize,
        queries: Vec<String>,
    ) -> Result<Option<BrowserTab>> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::ActivateBrowserTab {
                hwnd,
                queries,
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "activate_browser_tab", Duration::from_millis(2500)).await
    }

    pub async fn invoke(&self, element_id: &str) -> Result<UiaActionResult> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::Invoke {
                element_id: element_id.to_string(),
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "invoke", Duration::from_millis(2500)).await
    }

    /// Looks up where `node` is right now, waits until it holds still and picks a place on it that
    /// no other control, listed or not, takes for itself. `inside`: listed controls on top of it.
    pub async fn aim(&self, node: &UiNode, inside: Vec<Rect>) -> Result<Aim> {
        self.aim_for(node, inside, true).await
    }

    /// `by_place` is false for a button that its program presses itself. Then a movement that is
    /// about to start doesn't matter, so one that is where the list has it is not waited for.
    pub async fn aim_for(&self, node: &UiNode, inside: Vec<Rect>, by_place: bool) -> Result<Aim> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::Aim { node: Box::new(node.clone()), inside, by_place, reply })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "aim", Duration::from_millis(3500)).await
    }

    /// Role and name of the control that a click at this place would reach.
    pub async fn control_at(&self, x: i32, y: i32) -> Result<Option<(String, String)>> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::At { x, y, reply })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "control_at", Duration::from_millis(1500)).await
    }

    pub async fn set_value(&self, element_id: &str, value: &str) -> Result<UiaActionResult> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::SetValue {
                element_id: element_id.to_string(),
                value: value.to_string(),
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "set_value", Duration::from_millis(2500)).await
    }

    pub async fn toggle(&self, element_id: &str) -> Result<UiaActionResult> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::Toggle {
                element_id: element_id.to_string(),
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "toggle", Duration::from_millis(2500)).await
    }

    pub async fn select(&self, element_id: &str) -> Result<UiaActionResult> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::Select {
                element_id: element_id.to_string(),
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "select", Duration::from_millis(2500)).await
    }

    pub async fn expand(&self, element_id: &str, expand: bool) -> Result<UiaActionResult> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::Expand {
                element_id: element_id.to_string(),
                expand,
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "expand", Duration::from_millis(2500)).await
    }

    pub async fn focus(&self, element_id: &str) -> Result<UiaActionResult> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::Focus {
                element_id: element_id.to_string(),
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "focus", Duration::from_millis(2500)).await
    }

    pub async fn scroll(&self, element_id: &str, direction: &str) -> Result<UiaActionResult> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(UiaCommand::Scroll {
                element_id: element_id.to_string(),
                direction: direction.to_string(),
                reply: tx,
            })
            .map_err(|_| anyhow!("UIA worker disconnected"))?;
        Self::await_reply(rx, "scroll", Duration::from_millis(2500)).await
    }
}

fn build_cache_request(automation: &IUIAutomation) -> Result<IUIAutomationCacheRequest> {
    unsafe {
        let req = automation.CreateCacheRequest()?;
        req.SetTreeScope(TreeScope_Element)?;
        for prop in [
            UIA_NamePropertyId,
            UIA_ControlTypePropertyId,
            UIA_AutomationIdPropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_HasKeyboardFocusPropertyId,
            UIA_ValueValuePropertyId,
            UIA_ToggleToggleStatePropertyId,
            UIA_SelectionItemIsSelectedPropertyId,
            UIA_ExpandCollapseExpandCollapseStatePropertyId,
            UIA_IsInvokePatternAvailablePropertyId,
            UIA_IsValuePatternAvailablePropertyId,
            UIA_IsTogglePatternAvailablePropertyId,
            UIA_IsSelectionItemPatternAvailablePropertyId,
            UIA_IsExpandCollapsePatternAvailablePropertyId,
            UIA_IsScrollPatternAvailablePropertyId,
        ] {
            let _ = req.AddProperty(prop);
        }
        Ok(req)
    }
}

/// This thread does little work and mostly waits for another program. When its answer is there on a
/// busy computer, it should not wait in line behind whatever keeps the computer busy.
fn before_others() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
}

/// The few facts that a click and a look at a field need, each set read in one answer. Every
/// question to another program waits until that one gets its turn on the processor, and on a busy
/// computer twenty questions for one click took a third of a second.
struct Few {
    place: IUIAutomationCacheRequest,
    field: IUIAutomationCacheRequest,
}

impl Few {
    fn new(automation: &IUIAutomation) -> Result<Self> {
        let of = |props: &[windows::Win32::UI::Accessibility::UIA_PROPERTY_ID]| -> Result<IUIAutomationCacheRequest> {
            unsafe {
                let req = automation.CreateCacheRequest()?;
                req.SetTreeScope(TreeScope_Element)?;
                for prop in props { req.AddProperty(*prop)?; }
                Ok(req)
            }
        };
        Ok(Self {
            place: of(&[UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId, UIA_IsOffscreenPropertyId])?,
            field: of(&[UIA_IsPasswordPropertyId, UIA_ControlTypePropertyId, UIA_FrameworkIdPropertyId, UIA_ValueValuePropertyId, UIA_IsValuePatternAvailablePropertyId])?,
        })
    }
}

/// Whoever asks for a whole screen gets all that can be seen of it. The elements are read from the
/// program at once anyway, and [`crate::view`] chooses what the model reads.
const WHOLE_SCREEN: usize = 60;
const EVERYTHING: usize = 640;
/// Links and list rows that are listed beyond the cap asked for.
const EXTRA_ROWS: usize = 30;
/// Largest side of an unnamed item that takes the name of its text.
const ICON: i32 = 100;

fn capture_window_snapshot(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    hwnd: HWND,
    max_nodes: usize,
    element_cache: &mut HashMap<String, (IUIAutomationElement, Rect)>,
    woken_hwnds: &mut HashSet<isize>,
) -> Result<UiSnapshot> {
    let start = Instant::now();
    let whole = max_nodes >= WHOLE_SCREEN;
    let max_nodes = if whole { EVERYTHING } else { max_nodes };
    let open_windows = enumerate_visible_windows();
    let win_info = window_info_from_hwnd(hwnd, true);

    if hwnd.0.is_null() {
        return Ok(UiSnapshot {
            window: win_info,
            open_windows,
            browser_tabs: Vec::new(),
            nodes: Vec::new(),
            captured_ms: start.elapsed().as_millis() as u64,
            is_sparse: true,
        });
    }

    // 0-UIA OpenGL/Vulkan/DirectX 3D viewport apps (Blender, Unity, Godot, Unreal) have no useful
    // UIA subtree and can block `FindAllBuildCache` for 4500ms+ while rendering — return instantly (~2ms)!
    if is_zero_uia_gpu_process(&win_info.process_name) {
        return Ok(UiSnapshot {
            window: win_info,
            open_windows,
            browser_tabs: Vec::new(),
            nodes: Vec::new(),
            captured_ms: start.elapsed().as_millis() as u64,
            is_sparse: true,
        });
    }

    // Wake Chromium / Electron / WebView2 renderer accessibility ONCE per HWND (saves round-trips!)
    let hwnd_key = hwnd.0 as isize;
    if woken_hwnds.insert(hwnd_key) {
        wake_chromium_accessibility(hwnd, &win_info.class_name, &win_info.process_name);
        if woken_hwnds.len() > 64 {
            woken_hwnds.clear();
            woken_hwnds.insert(hwnd_key);
        }
    }

    let root = unsafe {
        automation
            .ElementFromHandleBuildCache(hwnd, cache_req)
            .or_else(|_| automation.ElementFromHandle(hwnd))
            .context("ElementFromHandle failed")?
    };

    // Filter out offscreen elements in native C++ UIA BEFORE marshaling properties across COM!
    let cond = unsafe {
        automation
            .CreatePropertyCondition(
                UIA_IsOffscreenPropertyId,
                &windows::core::VARIANT::from(false),
            )
            .or_else(|_| automation.CreateTrueCondition())?
    };
    // Web pages are mostly unnamed boxes that `extract_node` drops anyway. Leaving them out here
    // saves copying about twenty properties of each one from the browser.
    let named = unsafe { without_unnamed_boxes(automation, &cond) };
    // If the program does not answer, it will not do so for a longer question either.
    let silent = |e: &windows::core::Error| e.code().0 as u32 == UIA_E_TIMEOUT;
    let all_elements = unsafe { read_at_once(automation, hwnd, &cond, cache_req) }
        .or_else(|e| if silent(&e) { Err(e) } else { named.and_then(|cond| unsafe { one_by_one(&root, &cond, cache_req) }) })
        .or_else(|e| if silent(&e) { Err(e) } else { unsafe { one_by_one(&root, &cond, cache_req) } });
    if let Err(e) = &all_elements {
        if silent(e) { tracing::warn!("\"{}\" does not answer to UI Automation", win_info.title); }
    }

    let mut nodes: Vec<UiNode> = Vec::new();
    element_cache.clear();

    let mut idx = 1usize;
    let mut hit_scan_cap = false;

    let mut tabs_seen: Vec<BrowserTab> = Vec::new();
    if let Ok(all) = all_elements {
        hit_scan_cap = all.len() >= SCANNED;
        if is_browser_process(&win_info.process_name) {
            tabs_seen = all.iter().filter(|(_, in_page)| *in_page == Some(false)).filter_map(|(e, _)| tab_of(e, &win_info)).collect();
        }
        let mut item_count = 0usize;
        let mut repeated_btn_names: HashMap<String, usize> = HashMap::new();
        let mut repeated_text_names: HashMap<(String, (i32, i32)), usize> = HashMap::new();
        let max_list_items = (max_nodes / 5).max(12);
        let reserve_for_compose = (max_nodes / 5).clamp(12, 18);
        let reserve_for_controls = (max_nodes / 4).min(24);
        let general_cap = max_nodes.saturating_sub(reserve_for_controls + reserve_for_compose);
        let control_cap = max_nodes.saturating_sub(reserve_for_compose);
        let mut extra_rows = 0usize;
        // An icon that waits for the text inside it to give it a name.
        let mut unnamed: Option<(UiNode, IUIAutomationElement, Rect)> = None;

        for (elem, _) in all {
            if nodes.len() >= max_nodes + EXTRA_ROWS {
                break;
            }
            if let Some((mut node, mut rect)) = extract_node(&elem, idx, &win_info.rect) {
                // Icons in a rail, such as Discord's servers, have no name of their own, only a
                // hidden text inside. Without this they were missing from the list.
                let mut elem = elem;
                if node.role == "item" && node.name.is_empty() && !node.has_focus && rect.width() <= ICON && rect.height() <= ICON {
                    unnamed = Some((node, elem, rect));
                    continue;
                }
                let mut named_by_text = false;
                if let Some((mut item, item_elem, item_rect)) = unnamed.take() {
                    let inside = rect.left < item_rect.right && rect.right > item_rect.left && rect.top < item_rect.bottom && rect.bottom > item_rect.top;
                    if inside && node.role == "text" && !node.name.is_empty() {
                        item.id = node.id;
                        item.name = node.name;
                        (node, elem, rect, named_by_text) = (item, item_elem, item_rect, true);
                    } else if inside {
                        unnamed = Some((item, item_elem, item_rect));
                    }
                }
                let is_compose_or_primary = node.has_focus
                    || matches!(node.role.as_str(), "edit" | "combo" | "doc")
                    || (node.role == "btn" && is_primary_action_name(&node.name));
                let is_high_priority = is_compose_or_primary
                    || matches!(node.role.as_str(), "btn" | "chk" | "rad" | "slider");

                // Past the general cap, links and rows of a list get room of their own. A browser's
                // own buttons fill the cap alone, and the chats of a sidebar were left out.
                let counted = nodes.len() - extra_rows;
                let spare_row = !is_high_priority && counted >= general_cap && extra_rows < EXTRA_ROWS
                    && matches!(node.role.as_str(), "link" | "item" | "tab" | "menu") && !node.name.is_empty();

                // Reserve the final slots strictly for focused/compose/Send/Submit controls so a huge
                // sidebar or conversation history NEVER crowds out the bottom input bar or Send button!
                if !spare_row && (counted >= max_nodes
                    || counted >= control_cap && !is_compose_or_primary
                    || counted >= general_cap && !is_high_priority)
                {
                    continue;
                }

                // Drop completely unnamed non-focused chrome buttons (e.g. YouTube `btn ""`) unless
                // they carry an automation_id or value!
                if node.role == "btn"
                    && !node.has_focus
                    && node.name.is_empty()
                    && node.automation_id.is_empty()
                    && node.value.is_none()
                {
                    continue;
                }

                // Deduplicate co-located duplicate web links/buttons/tabs at the exact same pixel
                // (e.g. YouTube renders every sidebar link twice at the identical `(x, y)`!).
                if matches!(node.role.as_str(), "link" | "btn" | "tab" | "menu")
                    && !node.has_focus
                    && !node.name.is_empty()
                {
                    let (cx, cy) = rect.center();
                    let is_colocated_dup = nodes.iter().rev().take(8).any(|prev| {
                        prev.role == node.role
                            && prev.name == node.name
                            && (prev.rect.center().0 - cx).abs() <= 8
                            && (prev.rect.center().1 - cy).abs() <= 8
                    });
                    if is_colocated_dup {
                        continue;
                    }
                }

                // Cap repetitive identical chrome buttons ("Snooze thread" x 7, "Settle thread" x 7,
                // "Action menu" x 8, "Not starred" x 10) so they never exhaust the UIA node budget!
                if node.role == "btn" && !node.has_focus && !node.name.is_empty() && !is_primary_action_name(&node.name) {
                    let count = repeated_btn_names.entry(node.name.clone()).or_insert(0);
                    *count += 1;
                    if *count > if whole { 40 } else { 2 } {
                        continue;
                    }
                }

                // Cap repetitive list/grid `item` rows so sidebars leave room for the active conversation/page
                if node.role == "item" && !node.has_focus && !named_by_text {
                    if node.name.is_empty() || item_count >= max_list_items {
                        continue;
                    }
                    // Deduplicate WhatsApp/Web stacked duplicate items sharing the same name within 28px
                    let (cx, cy) = rect.center();
                    let is_dup_item = nodes.iter().rev().take(6).any(|prev| {
                        let (px, py) = prev.center();
                        prev.role == "item"
                            && (prev.name == node.name || prev.name.starts_with(&node.name))
                            && (cx - px).abs() < 80
                            && (cy - py).abs() < 32
                    });
                    if is_dup_item {
                        continue;
                    }
                    item_count += 1;
                }

                // Cap repetitive identical static `text` nodes (e.g. Chess.com's 45 stacked SVG
                // "1.00" nodes at the same coordinate) so they never starve the UIA node budget!
                if node.role == "text" && !node.name.is_empty() && !node.has_focus {
                    let count = repeated_text_names.entry((node.name.clone(), rect.center())).or_insert(0);
                    *count += 1;
                    if *count > 2 {
                        continue;
                    }
                    if let Some(prev) = nodes.last() {
                        if prev.is_interactive() && prev.name == node.name {
                            continue;
                        }
                    }
                }
                element_cache.insert(node.id.clone(), (elem, rect));
                nodes.push(node);
                idx += 1;
                extra_rows += usize::from(spare_row);
            }
        }
    }

    // DIVE2 §Desktop: Guarantee focused control AND composer/editor inputs are NEVER starved out
    // by a giant chat sidebar or list hitting the 2400-element scan cap (e.g. WhatsApp Web!).
    if !nodes.iter().any(|n| n.has_focus) {
        if let Ok(focused) = unsafe { automation.GetFocusedElementBuildCache(cache_req) } {
            if let Some((fnode, frect)) = extract_node(&focused, idx, &win_info.rect) {
                let already = nodes
                    .iter()
                    .any(|n| n.role == fnode.role && n.rect == fnode.rect && n.name == fnode.name);
                if !already {
                    element_cache.insert(fnode.id.clone(), (focused, frect));
                    nodes.push(fnode);
                    idx += 1;
                }
            }
        }
    }
    let missing_composer =
        !nodes.iter().any(|n| matches!(n.role.as_str(), "edit" | "combo"));
    // A page without any field is not searched for one again with every reading.
    thread_local! {
        static NO_FIELD: std::cell::RefCell<Option<(isize, String, Instant)>> = const { std::cell::RefCell::new(None) };
    }
    let none_there = NO_FIELD.with_borrow(|n| n.as_ref().is_some_and(|(h, t, at)| *h == win_info.hwnd && *t == win_info.title && at.elapsed() < Duration::from_secs(4)));
    if hit_scan_cap || (missing_composer && !none_there && is_browser_process(&win_info.process_name)) {
        if let Ok(cond) = build_roles_condition(automation, &["edit", "combo"]) {
            if let Ok(editors) = unsafe { root.FindAllBuildCache(TreeScope_Subtree, &cond, cache_req) } {
                let elen = unsafe { editors.Length().unwrap_or(0) }.min(32);
                for i in 0..elen {
                    let Ok(elem) = (unsafe { editors.GetElement(i) }) else {
                        continue;
                    };
                    if let Some((node, rect)) = extract_node(&elem, idx, &win_info.rect) {
                        let dup = nodes.iter().any(|n| {
                            n.role == node.role && n.rect == node.rect && n.name == node.name
                        });
                        if !dup {
                            element_cache.insert(node.id.clone(), (elem, rect));
                            nodes.push(node);
                            idx += 1;
                        }
                    }
                }
                if elen == 0 {
                    NO_FIELD.set(Some((win_info.hwnd, win_info.title.clone(), Instant::now())));
                }
            }
        }
    }

    let browser_tabs = if tabs_seen.iter().any(|t| t.is_selected) {
        tabs_seen
    } else if is_browser_process(&win_info.process_name) {
        recent_tabs(&win_info, || {
            collect_browser_tab_elements_from_root(
                automation,
                cache_req,
                &root,
                hwnd.0 as isize,
                &win_info.process_name,
            )
            .map(|items| items.into_iter().map(|(tab, _, _)| tab).collect())
            .unwrap_or_default()
        })
    } else {
        Vec::new()
    };

    let interactive_count = nodes.iter().filter(|n| n.is_interactive()).count();
    Ok(UiSnapshot {
        window: win_info,
        open_windows,
        browser_tabs,
        nodes,
        captured_ms: start.elapsed().as_millis() as u64,
        is_sparse: interactive_count < 3,
    })
}

/// More elements than this are not looked at.
const SCANNED: usize = 2400;

/// The browser's own tab that this element is, unless it is an empty one.
fn tab_of(elem: &IUIAutomationElement, window: &WindowInfo) -> Option<BrowserTab> {
    let title = unsafe {
        if elem.CachedControlType().ok()? != UIA_TabItemControlTypeId { return None; }
        elem.CachedName().ok()?.to_string().trim().to_string()
    };
    (!title.is_empty() && !title.eq_ignore_ascii_case("New Tab")).then(|| BrowserTab {
        title,
        is_selected: get_cached_bool(elem, UIA_SelectionItemIsSelectedPropertyId),
        hwnd: window.hwnd,
        process_name: window.process_name.clone(),
    })
}

/// Every element that fits, as one tree in one answer, and whether it belongs to a page. Asking for the same elements as a list took
/// 1.7 times as long in Edge, because the tree is then walked from outside of the program.
unsafe fn read_at_once(
    automation: &IUIAutomation,
    hwnd: HWND,
    cond: &windows::Win32::UI::Accessibility::IUIAutomationCondition,
    cache_req: &IUIAutomationCacheRequest,
) -> windows::core::Result<Vec<(IUIAutomationElement, Option<bool>)>> {
    unsafe {
        let tree = cache_req.Clone()?;
        tree.SetTreeScope(TreeScope_Subtree)?;
        tree.SetTreeFilter(cond)?;
        // The parts that programs mark as internal are left out here. Asking the program to do it
        // took twice as long.
        tree.AddProperty(UIA_IsControlElementPropertyId)?;
        let root = automation.ElementFromHandleBuildCache(hwnd, &tree)?;
        // From top to bottom, as a list would have them.
        let (mut found, mut open) = (Vec::new(), vec![(root, false)]);
        while let Some((elem, in_page)) = open.pop() {
            if let Ok(kids) = elem.GetCachedChildren() {
                let page = in_page || elem.CachedControlType().is_ok_and(|k| k == UIA_DocumentControlTypeId);
                let from = open.len();
                open.extend((0..kids.Length().unwrap_or(0)).filter_map(|i| Some((kids.GetElement(i).ok()?, page))));
                open[from..].reverse();
            }
            if get_cached_bool(&elem, UIA_IsControlElementPropertyId) { found.push((elem, Some(in_page))); }
            if found.len() >= SCANNED { break; }
        }
        Ok(found)
    }
}

unsafe fn one_by_one(
    root: &IUIAutomationElement,
    cond: &windows::Win32::UI::Accessibility::IUIAutomationCondition,
    cache_req: &IUIAutomationCacheRequest,
) -> windows::core::Result<Vec<(IUIAutomationElement, Option<bool>)>> {
    unsafe {
        let list = root.FindAllBuildCache(TreeScope_Subtree, cond, cache_req)?;
        Ok((0..list.Length()?.min(SCANNED as i32)).filter_map(|i| Some((list.GetElement(i).ok()?, None))).collect())
    }
}

/// `cond`, but not an unnamed group or pane.
unsafe fn without_unnamed_boxes(
    automation: &IUIAutomation,
    cond: &windows::Win32::UI::Accessibility::IUIAutomationCondition,
) -> windows::core::Result<windows::Win32::UI::Accessibility::IUIAutomationCondition> {
    unsafe {
        let kind = |id: i32| automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::core::VARIANT::from(id));
        let boxes = automation.CreateOrCondition(&kind(UIA_GroupControlTypeId.0)?, &kind(UIA_PaneControlTypeId.0)?)?;
        let unnamed = automation.CreatePropertyCondition(UIA_NamePropertyId, &windows::core::VARIANT::from(""))?;
        let useless = automation.CreateNotCondition(&automation.CreateAndCondition(&boxes, &unnamed)?)?;
        automation.CreateAndCondition(cond, &useless)
    }
}

/// Open tabs change rarely, and reading them walks the browser's frame piece by piece. They are
/// read again when the title changes, which every tab switch does, or after a few seconds.
fn recent_tabs(window: &WindowInfo, read: impl FnOnce() -> Vec<BrowserTab>) -> Vec<BrowserTab> {
    const FRESH: Duration = Duration::from_secs(6);
    thread_local! {
        static TABS: std::cell::RefCell<Option<(isize, String, Instant, Vec<BrowserTab>)>> = const { std::cell::RefCell::new(None) };
    }
    TABS.with_borrow_mut(|last| match last {
        Some((hwnd, title, at, tabs)) if *hwnd == window.hwnd && *title == window.title && at.elapsed() < FRESH => tabs.clone(),
        _ => {
            let tabs = read();
            *last = Some((window.hwnd, window.title.clone(), Instant::now(), tabs.clone()));
            tabs
        }
    })
}

fn is_primary_action_name(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    [
        "send", "submit", "post", "reply", "comment", "compose", "search", "message", "save",
        "apply", "confirm", "continue", "play", "pause", "like", "share", "new ",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

fn rect_intersects_viewport(rect: &Rect, win: &Rect) -> bool {
    if win.is_empty() {
        return true;
    }
    let margin = 24;
    rect.right >= win.left - margin
        && rect.left <= win.right + margin
        && rect.bottom >= win.top - margin
        && rect.top <= win.bottom + margin
}

fn extract_node(elem: &IUIAutomationElement, idx: usize, win_rect: &Rect) -> Option<(UiNode, Rect)> {
    unsafe {
        let is_offscreen = elem.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
        if is_offscreen {
            return None;
        }

        let rect_raw = elem.CachedBoundingRectangle().ok()?;
        let rect = Rect {
            left: rect_raw.left,
            top: rect_raw.top,
            right: rect_raw.right,
            bottom: rect_raw.bottom,
        };
        if rect.is_empty() || rect.width() < 2 || rect.height() < 2 {
            return None;
        }
        // Clip strictly to the visible window viewport (kills scrolled off-screen React DOM nodes!)
        if !rect_intersects_viewport(&rect, win_rect) {
            return None;
        }

        let ctrl_type = elem.CachedControlType().ok()?;
        let role = control_type_to_short_role(ctrl_type.0);
        let name = elem
            .CachedName()
            .map(|b| b.to_string())
            .unwrap_or_default()
            .trim()
            .to_string();
        let automation_id = elem
            .CachedAutomationId()
            .map(|b| b.to_string())
            .unwrap_or_default()
            .trim()
            .to_string();
        let is_enabled = elem.CachedIsEnabled().map(|b| b.as_bool()).unwrap_or(true);
        let has_focus = elem
            .CachedHasKeyboardFocus()
            .map(|b| b.as_bool())
            .unwrap_or(false);

        let mut actions = Vec::new();
        if get_cached_bool(elem, UIA_IsInvokePatternAvailablePropertyId) {
            actions.push(UiAction::Invoke);
        }
        if get_cached_bool(elem, UIA_IsValuePatternAvailablePropertyId) {
            actions.push(UiAction::Value);
        }
        if get_cached_bool(elem, UIA_IsTogglePatternAvailablePropertyId) {
            actions.push(UiAction::Toggle);
        }
        if get_cached_bool(elem, UIA_IsSelectionItemPatternAvailablePropertyId) {
            actions.push(UiAction::Select);
        }
        if get_cached_bool(elem, UIA_IsExpandCollapsePatternAvailablePropertyId) {
            actions.push(UiAction::Expand);
        }
        if get_cached_bool(elem, UIA_IsScrollPatternAvailablePropertyId) && matches!(role, "list" | "tree" | "doc" | "pane") {
            actions.push(UiAction::Scroll);
        }

        let value = get_cached_string(elem, UIA_ValueValuePropertyId).filter(|s| !s.is_empty());

        let mut states = Vec::new();
        if !is_enabled {
            states.push("disabled");
        }
        if actions.contains(&UiAction::Toggle) {
            if let Some(t) = get_cached_i32(elem, UIA_ToggleToggleStatePropertyId) {
                states.push(if t == ToggleState_On.0 { "checked" } else { "unchecked" });
            }
        }
        if actions.contains(&UiAction::Select)
            && get_cached_bool(elem, UIA_SelectionItemIsSelectedPropertyId)
        {
            states.push("selected");
        }
        if actions.contains(&UiAction::Expand) {
            if let Some(e) = get_cached_i32(elem, UIA_ExpandCollapseExpandCollapseStatePropertyId) {
                if e == ExpandCollapseState_Expanded.0 {
                    states.push("expanded");
                } else if e == ExpandCollapseState_Collapsed.0 {
                    states.push("collapsed");
                }
            }
        }
        let state = if states.is_empty() {
            None
        } else {
            Some(states.join(","))
        };

        // Aggressively prune noisy React/Chromium wrapper divs (`group "" [inv]`, `pane ""`, etc.)
        // that have no human-readable name/value — even if they advertise InvokePattern!
        let is_container = matches!(role, "pane" | "group" | "win" | "toolbar" | "custom");
        if is_container && name.is_empty() && value.is_none() && !has_focus {
            return None;
        }
        if is_container && actions.is_empty() && value.is_none() && !has_focus && name.len() < 4 {
            return None;
        }
        if role == "link" && name.is_empty() && !has_focus {
            return None;
        }
        if role == "text" && name.is_empty() && value.is_none() {
            return None;
        }
        // Keep large unnamed canvas/board `img` containers (e.g. Chess.com 8x8 board `arrows` SVG)
        // so dynamic grid/canvas calculators can read their exact screen bounding box!
        if role == "img"
            && name.is_empty()
            && actions.is_empty()
            && (rect.width() < 260 || rect.height() < 260)
        {
            return None;
        }
        // An item without a name may still get one from its text.
        if name.is_empty() && automation_id.is_empty() && value.is_none() && actions.is_empty() && role != "item" {
            return None;
        }

        let node = UiNode {
            id: format!("e{}", idx),
            role: role.to_string(),
            name,
            automation_id,
            value,
            state,
            rect,
            actions,
            has_focus,
            is_enabled,
            runtime_id: Vec::new(),
        };
        Some((node, rect))
    }
}

fn get_cached_bool(elem: &IUIAutomationElement, prop: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID) -> bool {
    unsafe {
        elem.GetCachedPropertyValue(prop)
            .ok()
            .and_then(|v| bool::try_from(&v).ok())
            .unwrap_or(false)
    }
}

fn get_cached_i32(elem: &IUIAutomationElement, prop: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID) -> Option<i32> {
    unsafe {
        elem.GetCachedPropertyValue(prop)
            .ok()
            .and_then(|v| i32::try_from(&v).ok())
    }
}

fn get_cached_string(elem: &IUIAutomationElement, prop: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID) -> Option<String> {
    unsafe {
        elem.GetCachedPropertyValue(prop)
            .ok()
            .and_then(|v| BSTR::try_from(&v).ok())
            .map(|b| b.to_string().trim().to_string())
    }
}

fn control_type_to_short_role(ct: i32) -> &'static str {
    if ct == UIA_ButtonControlTypeId.0 || ct == UIA_SplitButtonControlTypeId.0 {
        "btn"
    } else if ct == UIA_EditControlTypeId.0 {
        "edit"
    } else if ct == UIA_HyperlinkControlTypeId.0 {
        "link"
    } else if ct == UIA_CheckBoxControlTypeId.0 {
        "chk"
    } else if ct == UIA_RadioButtonControlTypeId.0 {
        "rad"
    } else if ct == UIA_TabControlTypeId.0 || ct == UIA_TabItemControlTypeId.0 {
        "tab"
    } else if ct == UIA_MenuControlTypeId.0
        || ct == UIA_MenuBarControlTypeId.0
        || ct == UIA_MenuItemControlTypeId.0
    {
        "menu"
    } else if ct == UIA_ComboBoxControlTypeId.0 {
        "combo"
    } else if ct == UIA_ListControlTypeId.0 {
        "list"
    } else if ct == UIA_ListItemControlTypeId.0 || ct == UIA_DataItemControlTypeId.0 {
        "item"
    } else if ct == UIA_TreeControlTypeId.0 {
        "tree"
    } else if ct == UIA_TreeItemControlTypeId.0 {
        "item"
    } else if ct == UIA_TextControlTypeId.0 {
        "text"
    } else if ct == UIA_ImageControlTypeId.0 {
        "img"
    } else if ct == UIA_DocumentControlTypeId.0 {
        "doc"
    } else if ct == UIA_SliderControlTypeId.0 {
        "slider"
    } else if ct == UIA_WindowControlTypeId.0 {
        "win"
    } else if ct == UIA_PaneControlTypeId.0 {
        "pane"
    } else if ct == UIA_GroupControlTypeId.0 {
        "group"
    } else if ct == UIA_ToolBarControlTypeId.0 {
        "toolbar"
    } else {
        "custom"
    }
}

/// The cached element that is `node`: same kind and name. Snapshots number afresh, so the
/// number alone says nothing.
fn cached_as<'a>(
    cache: &'a HashMap<String, (IUIAutomationElement, Rect)>,
    node: &UiNode,
) -> Option<(&'a String, &'a IUIAutomationElement)> {
    let is = |elem: &IUIAutomationElement, rect: &Rect| unsafe {
        let role = elem.CachedControlType().map(|c| control_type_to_short_role(c.0)).unwrap_or("");
        let name = elem.CachedName().map(|b| b.to_string()).unwrap_or_default();
        // An item without a name of its own is listed with the text inside, so its place counts.
        role == node.role && (name.trim() == node.name.trim() || name.trim().is_empty() && *rect == node.rect)
    };
    if let Some((id, (elem, rect))) = cache.get_key_value(&node.id) {
        if is(elem, rect) {
            return Some((id, elem));
        }
    }
    let (x, y) = node.rect.center();
    cache.iter()
        .filter(|(_, (elem, rect))| is(elem, rect))
        .min_by_key(|(_, (_, rect))| {
            let (a, b) = rect.center();
            (a - x).abs() + (b - y).abs()
        })
        .map(|(id, (elem, _))| (id, elem))
}

fn current_rect(few: &Few, elem: &IUIAutomationElement) -> Option<Rect> {
    unsafe {
        let now = elem.BuildUpdatedCache(&few.place).ok()?;
        let r = now.CachedBoundingRectangle().ok()?;
        let rect = Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        (rect.width() >= 2 && rect.height() >= 2 && !now.CachedIsOffscreen().map(|b| b.as_bool()).unwrap_or(false)).then_some(rect)
    }
}

/// What a click at one place would reach.
enum Hit {
    /// The element that was asked about.
    Target,
    /// Another control: role and name.
    Control(String, String),
    /// Something that is not a control lies on top: a panel, a dimmed backdrop.
    Over(String),
    /// Only something around the element answered, or nothing. That says nothing.
    Unsure,
}

fn same(automation: &IUIAutomation, a: &IUIAutomationElement, b: &IUIAutomationElement) -> bool {
    unsafe { automation.CompareElements(a, b).is_ok_and(|same| same.as_bool()) }
}

/// What holds an element, nearest first.
fn holders(automation: &IUIAutomation, elem: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
    let mut found = Vec::new();
    unsafe {
        let Ok(walker) = automation.ControlViewWalker() else { return found };
        let mut at = walker.GetParentElement(elem).ok();
        while let Some(parent) = at.take().filter(|_| found.len() < 24) {
            at = walker.GetParentElement(&parent).ok();
            found.push(parent);
        }
    }
    found
}

/// Goes up from whatever text or picture is on top at (x, y) to a control, or to `target`.
/// `around` is what holds the target. It is asked for only if something else is on top.
fn hit(
    automation: &IUIAutomation,
    few: &Few,
    x: i32,
    y: i32,
    target: Option<(&IUIAutomationElement, &std::cell::OnceCell<Vec<IUIAutomationElement>>)>,
) -> Hit {
    unsafe {
        let Ok(walker) = automation.ControlViewWalker() else { return Hit::Unsure };
        let Ok(top) = automation.ElementFromPointBuildCache(POINT { x, y }, &few.place) else { return Hit::Unsure };
        let mut at = Some(top.clone());
        for _ in 0..12 {
            let Some(elem) = at else { break };
            if target.is_some_and(|(t, _)| same(automation, &elem, t)) {
                return Hit::Target;
            }
            let role = elem.CachedControlType().map(|c| control_type_to_short_role(c.0)).unwrap_or("");
            if matches!(role, "btn" | "link" | "chk" | "rad" | "tab" | "menu" | "combo" | "edit" | "slider") {
                let name = elem.CachedName().map(|b| b.to_string()).unwrap_or_default();
                return Hit::Control(role.to_string(), name.trim().chars().take(60).collect());
            }
            if matches!(role, "doc" | "win") {
                break;
            }
            at = walker.GetParentElementBuildCache(&elem, &few.place).ok();
        }
        match target {
            Some((elem, around)) if !around.get_or_init(|| holders(automation, elem)).iter().any(|h| same(automation, &top, h)) => {
                let role = top.CachedControlType().map(|c| control_type_to_short_role(c.0)).unwrap_or("");
                let name = top.CachedName().map(|b| b.to_string()).unwrap_or_default();
                Hit::Over(format!("{role} \"{}\"", name.trim().chars().take(60).collect::<String>()))
            }
            _ => Hit::Unsure,
        }
    }
}

fn exec_at(automation: &IUIAutomation, few: &Few, x: i32, y: i32) -> Option<(String, String)> {
    match hit(automation, few, x, y, None) {
        Hit::Control(role, name) => Some((role, name)),
        _ => None,
    }
}

/// What is where it was so long ago is not sliding into place any more.
const STILL_THERE: Duration = Duration::from_millis(250);

fn exec_aim(
    automation: &IUIAutomation,
    few: &Few,
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    node: &UiNode,
    inside: &[Rect],
    may_slide: bool,
) -> Aim {
    let Some((id, elem)) = cached_as(cache, node) else { return Aim::Unknown };
    let id = id.clone();
    // A button that is still sliding into place is waited for.
    let Some(mut rect) = current_rect(few, elem) else { return Aim::Gone };
    let started = Instant::now();
    while (may_slide || rect != node.rect) && started.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(60));
        let Some(now) = current_rect(few, elem) else { return Aim::Gone };
        if std::mem::replace(&mut rect, now) == now {
            break;
        }
    }
    let avoid = follow(inside, node.rect, rect);
    let points = places(rect, &avoid);
    let around = std::cell::OnceCell::new();
    let (mut unsure, mut covered) = (None, None);
    for (tried, &(x, y)) in points.iter().take(12).enumerate() {
        let mut found = hit(automation, few, x, y, Some((elem, &around)));
        // The first hit test on a page can answer for how it looked before.
        if tried == 0 && !matches!(found, Hit::Target) {
            std::thread::sleep(Duration::from_millis(80));
            found = hit(automation, few, x, y, Some((elem, &around)));
        }
        match found {
            Hit::Target => return Aim::Ready { id, point: (x, y), rect },
            // The hit test may give a new object for the same button.
            Hit::Control(role, name) if role == node.role && name == node.name.trim().chars().take(60).collect::<String>() => {
                return Aim::Ready { id, point: (x, y), rect };
            }
            Hit::Control(role, name) => {
                covered.get_or_insert(format!("{role} \"{name}\""));
            }
            Hit::Over(what) => {
                covered.get_or_insert(what);
            }
            Hit::Unsure => {
                unsure.get_or_insert((x, y));
            }
        }
    }
    match (unsure, covered) {
        (None, Some(by)) => Aim::Covered { id, by },
        (point, _) => Aim::Ready { id, point: point.unwrap_or(points[0]), rect },
    }
}

fn exec_invoke(
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    id: &str,
) -> Result<UiaActionResult> {
    let (elem, rect) = cache
        .get(id)
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", id))?;
    unsafe {
        if let Ok(unk) = elem.GetCurrentPattern(UIA_InvokePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationInvokePattern>() {
                // Bounded modal-safe invoke (inspired by vercel-labs/agent-desktop):
                // if a button opens a blocking modal dialog, return cleanly after 450ms!
                struct SendInvoke(IUIAutomationInvokePattern);
                unsafe impl Send for SendInvoke {}
                let wrapped = SendInvoke(pat);
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let _ = std::thread::Builder::new()
                    .name("buadive-uia-invoke".into())
                    .spawn(move || {
                        before_others();
                        let w = wrapped;
                        let _ = tx.send(w.0.Invoke());
                    });
                match rx.recv_timeout(std::time::Duration::from_millis(450)) {
                    Ok(Ok(())) => {
                        return Ok(UiaActionResult {
                            used_pattern: true,
                            message: format!("Invoked {} via UIA InvokePattern", id),
                            center: Some(rect.center()),
                        });
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        return Ok(UiaActionResult {
                            used_pattern: true,
                            message: format!("Dispatched {} via UIA InvokePattern (dialog/async)", id),
                            center: Some(rect.center()),
                        });
                    }
                    _ => {}
                }
            }
        }
        if let Ok(unk) = elem.GetCurrentPattern(UIA_SelectionItemPatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationSelectionItemPattern>() {
                if pat.Select().is_ok() {
                    return Ok(UiaActionResult {
                        used_pattern: true,
                        message: format!("Selected {} via UIA SelectionItemPattern", id),
                        center: Some(rect.center()),
                    });
                }
            }
        }
        if let Ok(unk) = elem.GetCurrentPattern(UIA_TogglePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationTogglePattern>() {
                if pat.Toggle().is_ok() {
                    return Ok(UiaActionResult {
                        used_pattern: true,
                        message: format!("Toggled {} via UIA TogglePattern", id),
                        center: Some(rect.center()),
                    });
                }
            }
        }
        if let Ok(unk) = elem.GetCurrentPattern(UIA_LegacyIAccessiblePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationLegacyIAccessiblePattern>() {
                if pat.DoDefaultAction().is_ok() {
                    return Ok(UiaActionResult {
                        used_pattern: true,
                        message: format!("Activated {} via LegacyIAccessible.DoDefaultAction", id),
                        center: Some(rect.center()),
                    });
                }
            }
        }
    }
    Ok(UiaActionResult {
        used_pattern: false,
        message: format!("Element {} has no direct invoke pattern; use coordinate click", id),
        center: Some(rect.center()),
    })
}

fn exec_set_value(
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    id: &str,
    value: &str,
) -> Result<UiaActionResult> {
    let (elem, rect) = cache
        .get(id)
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", id))?;
    unsafe {
        let _ = elem.SetFocus();
        if let Ok(unk) = elem.GetCurrentPattern(UIA_ValuePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationValuePattern>() {
                let bstr = BSTR::from(value);
                if pat.SetValue(&bstr).is_ok() {
                    return Ok(UiaActionResult {
                        used_pattern: true,
                        message: format!("Set value on {} via UIA ValuePattern", id),
                        center: Some(rect.center()),
                    });
                }
            }
        }
    }
    Ok(UiaActionResult {
        used_pattern: false,
        message: format!("Focused {} (ValuePattern unavailable; use keyboard typing)", id),
        center: Some(rect.center()),
    })
}

fn exec_toggle(
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    id: &str,
) -> Result<UiaActionResult> {
    let (elem, rect) = cache
        .get(id)
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", id))?;
    unsafe {
        if let Ok(unk) = elem.GetCurrentPattern(UIA_TogglePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationTogglePattern>() {
                pat.Toggle()?;
                return Ok(UiaActionResult {
                    used_pattern: true,
                    message: format!("Toggled {}", id),
                    center: Some(rect.center()),
                });
            }
        }
    }
    Ok(UiaActionResult {
        used_pattern: false,
        message: format!("TogglePattern unavailable on {}", id),
        center: Some(rect.center()),
    })
}

fn exec_select(
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    id: &str,
) -> Result<UiaActionResult> {
    let (elem, rect) = cache
        .get(id)
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", id))?;
    unsafe {
        if let Ok(unk) = elem.GetCurrentPattern(UIA_SelectionItemPatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationSelectionItemPattern>() {
                pat.Select()?;
                return Ok(UiaActionResult {
                    used_pattern: true,
                    message: format!("Selected {}", id),
                    center: Some(rect.center()),
                });
            }
        }
    }
    Ok(UiaActionResult {
        used_pattern: false,
        message: format!("SelectionItemPattern unavailable on {}", id),
        center: Some(rect.center()),
    })
}

fn exec_expand(
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    id: &str,
    expand: bool,
) -> Result<UiaActionResult> {
    let (elem, rect) = cache
        .get(id)
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", id))?;
    unsafe {
        if let Ok(unk) = elem.GetCurrentPattern(UIA_ExpandCollapsePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationExpandCollapsePattern>() {
                if expand {
                    pat.Expand()?;
                } else {
                    pat.Collapse()?;
                }
                return Ok(UiaActionResult {
                    used_pattern: true,
                    message: format!("{} {}", if expand { "Expanded" } else { "Collapsed" }, id),
                    center: Some(rect.center()),
                });
            }
        }
    }
    Ok(UiaActionResult {
        used_pattern: false,
        message: format!("ExpandCollapsePattern unavailable on {}", id),
        center: Some(rect.center()),
    })
}

fn exec_focus(
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    id: &str,
) -> Result<UiaActionResult> {
    let (elem, rect) = cache
        .get(id)
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", id))?;
    unsafe {
        elem.SetFocus().context("Could not focus typing target")?;
    }
    Ok(UiaActionResult {
        used_pattern: true,
        message: format!("Focused {}", id),
        center: Some(rect.center()),
    })
}

fn exec_scroll(
    cache: &HashMap<String, (IUIAutomationElement, Rect)>,
    id: &str,
    direction: &str,
) -> Result<UiaActionResult> {
    let (elem, rect) = cache
        .get(id)
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", id))?;
    let (h, v) = match direction.to_ascii_lowercase().as_str() {
        "up" => (ScrollAmount_NoAmount, ScrollAmount_LargeDecrement),
        "down" => (ScrollAmount_NoAmount, ScrollAmount_LargeIncrement),
        "left" => (ScrollAmount_LargeDecrement, ScrollAmount_NoAmount),
        "right" => (ScrollAmount_LargeIncrement, ScrollAmount_NoAmount),
        _ => (ScrollAmount_NoAmount, ScrollAmount_LargeIncrement),
    };
    unsafe {
        if let Ok(unk) = elem.GetCurrentPattern(UIA_ScrollPatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationScrollPattern>() {
                pat.Scroll(h, v)?;
                return Ok(UiaActionResult {
                    used_pattern: true,
                    message: format!("Scrolled {} {}", id, direction),
                    center: Some(rect.center()),
                });
            }
        }
    }
    Ok(UiaActionResult {
        used_pattern: false,
        message: format!("ScrollPattern unavailable on {}", id),
        center: Some(rect.center()),
    })
}

pub fn window_info_from_hwnd(hwnd: HWND, is_foreground: bool) -> WindowInfo {
    if hwnd.0.is_null() {
        return WindowInfo::default();
    }
    unsafe {
        // Non-blocking SMTO_ABORTIFHUNG WM_GETTEXT so a busy/hung window can NEVER hang BUADive!
        let mut title_buf = [0u16; 256];
        let mut copied: usize = 0;
        let ok = SendMessageTimeoutW(
            hwnd,
            WM_GETTEXT,
            WPARAM(title_buf.len()),
            LPARAM(title_buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            30,
            Some(&mut copied),
        );
        let title = if ok.0 != 0 && copied > 0 {
            let n = copied.min(title_buf.len() - 1);
            String::from_utf16_lossy(&title_buf[..n])
        } else {
            String::new()
        };

        let mut class_buf = [0u16; 128];
        let class_len = GetClassNameW(hwnd, &mut class_buf) as usize;
        let class_name = String::from_utf16_lossy(&class_buf[..class_len]);

        let mut rect_raw = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect_raw);
        let rect = Rect {
            left: rect_raw.left,
            top: rect_raw.top,
            right: rect_raw.right,
            bottom: rect_raw.bottom,
        };

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process_name = process_name_from_pid(pid);

        WindowInfo {
            hwnd: hwnd.0 as isize,
            title,
            process_name,
            class_name,
            rect,
            is_minimized: IsIconic(hwnd).as_bool(),
            is_maximized: IsZoomed(hwnd).as_bool(),
            is_foreground,
        }
    }
}

fn process_name_from_pid(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if !ok || size == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        std::path::Path::new(&full)
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or("")
            .to_string()
    }
}

/// Returns true for OpenGL/Vulkan/DirectX 3D viewport apps that do not expose a UIA tree
/// and would otherwise block `FindAllBuildCache` for seconds during rendering.
pub fn is_zero_uia_gpu_process(process_name: &str) -> bool {
    let p = process_name.trim().to_ascii_lowercase();
    ["blender.exe", "unity.exe", "godot", "unrealeditor"]
        .iter()
        .any(|k| p.contains(k))
}

/// Returns true for desktop web browsers whose open tabs can be enumerated and switched via UIA.
pub fn is_browser_process(process_name: &str) -> bool {
    let p = process_name.trim().to_ascii_lowercase();
    if p.is_empty() || p.contains("webview") {
        return false;
    }
    ["dia", "chrome", "msedge", "arc", "brave", "firefox", "opera", "vivaldi", "zen"]
        .iter()
        .any(|k| p.contains(k))
}

fn collect_browser_tab_elements(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    hwnd: HWND,
    process_name: &str,
) -> Result<Vec<(BrowserTab, bool, IUIAutomationElement)>> {
    if hwnd.0.is_null() {
        return Ok(Vec::new());
    }
    let root = unsafe {
        automation
            .ElementFromHandleBuildCache(hwnd, cache_req)
            .or_else(|_| automation.ElementFromHandle(hwnd))
            .context("ElementFromHandle failed for browser tab scan")?
    };
    collect_browser_tab_elements_from_root(
        automation,
        cache_req,
        &root,
        hwnd.0 as isize,
        process_name,
    )
}

/// Fast shallow child walk (max depth 10, skipping web `Document` / `ArcWebContents` subtrees)
/// that reads open browser tabs from Dia/Arc (`TabListScrollViewer` -> `ListItem`) and
/// Chrome/Edge/Brave/Firefox (`TabItem`) even while the browser window is minimized or in the background.
fn collect_browser_tab_elements_from_root(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    root: &IUIAutomationElement,
    hwnd: isize,
    process_name: &str,
) -> Result<Vec<(BrowserTab, bool, IUIAutomationElement)>> {
    let true_cond = unsafe { automation.CreateTrueCondition()? };
    let mut out: Vec<(BrowserTab, bool, IUIAutomationElement)> = Vec::new();
    let mut visited = 0usize;

    fn walk(
        elem: &IUIAutomationElement,
        true_cond: &windows::Win32::UI::Accessibility::IUIAutomationCondition,
        cache_req: &IUIAutomationCacheRequest,
        hwnd: isize,
        process_name: &str,
        depth: usize,
        visited: &mut usize,
        out: &mut Vec<(BrowserTab, bool, IUIAutomationElement)>,
    ) {
        if depth > 10 || *visited > 160 || out.len() >= 48 {
            return;
        }
        *visited += 1;

        let Ok(children) = (unsafe { elem.FindAllBuildCache(TreeScope_Children, true_cond, cache_req) }) else {
            return;
        };
        let len = unsafe { children.Length().unwrap_or(0) }.min(80);
        for i in 0..len {
            let Ok(child) = (unsafe { children.GetElement(i) }) else {
                continue;
            };
            let ct = unsafe { child.CachedControlType().map(|c| c.0).unwrap_or(0) };
            if ct == UIA_DocumentControlTypeId.0
                || ct == UIA_MenuBarControlTypeId.0
                || ct == UIA_TextControlTypeId.0
                || ct == UIA_ImageControlTypeId.0
                || ct == UIA_EditControlTypeId.0
                || ct == UIA_HyperlinkControlTypeId.0
            {
                continue;
            }
            let name = unsafe { child.CachedName().map(|b| b.to_string()).unwrap_or_default() };
            let trimmed_name = name.trim();
            if trimmed_name == "ArcWebContents" {
                continue;
            }
            let aid = unsafe {
                child
                    .CachedAutomationId()
                    .map(|b| b.to_string())
                    .unwrap_or_default()
            };

            // Dia / Arc sidebar tab container: direct ListItem children are the browser's open tabs!
            if aid == "TabListScrollViewer" {
                if let Ok(tab_children) =
                    unsafe { child.FindAllBuildCache(TreeScope_Children, true_cond, cache_req) }
                {
                    let tlen = unsafe { tab_children.Length().unwrap_or(0) }.min(48);
                    for j in 0..tlen {
                        let Ok(item) = (unsafe { tab_children.GetElement(j) }) else {
                            continue;
                        };
                        let ict = unsafe { item.CachedControlType().map(|c| c.0).unwrap_or(0) };
                        if ict != UIA_ListItemControlTypeId.0 {
                            continue;
                        }
                        let tname = unsafe {
                            item.CachedName()
                                .map(|b| b.to_string())
                                .unwrap_or_default()
                                .trim()
                                .to_string()
                        };
                        if tname.is_empty() || tname.eq_ignore_ascii_case("New Tab") {
                            continue;
                        }
                        let is_selected =
                            get_cached_bool(&item, UIA_SelectionItemIsSelectedPropertyId);
                        let has_finite_rect = unsafe {
                            item.CachedBoundingRectangle()
                                .map(|r| r.right > r.left && r.bottom > r.top)
                                .unwrap_or(false)
                        };
                        out.push((
                            BrowserTab {
                                title: tname,
                                is_selected,
                                hwnd,
                                process_name: process_name.to_string(),
                            },
                            has_finite_rect,
                            item,
                        ));
                    }
                }
                continue;
            }

            // Chrome / Edge / Brave / Firefox / Opera / Vivaldi TabItem controls
            if ct == UIA_TabItemControlTypeId.0 {
                if !trimmed_name.is_empty() && !trimmed_name.eq_ignore_ascii_case("New Tab") {
                    let is_selected =
                        get_cached_bool(&child, UIA_SelectionItemIsSelectedPropertyId);
                    let has_finite_rect = unsafe {
                        child
                            .CachedBoundingRectangle()
                            .map(|r| r.right > r.left && r.bottom > r.top)
                            .unwrap_or(false)
                    };
                    out.push((
                        BrowserTab {
                            title: trimmed_name.to_string(),
                            is_selected,
                            hwnd,
                            process_name: process_name.to_string(),
                        },
                        has_finite_rect,
                        child,
                    ));
                }
                continue;
            }

            if ct == UIA_ButtonControlTypeId.0 || ct == UIA_SplitButtonControlTypeId.0 {
                continue;
            }

            walk(
                &child,
                true_cond,
                cache_req,
                hwnd,
                process_name,
                depth + 1,
                visited,
                out,
            );
        }
    }

    walk(
        root,
        &true_cond,
        cache_req,
        hwnd,
        process_name,
        0,
        &mut visited,
        &mut out,
    );

    // Prefer tabs from the currently active space/strip (finite rect) before background spaces
    out.sort_by_key(|(_, has_rect, _)| !*has_rect);
    Ok(out)
}

pub fn score_browser_tab_match(tab_title: &str, queries: &[String]) -> usize {
    // "Wikipédia" is the page of wikipedia.org.
    let plain = |text: &str| buadive_core::portuguese::fold(&text.trim().to_lowercase());
    let title_low = plain(tab_title);
    if title_low.is_empty() {
        return 0;
    }
    let mut best = 0usize;
    for raw_q in queries {
        let q = plain(raw_q);
        if q.len() < 2 {
            continue;
        }
        let score = if title_low == q {
            100
        } else if title_low.starts_with(&q) || title_low.ends_with(&q) {
            88
        } else if title_low.contains(&q) {
            74
        } else {
            let words: Vec<&str> = q
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| w.len() >= 2)
                .collect();
            if !words.is_empty() && words.iter().all(|w| title_low.contains(w)) {
                60
            // mercadolivre.com.br calls itself "Mercado Livre".
            } else if q.len() >= 7 && words.len() == 1 && title_low.replace(' ', "").contains(&q) {
                58
            } else {
                0
            }
        };
        if score > best {
            best = score;
        }
    }
    best
}

fn activate_browser_tab_for_hwnd(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    hwnd: HWND,
    process_name: &str,
    queries: &[String],
) -> Result<Option<BrowserTab>> {
    let tabs = collect_browser_tab_elements(automation, cache_req, hwnd, process_name)?;
    let mut best_match: Option<(usize, bool, BrowserTab, IUIAutomationElement)> = None;
    for (tab, has_rect, elem) in tabs {
        let score = score_browser_tab_match(&tab.title, queries);
        if score == 0 {
            continue;
        }
        let better = match &best_match {
            None => true,
            Some((best_score, best_rect, _, _)) => {
                score > *best_score || (score == *best_score && has_rect && !*best_rect)
            }
        };
        if better {
            best_match = Some((score, has_rect, tab, elem));
        }
    }

    let Some((_, _, tab, elem)) = best_match else {
        return Ok(None);
    };
    if tab.is_selected {
        return Ok(Some(tab));
    }

    unsafe {
        if let Ok(unk) = elem.GetCurrentPattern(UIA_SelectionItemPatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationSelectionItemPattern>() {
                if pat.Select().is_ok() {
                    return Ok(Some(tab));
                }
            }
        }
        if let Ok(unk) = elem.GetCurrentPattern(UIA_InvokePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationInvokePattern>() {
                if pat.Invoke().is_ok() {
                    return Ok(Some(tab));
                }
            }
        }
        if let Ok(unk) = elem.GetCurrentPattern(UIA_LegacyIAccessiblePatternId) {
            if let Ok(pat) = unk.cast::<IUIAutomationLegacyIAccessiblePattern>() {
                if pat.DoDefaultAction().is_ok() {
                    return Ok(Some(tab));
                }
            }
        }
    }
    Err(anyhow!(
        "Matched browser tab '{}' but none of SelectionItem/Invoke/LegacyIAccessible succeeded",
        tab.title
    ))
}

/// Returns true for any window belonging to BUA Dive itself (`buadive.exe`, companion window,
/// Dynamic Notch, ghost cursor, or annotation overlay) so the agent NEVER targets or focuses itself.
pub fn is_self_window(info: &WindowInfo) -> bool {
    let proc_low = info.process_name.trim().to_ascii_lowercase();
    if proc_low == "buadive.exe" || proc_low == "buadive" {
        return true;
    }
    let title_low = info.title.trim().to_ascii_lowercase();
    matches!(
        title_low.as_str(),
        "bua dive"
            | "buadive"
            | "buadive cursor"
            | "buadive dynamic notch"
            | "buadive annotations"
            | "buadive screen annotations"
            | "buadive reply"
            | "buadive dive lens"
    )
}

fn role_to_control_type_id(role: &str) -> Option<i32> {
    match role.trim().to_ascii_lowercase().as_str() {
        "btn" | "button" => Some(UIA_ButtonControlTypeId.0),
        "edit" | "input" | "composer" => Some(UIA_EditControlTypeId.0),
        "combo" | "combobox" => Some(UIA_ComboBoxControlTypeId.0),
        "link" | "hyperlink" => Some(UIA_HyperlinkControlTypeId.0),
        "chk" | "checkbox" => Some(UIA_CheckBoxControlTypeId.0),
        "rad" | "radio" => Some(UIA_RadioButtonControlTypeId.0),
        "tab" | "tabitem" => Some(UIA_TabItemControlTypeId.0),
        "menu" | "menuitem" => Some(UIA_MenuItemControlTypeId.0),
        "item" | "listitem" => Some(UIA_ListItemControlTypeId.0),
        "doc" | "document" => Some(UIA_DocumentControlTypeId.0),
        "text" => Some(UIA_TextControlTypeId.0),
        "slider" => Some(UIA_SliderControlTypeId.0),
        "img" => Some(UIA_ImageControlTypeId.0),
        _ => None,
    }
}

fn build_roles_condition(
    automation: &IUIAutomation,
    roles: &[&str],
) -> Result<windows::Win32::UI::Accessibility::IUIAutomationCondition> {
    let ids: Vec<i32> = roles
        .iter()
        .filter_map(|r| role_to_control_type_id(r))
        .collect();
    if ids.is_empty() {
        return Ok(unsafe { automation.CreateTrueCondition()? });
    }
    unsafe {
        let mut cond = automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &windows::core::VARIANT::from(ids[0]),
        )?;
        for &ct in &ids[1..] {
            let next = automation.CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &windows::core::VARIANT::from(ct),
            )?;
            cond = automation.CreateOrCondition(&cond, &next)?;
        }
        Ok(cond)
    }
}

/// Only names and kinds are asked for, so a long page takes no longer than what is on the screen.
fn page_items(automation: &IUIAutomation, hwnd: HWND) -> Result<Vec<PageItem>> {
    /// A book of a thousand pages has about this many.
    const MOST: i32 = 60_000;
    unsafe {
        let kind = |id: i32| automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::core::VARIANT::from(id));
        let names = automation.CreateCacheRequest()?;
        names.AddProperty(UIA_NamePropertyId)?;
        names.AddProperty(UIA_ControlTypePropertyId)?;
        names.AddProperty(UIA_ValueValuePropertyId)?;
        names.SetTreeScope(TreeScope_Element)?;
        let window = automation.ElementFromHandle(hwnd)?;
        let page = window.FindFirst(TreeScope_Subtree, &kind(UIA_DocumentControlTypeId.0)?)?;
        let texts = automation.CreateOrCondition(&kind(UIA_TextControlTypeId.0)?, &kind(UIA_HyperlinkControlTypeId.0)?)?;
        let found = page.FindAllBuildCache(TreeScope_Subtree, &texts, &names)?;
        let mut out = Vec::new();
        for i in 0..found.Length()?.min(MOST) {
            let one = found.GetElement(i)?;
            let text = one.CachedName()?.to_string();
            if text.trim().is_empty() { continue; }
            let link = one.CachedControlType().is_ok_and(|t| t.0 == UIA_HyperlinkControlTypeId.0)
                .then(|| BSTR::try_from(&one.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok()?).ok().map(|v| v.to_string())).flatten();
            out.push(PageItem { text, link });
        }
        Ok(out)
    }
}

/// The page scrolls by itself, like for a screen reader. Nothing is typed or clicked.
fn page_jump(automation: &IUIAutomation, hwnd: HWND, text: &str, nth: usize) -> Result<Rect> {
    unsafe {
        let window = automation.ElementFromHandle(hwnd)?;
        let kind = |id: i32| automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::core::VARIANT::from(id));
        let page = window.FindFirst(TreeScope_Subtree, &kind(UIA_DocumentControlTypeId.0)?)?;
        let texts = automation.CreateOrCondition(&kind(UIA_TextControlTypeId.0)?, &kind(UIA_HyperlinkControlTypeId.0)?)?;
        let named = automation.CreatePropertyCondition(UIA_NamePropertyId, &windows::core::VARIANT::from(BSTR::from(text)))?;
        let found = page.FindAll(TreeScope_Subtree, &automation.CreateAndCondition(&texts, &named)?)?;
        let n = found.Length()?;
        if n == 0 { return Err(anyhow!("this text is not on the page any more")); }
        let element = found.GetElement((nth as i32).min(n - 1))?;
        element.GetCurrentPattern(UIA_ScrollItemPatternId)?.cast::<IUIAutomationScrollItemPattern>()?.ScrollIntoView()?;
        let place = || -> Result<Rect> {
            let r = element.CurrentBoundingRectangle()?;
            Ok(Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
        };
        // Pages scroll smoothly, so the place counts once it stays.
        let mut last = place()?;
        let begun = std::time::Instant::now();
        while begun.elapsed() < Duration::from_millis(900) {
            std::thread::sleep(Duration::from_millis(45));
            let now = place()?;
            if now == last && begun.elapsed() > Duration::from_millis(120) { break; }
            last = now;
        }
        Ok(last)
    }
}

fn focused_text(automation: &IUIAutomation, few: &Few) -> Option<String> {
    const MOST: i32 = 60_000;
    unsafe {
        let field = automation.GetFocusedElementBuildCache(&few.field).ok()?;
        if field.CachedIsPassword().is_ok_and(|p| p.as_bool()) {
            return None;
        }
        let document = field.CachedControlType().is_ok_and(|t| t.0 == UIA_DocumentControlTypeId.0);
        // The document of a browser is the whole page, and its value is the address.
        if document && field.CachedFrameworkId().is_ok_and(|f| f.to_string() == "Chrome") {
            return None;
        }
        let value = || get_cached_bool(&field, UIA_IsValuePatternAvailablePropertyId)
            .then(|| BSTR::try_from(&field.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok()?).ok()).flatten().map(|v| v.to_string());
        let text = || Some(field.GetCurrentPattern(UIA_TextPatternId).ok()?.cast::<IUIAutomationTextPattern>().ok()?.DocumentRange().ok()?.GetText(MOST).ok()?.to_string());
        if document { text().or_else(value) } else { value().or_else(text) }
    }
}

fn query_focused_element(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    element_cache: &mut HashMap<String, (IUIAutomationElement, Rect)>,
) -> Result<Option<UiNode>> {
    let Ok(elem) = (unsafe { automation.GetFocusedElementBuildCache(cache_req) }) else {
        return Ok(None);
    };
    let fg = unsafe { GetForegroundWindow() };
    let win_rect = window_info_from_hwnd(fg, true).rect;
    let Some((mut node, rect)) = extract_node(&elem, 0, &win_rect) else {
        return Ok(None);
    };
    node.id = "qf0".to_string();
    element_cache.insert(node.id.clone(), (elem, rect));
    Ok(Some(node))
}

/// An image without a name that is large enough to be a photo.
fn bare_picture(elem: &IUIAutomationElement, window: &Rect) -> Option<(UiNode, Rect)> {
    let raw = unsafe { elem.CachedBoundingRectangle() }.ok()?;
    let rect = Rect { left: raw.left, top: raw.top, right: raw.right, bottom: raw.bottom };
    if rect.width() < 80 || rect.height() < 80 || !rect_intersects_viewport(&rect, window) {
        return None;
    }
    let node = UiNode { role: "img".into(), rect, is_enabled: true, ..Default::default() };
    Some((node, rect))
}

fn query_controls_targeted(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    hwnd: HWND,
    roles: &[String],
    name_hint: Option<&str>,
    limit: usize,
    element_cache: &mut HashMap<String, (IUIAutomationElement, Rect)>,
) -> Result<Vec<UiNode>> {
    if hwnd.0.is_null() {
        return Ok(Vec::new());
    }
    let win_info = window_info_from_hwnd(hwnd, true);
    if is_zero_uia_gpu_process(&win_info.process_name) {
        return Ok(Vec::new());
    }
    let root = unsafe {
        automation
            .ElementFromHandleBuildCache(hwnd, cache_req)
            .or_else(|_| automation.ElementFromHandle(hwnd))
            .context("ElementFromHandle failed for targeted query")?
    };
    let role_refs: Vec<&str> = roles.iter().map(String::as_str).collect();
    let role_cond = build_roles_condition(automation, &role_refs)?;
    let visible_cond = unsafe {
        automation
            .CreatePropertyCondition(
                UIA_IsOffscreenPropertyId,
                &windows::core::VARIANT::from(false),
            )
            .ok()
    };
    let cond = match visible_cond {
        Some(vc) => unsafe { automation.CreateAndCondition(&role_cond, &vc)? },
        None => role_cond,
    };
    let arr = unsafe { root.FindAllBuildCache(TreeScope_Subtree, &cond, cache_req)? };
    let len = unsafe { arr.Length().unwrap_or(0) }.min(400);
    let hint_low = name_hint
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty());

    let mut out = Vec::new();
    let mut seq = 1usize;
    for i in 0..len {
        let Ok(elem) = (unsafe { arr.GetElement(i) }) else {
            continue;
        };
        // Photos on web pages often have no text, and the snapshot leaves those out.
        let found = extract_node(&elem, seq, &win_info.rect).or_else(|| role_refs.contains(&"img").then(|| bare_picture(&elem, &win_info.rect)).flatten());
        let Some((mut node, rect)) = found else {
            continue;
        };
        if let Some(ref hint) = hint_low {
            let matches_hint = node.name.to_ascii_lowercase().contains(hint)
                || node.automation_id.to_ascii_lowercase().contains(hint)
                || node
                    .value
                    .as_deref()
                    .is_some_and(|v| v.to_ascii_lowercase().contains(hint));
            if !matches_hint && !node.has_focus {
                continue;
            }
        }
        node.id = format!("q{seq}");
        element_cache.insert(node.id.clone(), (elem, rect));
        out.push(node);
        seq += 1;
        if out.len() >= limit.max(1) {
            break;
        }
    }
    Ok(out)
}

fn query_region_elements(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    hwnd: HWND,
    region: Rect,
    limit: usize,
    element_cache: &mut HashMap<String, (IUIAutomationElement, Rect)>,
) -> Result<Vec<UiNode>> {
    if hwnd.0.is_null() || region.is_empty() {
        return Ok(Vec::new());
    }
    let win_info = window_info_from_hwnd(hwnd, true);
    if is_zero_uia_gpu_process(&win_info.process_name) {
        return Ok(Vec::new());
    }
    let root = unsafe {
        automation
            .ElementFromHandleBuildCache(hwnd, cache_req)
            .or_else(|_| automation.ElementFromHandle(hwnd))
            .context("ElementFromHandle failed for region query")?
    };
    let cond = unsafe {
        automation
            .CreatePropertyCondition(
                UIA_IsOffscreenPropertyId,
                &windows::core::VARIANT::from(false),
            )
            .or_else(|_| automation.CreateTrueCondition())?
    };
    let arr = unsafe { root.FindAllBuildCache(TreeScope_Subtree, &cond, cache_req)? };
    let len = unsafe { arr.Length().unwrap_or(0) }.min(2400);

    let mut matched: Vec<(i64, UiNode, IUIAutomationElement, Rect)> = Vec::new();
    for i in 0..len {
        let Ok(elem) = (unsafe { arr.GetElement(i) }) else {
            continue;
        };
        let Some((node, rect)) = extract_node(&elem, (i + 1) as usize, &win_info.rect) else {
            continue;
        };
        if !rect.intersects(&region) {
            continue;
        }
        matched.push((rect.area(), node, elem, rect));
    }

    // Smallest area first so the innermost specific control under a Dive Lens circle/point wins!
    matched.sort_by_key(|(area, node, _, _)| (!node.is_interactive(), *area));
    let mut out = Vec::new();
    for (idx, (_, mut node, elem, rect)) in matched.into_iter().take(limit.max(1)).enumerate() {
        node.id = format!("l{}", idx + 1);
        element_cache.insert(node.id.clone(), (elem, rect));
        out.push(node);
    }
    Ok(out)
}

fn expand_element_subtree(
    automation: &IUIAutomation,
    cache_req: &IUIAutomationCacheRequest,
    element_id: &str,
    limit: usize,
    element_cache: &mut HashMap<String, (IUIAutomationElement, Rect)>,
) -> Result<Vec<UiNode>> {
    let (root, win_rect) = element_cache
        .get(element_id)
        .cloned()
        .ok_or_else(|| anyhow!("element '{}' not in latest UIA snapshot", element_id))?;
    let cond = unsafe { automation.CreateTrueCondition()? };
    let arr = unsafe { root.FindAllBuildCache(TreeScope_Subtree, &cond, cache_req)? };
    let len = unsafe { arr.Length().unwrap_or(0) }.min(128);
    let mut out = Vec::new();
    let mut seq = 1usize;
    for i in 0..len {
        let Ok(elem) = (unsafe { arr.GetElement(i) }) else {
            continue;
        };
        let Some((mut node, rect)) = extract_node(&elem, seq, &win_rect) else {
            continue;
        };
        node.id = format!("s{seq}");
        element_cache.insert(node.id.clone(), (elem, rect));
        out.push(node);
        seq += 1;
        if out.len() >= limit.max(1) {
            break;
        }
    }
    Ok(out)
}

pub fn enumerate_visible_windows() -> Vec<WindowInfo> {
    struct Ctx {
        fg: HWND,
        self_pid: u32,
        list: Vec<WindowInfo>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == ctx.self_pid {
            return BOOL(1);
        }
        let info = window_info_from_hwnd(hwnd, hwnd == ctx.fg);
        if info.title.trim().is_empty() {
            return BOOL(1);
        }
        if info.class_name == "Progman"
            || info.class_name == "WorkerW"
            || is_self_window(&info)
        {
            return BOOL(1);
        }
        if info.rect.width() < 60 && !info.is_minimized {
            return BOOL(1);
        }
        ctx.list.push(info);
        BOOL(1)
    }

    let fg = unsafe { GetForegroundWindow() };
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut ctx = Ctx {
        fg,
        self_pid,
        list: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.list
}
