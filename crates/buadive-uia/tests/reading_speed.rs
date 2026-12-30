//! Which way of reading a page through UI Automation is the quickest. Prints only.
#![cfg(windows)]
use std::time::{Duration, Instant};
use windows::core::VARIANT;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;

const ALL: &[UIA_PROPERTY_ID] = &[
    UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId,
    UIA_HasKeyboardFocusPropertyId, UIA_ValueValuePropertyId, UIA_ToggleToggleStatePropertyId, UIA_SelectionItemIsSelectedPropertyId, UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_IsInvokePatternAvailablePropertyId, UIA_IsValuePatternAvailablePropertyId, UIA_IsTogglePatternAvailablePropertyId, UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_IsScrollPatternAvailablePropertyId,
];
const FEW: &[UIA_PROPERTY_ID] = &[UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId, UIA_HasKeyboardFocusPropertyId];
const NO_PATTERNS: &[UIA_PROPERTY_ID] = &[
    UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_IsEnabledPropertyId, UIA_IsOffscreenPropertyId, UIA_HasKeyboardFocusPropertyId,
];

#[test]
#[ignore = "Opens Edge"]
fn ways_to_read_a_page() {
    let mut html = String::from("<!doctype html><meta charset=utf-8><title>Reading test</title><style>body{margin:0;font:13px sans-serif}nav{position:fixed;left:0;top:0;width:220px}main{margin-left:230px}.r{display:flex;gap:12px;padding:3px}</style><nav>");
    for i in 0..40 { html += &format!("<div><div><span><a href='#{i}'>Menu entry {i}</a></span></div></div>"); }
    html += "</nav><main>";
    for i in 0..300 { html += &format!("<div class=r><div><div><a href='#r{i}'>Run {i}: fix the build</a></div></div><div><span>main</span><span> · {i} minutes ago</span></div><div><button>Cancel run {i}</button><button aria-label='More for {i}'>…</button><input type=checkbox aria-label='Pick {i}'></div></div>"); }
    html += "</main>";
    let dir = std::env::temp_dir().join("bua-reading");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("page.html");
    std::fs::write(&file, html).unwrap();
    let edge = [r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"].into_iter().find(|p| std::path::Path::new(p).exists()).unwrap();
    let mut child = std::process::Command::new(edge).args([&format!("--user-data-dir={}", dir.join("edge").display()), "--no-first-run", "--no-default-browser-check", "--disable-sync", "--force-renderer-accessibility",
        "--window-position=0,0", "--window-size=1366,728", "--new-window", &format!("file:///{}", file.display().to_string().replace('\\', "/"))]).spawn().unwrap();
    let engine = buadive_uia::UiaEngine::start().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let mut hwnd = 0isize;
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(300));
        if let Some(w) = rt.block_on(engine.list_windows()).unwrap_or_default().into_iter().find(|w| w.title.contains("Reading test")) { hwnd = w.hwnd; break; }
    }
    assert!(hwnd != 0);
    std::thread::sleep(Duration::from_secs(4));
    let show = |name: &str, mut times: Vec<f64>, count: usize| { times.sort_by(f64::total_cmp); println!("[READ] {name}: {count} elements, median {:.0} ms, best {:.0}, worst {:.0}", times[times.len() / 2], times[0], times[times.len() - 1]); };
    let mut times = Vec::new();
    let mut count = 0;
    for _ in 0..9 { let b = Instant::now(); let s = rt.block_on(engine.snapshot_window(hwnd, 90)).unwrap(); times.push(b.elapsed().as_secs_f64() * 1000.0); count = s.nodes.len(); }
    show("the program itself", times, count);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
        let window = HWND(hwnd as *mut core::ffi::c_void);
        let request = |props: &[UIA_PROPERTY_ID], full: bool, scope: TreeScope| { let r = uia.CreateCacheRequest().unwrap(); r.SetTreeScope(scope).unwrap(); for p in props { r.AddProperty(*p).unwrap(); } if !full { r.SetAutomationElementMode(AutomationElementMode_None).unwrap(); } r };
        let is = |id: UIA_PROPERTY_ID, v: VARIANT| uia.CreatePropertyCondition(id, &v).unwrap();
        let visible = is(UIA_IsOffscreenPropertyId, VARIANT::from(false));
        let kind = |k: UIA_CONTROLTYPE_ID| is(UIA_ControlTypePropertyId, VARIANT::from(k.0));
        let boxes = uia.CreateOrCondition(&kind(UIA_GroupControlTypeId), &kind(UIA_PaneControlTypeId)).unwrap();
        let useful = uia.CreateAndCondition(&visible, &uia.CreateNotCondition(&uia.CreateAndCondition(&boxes, &is(UIA_NamePropertyId, VARIANT::from(""))).unwrap()).unwrap()).unwrap();
        let mut active = kind(UIA_ButtonControlTypeId);
        for k in [UIA_HyperlinkControlTypeId, UIA_EditControlTypeId, UIA_CheckBoxControlTypeId, UIA_ComboBoxControlTypeId, UIA_ListItemControlTypeId, UIA_TabItemControlTypeId, UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId, UIA_DocumentControlTypeId, UIA_TreeItemControlTypeId, UIA_SliderControlTypeId] {
            active = uia.CreateOrCondition(&active, &kind(k)).unwrap();
        }
        let active_visible = uia.CreateAndCondition(&visible, &active).unwrap();
        let texts = uia.CreateAndCondition(&visible, &kind(UIA_TextControlTypeId)).unwrap();
        let everything = uia.CreateTrueCondition().unwrap();
        let measure = |name: &str, props: &[UIA_PROPERTY_ID], full: bool, cond: &IUIAutomationCondition| {
            let req = request(props, full, TreeScope_Element);
            let (mut times, mut n) = (Vec::new(), 0);
            for _ in 0..9 {
                let b = Instant::now();
                let root = uia.ElementFromHandle(window).unwrap();
                n = root.FindAllBuildCache(TreeScope_Subtree, cond, &req).and_then(|a| a.Length()).unwrap_or(-1);
                times.push(b.elapsed().as_secs_f64() * 1000.0);
            }
            show(name, times, n.max(0) as usize);
        };
        measure("as it is now: visible and useful, 17 facts", ALL, true, &useful);
        measure("visible and useful, 17 facts, no live elements", ALL, false, &useful);
        measure("visible and useful, 7 facts, no patterns", NO_PATTERNS, true, &useful);
        measure("visible and useful, 5 facts", FEW, true, &useful);
        measure("visible and useful, 5 facts, no live elements", FEW, false, &useful);
        measure("visible, 17 facts", ALL, true, &visible);
        measure("only what can be pressed or filled, 17 facts", ALL, true, &active_visible);
        measure("only texts, 5 facts", FEW, true, &texts);
        measure("only texts, 5 facts, no live elements", FEW, false, &texts);
        measure("everything, 3 facts", &FEW[..3], false, &everything);
        // The whole tree in one answer.
        for (name, props, full) in [("tree in one go, 17 facts", ALL, true), ("tree in one go, 17 facts, no live elements", ALL, false), ("tree in one go, 5 facts, no live elements", FEW, false)] {
            let req = request(props, full, TreeScope_Subtree);
            req.SetTreeFilter(&useful).unwrap();
            let (mut times, mut n) = (Vec::new(), 0usize);
            for _ in 0..9 {
                let b = Instant::now();
                let root = uia.ElementFromHandleBuildCache(window, &req).unwrap();
                fn count(e: &IUIAutomationElement) -> usize { unsafe { let Ok(kids) = e.GetCachedChildren() else { return 1 }; 1 + (0..kids.Length().unwrap_or(0)).filter_map(|i| kids.GetElement(i).ok()).map(|k| count(&k)).sum::<usize>() } }
                n = count(&root);
                times.push(b.elapsed().as_secs_f64() * 1000.0);
            }
            show(name, times, n);
        }
        // From the page itself, without the browser's own frame.
        if let Ok(doc) = uia.ElementFromHandle(window).and_then(|r| r.FindFirst(TreeScope_Subtree, &kind(UIA_DocumentControlTypeId))) {
            let req = request(ALL, true, TreeScope_Element);
            let (mut times, mut n) = (Vec::new(), 0);
            for _ in 0..9 { let b = Instant::now(); n = doc.FindAllBuildCache(TreeScope_Subtree, &useful, &req).and_then(|a| a.Length()).unwrap_or(-1); times.push(b.elapsed().as_secs_f64() * 1000.0); }
            show("from the page on, visible and useful, 17 facts", times, n.max(0) as usize);
        }
    }
    let _ = child.kill();
}
