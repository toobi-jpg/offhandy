//! The controls of a window as UI Automation sees them.

use super::desk::{exists, is_chrome, is_chromium, pid_of};
use crate::engine::run::Stop;
use crate::engine::text::{has, norm, number_text, quote, value};
use crate::engine::win::pages_in;
use std::iter::successors;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{Error, Interface, Result, BSTR, HRESULT};
use windows::Win32::System::Com::{CoCreateInstance, CoIncrementMTAUsage, CLSCTX_INPROC_SERVER, SAFEARRAY};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;

/// UIA_E_ELEMENTNOTAVAILABLE: the window has replaced or closed the control.
pub const GONE: i32 = 0x80040201u32 as i32;

/// UIA_E_TIMEOUT: the program has given no answer in time.
pub const SILENT: HRESULT = HRESULT(0x80131505u32 as i32);

/// What the output says about such a program, and what works in it all the same.
pub const MUTE: &str = "the program tells nothing about its controls now, perhaps until a dialog closes or its work is done; --wait TEXT waits for that, and --look and --click \"X,Y\" still work";

/// So long a program that works through its messages may take for an answer before it counts as silent.
pub const PATIENCE: Duration = Duration::from_millis(500);

/// An answer that takes this long can have only the frame of a window, and would not tell of a password field.
const LATE: Duration = Duration::from_secs(3);

/// After this time UI Automation gives up on a window and answers with the frame: clearly later, because its clock can end a little early.
const GIVES_UP: Duration = Duration::from_millis(3500);

/// The classes of the address bar in Chrome, Edge and Brave, and that of the toolbar of Chrome when it is a web page.
const BARS: [&str; 2] = ["OmniboxViewViews", "BraveOmniboxViewViews"];
const WEB_TOOLBAR: &str = "WebUIToolbarWebView";

/// The names of the types from UIA_ButtonControlTypeId on.
const TYPES: [&str; 41] = [
    "Button",
    "Calendar",
    "CheckBox",
    "ComboBox",
    "Edit",
    "Hyperlink",
    "Image",
    "ListItem",
    "List",
    "Menu",
    "MenuBar",
    "MenuItem",
    "ProgressBar",
    "RadioButton",
    "ScrollBar",
    "Slider",
    "Spinner",
    "StatusBar",
    "Tab",
    "TabItem",
    "Text",
    "ToolBar",
    "ToolTip",
    "Tree",
    "TreeItem",
    "Custom",
    "Group",
    "Thumb",
    "DataGrid",
    "DataItem",
    "Document",
    "SplitButton",
    "Window",
    "Pane",
    "Header",
    "HeaderItem",
    "Table",
    "TitleBar",
    "Separator",
    "SemanticZoom",
    "AppBar",
];

const PROPERTIES: [UIA_PROPERTY_ID; 25] = [
    UIA_NamePropertyId,
    UIA_AutomationIdPropertyId,
    UIA_ControlTypePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_RangeValueMinimumPropertyId,
    UIA_RangeValueMaximumPropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_IsInvokePatternAvailablePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_IsRangeValuePatternAvailablePropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_IsExpandCollapsePatternAvailablePropertyId,
    UIA_IsTextPatternAvailablePropertyId,
    UIA_ClassNamePropertyId,
    UIA_NativeWindowHandlePropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsGridItemPatternAvailablePropertyId,
];

pub struct Uia {
    pub api: IUIAutomation2,
    /// Every look at a control reads all its properties at once: one question to the app instead of twenty.
    pub one: IUIAutomationCacheRequest,
    pub whole: IUIAutomationCacheRequest,
    pub names: IUIAutomationCacheRequest,
    /// Only what tells the parts of a row apart, and without the question whether each belongs to the tree of the controls.
    pub parts: IUIAutomationCacheRequest,
    /// What a row and its cells show. An entry that is not on the screen answers nothing else.
    pub cells: IUIAutomationCacheRequest,
}

// All threads of the engine are in the multi-threaded apartment, where COM objects need no home thread.
unsafe impl Send for Uia {}
unsafe impl Sync for Uia {}

impl Uia {
    fn start() -> Result<Uia> {
        unsafe {
            CoIncrementMTAUsage()?; // puts every thread that knows nothing of COM into that apartment
            let api: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            api.SetAutoSetFocus(false)?; // by default Windows brings the app to the front on every action
            api.SetConnectionTimeout(GIVES_UP.as_millis() as u32)?;
            api.SetTransactionTimeout(20000)?; // on a busy PC a look at a large window can take more than 10 s
            let request = |properties: &[UIA_PROPERTY_ID]| -> Result<_> {
                let request = api.CreateCacheRequest()?;
                for property in properties {
                    request.AddProperty(*property)?;
                }
                Ok(request)
            };
            let whole = request(&PROPERTIES)?;
            whole.SetTreeScope(TreeScope_Subtree)?;
            whole.SetTreeFilter(&api.ControlViewCondition()?)?;
            let parts = request(&[UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_IsGridItemPatternAvailablePropertyId])?;
            parts.SetTreeFilter(&api.RawViewCondition()?)?;
            let cells = request(&[
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_ValueValuePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
                UIA_IsValuePatternAvailablePropertyId,
                UIA_IsSelectionItemPatternAvailablePropertyId,
                UIA_IsGridItemPatternAvailablePropertyId,
            ])?;
            cells.SetTreeScope(TreeScope_Subtree)?;
            cells.SetTreeFilter(&api.RawViewCondition()?)?;
            Ok(Uia { one: request(&PROPERTIES)?, whole, names: request(&PROPERTIES[..3])?, parts, cells, api })
        }
    }

    pub fn is(&self, property: UIA_PROPERTY_ID, value: impl Into<VARIANT>) -> Result<IUIAutomationCondition> {
        unsafe { self.api.CreatePropertyCondition(property, &value.into()) }
    }

    pub fn first(&self, root: &IUIAutomationElement, condition: &IUIAutomationCondition) -> Result<Option<IUIAutomationElement>> {
        found(unsafe { root.FindFirstBuildCache(TreeScope_Descendants, condition, &self.one) })
    }

    /// The address bar of a browser, and whether it is a field of a web page: with some profiles the toolbar of Chrome is one.
    pub fn browser_bar(&self, window: isize) -> Result<Option<(IUIAutomationElement, bool)>> {
        let class = |name: &str| self.is(UIA_ClassNamePropertyId, name);
        let or = |a, b| unsafe { self.api.CreateOrCondition(&a, &b) };
        let (root, bars) = (self.window(window)?, or(class(BARS[0])?, class(BARS[1])?)?);
        let Some(first) = self.first(&root, &or(bars.clone(), class(WEB_TOOLBAR)?)?)? else { return Ok(None) };
        if BARS.contains(&&*unsafe { first.CachedClassName() }?.to_string()) {
            return Ok(Some((first, false)));
        }
        if let Some(bar) = self.first(&first, &self.is(UIA_ControlTypePropertyId, UIA_EditControlTypeId.0)?)? {
            return Ok(Some((bar, true)));
        }
        // only some buttons are in it
        Ok(self.first(&root, &bars)?.map(|bar| (bar, false)))
    }

    /// The web page in a window of Chromium; None while it loads. The toolbar of Chrome can be a web document too, and it is never the page.
    pub fn page(&self, window: isize) -> Result<Option<IUIAutomationElement>> {
        let (root, is) = (self.window(window)?, self.is(UIA_AutomationIdPropertyId, "RootWebArea")?);
        let toolbar = |page: &IUIAutomationElement| {
            let address = unsafe { page.GetCachedPropertyValue(UIA_ValueValuePropertyId) }.and_then(|value| BSTR::try_from(&value));
            // a page of the web needs no look around it
            !address.is_ok_and(|address| address.to_string().starts_with("http")) && is_chrome(window) && in_web_toolbar(page)
        };
        let first = self.first(&root, &is)?;
        if !first.as_ref().is_some_and(toolbar) {
            return Ok(first);
        }
        let every = all(&unsafe { root.FindAllBuildCache(TreeScope_Descendants, &is, &self.one)? })?;
        Ok(every.into_iter().find(|page| !toolbar(page)))
    }

    pub fn window(&self, window: isize) -> Result<IUIAutomationElement> {
        if is_silent(window) {
            return Err(SILENT.into());
        }
        let (asked, root) = (Instant::now(), self.root(window));
        if asked.elapsed() < LATE {
            return root;
        }
        if replies(window) {
            self.root(window)
        } else {
            Err(SILENT.into())
        }
    }

    fn root(&self, window: isize) -> Result<IUIAutomationElement> {
        unsafe { self.api.ElementFromHandle(windows::Win32::Foundation::HWND(window as _)) }
    }

    /// The control and everything in it, in the order of the window. Without what another line shows already: the cells of a row, the columns
    /// under their header, the parts of a scroll bar and of a slider, and the menu of the window behind its icon.
    pub fn everything(&self, root: &IUIAutomationElement) -> Result<Vec<IUIAutomationElement>> {
        let (mut stack, mut out) = (vec![(unsafe { root.BuildUpdatedCache(&self.whole)? }, false)], Vec::new());
        while let Some((e, in_row)) = stack.pop() {
            let kind = kind_of(&e);
            if kind == "ScrollBar" || kind == "MenuBar" && unsafe { e.CachedAutomationId() }.is_ok_and(|id| id == "SystemMenuBar") {
                continue;
            }
            let inner = if kind == "Slider" { Vec::new() } else { children(&e) };
            let row = is_row(&e, kind, &inner);
            if !in_row || row || !is_cell(&e, kind) {
                out.push(e);
            }
            stack.extend(inner.into_iter().rev().map(|e| (e, row || in_row)));
        }
        Ok(out)
    }
}

pub fn uia() -> std::result::Result<&'static Uia, Stop> {
    static UIA: OnceLock<Uia> = OnceLock::new();
    if let Some(uia) = UIA.get() {
        return Ok(uia);
    }
    let new = Uia::start().map_err(|e| Stop::Fail(format!("FAILED: UI Automation of Windows did not start: {e}")))?;
    Ok(UIA.get_or_init(|| new))
}

/// The programs that have been asked for an answer and have not given one, and since when.
static ASKED: Mutex<Vec<(u32, Instant)>> = Mutex::new(Vec::new());

/// Whether the program of this window is known to give no answer. Qt gives none while a dialog is open that it has opened inside a call of UI
/// Automation, in none of its windows, and each question would wait for 3 to 20 s.
pub fn is_silent(window: isize) -> bool {
    let pid = pid_of(window);
    ASKED.lock().unwrap().iter().any(|(asked, since)| *asked == pid && since.elapsed() > PATIENCE)
}

/// Asks the program of this window for an answer. When none comes in time, a thread goes on asking, and the program is silent until it answers.
pub fn replies(window: isize) -> bool {
    let (began, (done, answer)) = (Instant::now(), channel());
    ASKED.lock().unwrap().push((pid_of(window), began));
    thread::spawn(move || {
        while exists(window) {
            let asked = Instant::now();
            let _ = uia().map(|uia| uia.root(window));
            if asked.elapsed() < LATE {
                break; // also an error is an answer
            }
            thread::sleep(Duration::from_millis(50));
        }
        ASKED.lock().unwrap().retain(|(_, since)| *since != began);
        let _ = done.send(());
    });
    answer.recv_timeout(PATIENCE).is_ok()
}

/// UI Automation answers "nothing found" with success and an empty pointer.
pub fn found<T>(answer: Result<T>) -> Result<Option<T>> {
    match answer {
        Ok(found) => Ok(Some(found)),
        Err(e) if e.code().is_ok() => Ok(None),
        Err(e) => Err(e),
    }
}

/// The controls of such a toolbar are like those of any page. Only what stands around them tells it.
fn in_web_toolbar(e: &IUIAutomationElement) -> bool {
    let Ok(uia) = uia() else { return false };
    let Ok(walker) = (unsafe { uia.api.RawViewWalker() }) else { return false };
    let around = |e: &IUIAutomationElement| found(unsafe { walker.GetParentElementBuildCache(e, &uia.one) }).ok().flatten();
    let is = |e: IUIAutomationElement| unsafe { e.CachedClassName() }.is_ok_and(|class| class == WEB_TOOLBAR);
    successors(around(e), around).take(30).any(is)
}

fn kind_of(e: &IUIAutomationElement) -> &'static str {
    let kind = unsafe { e.CachedControlType() }.map_or(-1, |t| t.0 - UIA_ButtonControlTypeId.0);
    TYPES.get(kind as usize).unwrap_or(&"?")
}

fn cached(e: &IUIAutomationElement, property: UIA_PROPERTY_ID) -> bool {
    unsafe { e.GetCachedPropertyValue(property) }.is_ok_and(|value| bool::try_from(&value).unwrap_or(false))
}

/// What a look at the whole control has found directly in it.
fn children(e: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
    found(unsafe { e.GetCachedChildren() }).ok().flatten().and_then(|children| all(&children).ok()).unwrap_or_default()
}

/// Whether it is a row, which one line shows with all its cells: an entry that can be chosen, or one with cells of a table. In a page an entry
/// of a list can hold a whole article, so there only the rows of tables count.
fn is_row(e: &IUIAutomationElement, kind: &str, inner: &[IUIAutomationElement]) -> bool {
    let grid = |e: &IUIAutomationElement| cached(e, UIA_IsGridItemPatternAvailablePropertyId);
    match kind {
        "ListItem" | "TreeItem" | "DataItem" if cached(e, UIA_IsSelectionItemPatternAvailablePropertyId) && !grid(e) => true,
        "ListItem" | "DataItem" | "Custom" if inner.iter().any(grid) => !grid(e),
        // the row that has only the names of the columns
        "Header" | "Custom" => !inner.is_empty() && inner.iter().all(|e| matches!(kind_of(e), "Header" | "HeaderItem")),
        _ => false,
    }
}

/// Whether a part of a row only shows something. What can be used there, as a button or a checkbox, has a line of its own.
fn is_cell(e: &IUIAutomationElement, kind: &str) -> bool {
    matches!(kind, "Text" | "Image" | "Header" | "HeaderItem" | "Thumb" | "Custom" | "Group" | "Pane" | "DataItem" | "Separator")
        || kind == "Edit" && (cached(e, UIA_IsGridItemPatternAvailablePropertyId) || cached(e, UIA_ValueIsReadOnlyPropertyId))
        // the button that opens a branch of a tree: its state is that of the entry
        || kind == "Button" && cached(e, UIA_IsTogglePatternAvailablePropertyId) && unsafe { e.CachedName() }.is_ok_and(|name| name.is_empty())
}

/// What the cells in this row show, one text for each cell.
fn cells_of(inner: &[IUIAutomationElement], header: bool, out: &mut Vec<String>) {
    for e in inner {
        let kind = kind_of(e);
        let name = || unsafe { e.CachedName() }.unwrap_or_default().to_string();
        if header {
            if !name().is_empty() {
                out.push(name());
            }
        } else if kind == "Text" {
            out.push(name());
        } else if is_cell(e, kind) && !matches!(kind, "Image" | "Header" | "HeaderItem" | "Thumb" | "Separator" | "Button") {
            let value = || BSTR::try_from(&unsafe { e.GetCachedPropertyValue(UIA_ValueValuePropertyId) }.unwrap_or_default());
            if cached(e, UIA_IsValuePatternAvailablePropertyId) {
                out.push(value().unwrap_or_default().to_string()); // the name can be that of the column
            } else if cached(e, UIA_IsGridItemPatternAvailablePropertyId) && !name().is_empty() {
                out.push(name());
            } else {
                cells_of(&children(e), false, out);
            }
        }
    }
}

pub fn all(array: &IUIAutomationElementArray) -> Result<Vec<IUIAutomationElement>> {
    unsafe { (0..array.Length()?).map(|i| array.GetElement(i)).collect() }
}

/// The limits of a number. A field without any says the smallest and the largest number that there is, with 309 digits each.
fn limits(from: f64, to: f64) -> String {
    if from.abs().max(to.abs()) < 1e15 {
        format!(" ({} to {})", number_text(from), number_text(to))
    } else {
        String::new()
    }
}

impl From<Error> for Stop {
    /// Reading failed. What acts on a control goes through `App::act`.
    fn from(error: Error) -> Stop {
        Stop::Lost(match error.code().0 {
            code if code == GONE || code >= 0 => "the window has replaced the control".into(),
            code if code == SILENT.0 => format!("no answer from the window ({MUTE})"),
            code => format!("no answer from the window ({code:#x})"),
        })
    }
}

#[derive(Clone)]
pub struct Control {
    pub e: IUIAutomationElement,
    pub window: isize,
    pub kind: &'static str,
    /// The name, or the id of a control without one.
    pub name: String,
    pub named: bool,
    /// What the cells of a row show, or the names of the columns in a header.
    pub cells: Vec<String>,
    /// The name of the row is that of its first cell, because its program calls all rows the same or by their number.
    by_cell: bool,
}

unsafe impl Send for Control {}

const UNUSED: [&str; 7] = ["Group", "Pane", "Text", "Image", "Custom", "Document", "DataItem"];
const SETTABLE: [&str; 7] = ["Slider", "CheckBox", "ComboBox", "Edit", "Spinner", "RadioButton", "Document"];

impl Control {
    pub fn new(e: IUIAutomationElement, window: isize) -> Control {
        let (name, kind) = (unsafe { e.CachedName() }.unwrap_or_default().to_string(), kind_of(&e));
        let named = !name.is_empty();
        let name = if named { name } else { unsafe { e.CachedAutomationId() }.unwrap_or_default().to_string() };
        let mut c = Control { e, window, kind, name, named, cells: Vec::new(), by_cell: false };
        if matches!(kind, "ListItem" | "TreeItem" | "DataItem" | "Custom" | "Header") {
            c.read_cells();
        }
        c
    }

    fn read_cells(&mut self) {
        let inner = children(&self.e);
        if !is_row(&self.e, self.kind, &inner) {
            return;
        }
        let header = inner.iter().all(|e| matches!(kind_of(e), "Header" | "HeaderItem")) && !inner.is_empty();
        cells_of(&inner, header, &mut self.cells);
        let table = inner.iter().any(|e| cached(e, UIA_IsGridItemPatternAvailablePropertyId));
        if header {
            let mut names = std::mem::take(&mut self.cells).into_iter();
            (self.kind, self.name) = ("Header", names.next().unwrap_or_default());
            (self.named, self.cells) = (!self.name.is_empty(), names.collect());
            return;
        }
        if !table {
            self.cells.retain(|cell| !cell.trim().is_empty());
        }
        let own = norm(&self.name);
        if self.cells.first().is_some_and(|cell| norm(cell) == own) {
            self.cells.remove(0);
            self.by_cell = true;
        } else if (table || !self.named) && self.cells.iter().all(|cell| !own.contains(&norm(cell)) || cell.trim().is_empty()) {
            self.name_by_cell();
        }
    }

    /// A row whose own name is in none of its cells.
    pub fn name_is_apart(&self) -> bool {
        !self.by_cell && self.is_row() && !self.cells.is_empty()
    }

    /// Calls the row by its first cell that shows something.
    pub fn name_by_cell(&mut self) {
        if let Some(at) = self.cells.iter().position(|cell| !cell.trim().is_empty()) {
            (self.name, self.named, self.by_cell) = (self.cells[at].clone(), true, true);
            if at == 0 {
                self.cells.remove(0); // else each cell stays under its column
            }
        }
    }

    /// Whether it is of the kind that the caller has named, if any.
    pub fn is_a(&self, kind: &str) -> bool {
        kind.is_empty() || self.kind.eq_ignore_ascii_case(kind)
    }

    /// A row of a list, a table or a tree.
    pub fn is_row(&self) -> bool {
        matches!(self.kind, "ListItem" | "TreeItem" | "DataItem") && self.selectable() || self.drawn_row()
    }

    /// A row of a table that its program draws itself, as in Windows Forms. It can be chosen only by the older interface for screen readers.
    pub fn drawn_row(&self) -> bool {
        matches!(self.kind, "Custom" | "DataItem")
            && !self.selectable()
            && (self.by_cell || !self.cells.is_empty())
            && !is_chromium(self.window)
    }

    /// The row that this is, or that it is a part of, with its cells.
    pub fn row(&self) -> Option<Control> {
        let (uia, mut e) = (uia().ok()?, self.e.clone());
        let walker = unsafe { uia.api.ControlViewWalker() }.ok()?;
        for _ in 0..5 {
            match kind_of(&e) {
                "ListItem" | "TreeItem" | "DataItem" | "Custom" if !cached(&e, UIA_IsGridItemPatternAvailablePropertyId) => {
                    let whole = Control::new(unsafe { e.BuildUpdatedCache(&uia.whole) }.ok()?, self.window);
                    if whole.is_row() {
                        return Some(whole);
                    }
                }
                "List" | "DataGrid" | "Table" | "Tree" | "Window" => break,
                _ => {}
            }
            e = found(unsafe { walker.GetParentElementBuildCache(&e, &uia.parts) }).ok()??;
        }
        None
    }

    /// Whether its name, or a cell of the row, is this text or has it from the start of a word.
    pub fn shows(&self, text: &str, whole: bool) -> bool {
        let fits = |shown: &String| if whole { norm(shown) == norm(text) } else { has(text, shown) };
        fits(&self.name) || self.cells.iter().any(fits)
    }

    /// Whether this row, which has the text, is the same as the one that a search for the text has found. The rest of its cells can have
    /// changed, and one of the two can be called by its first cell. When it has the text only as a part, no other row of the long lists has it
    /// better, so the same control is enough: the rest of its name can change too.
    pub fn is_still(&self, found: &Control, text: &str) -> bool {
        let name = |c: &Control, other: &Control| {
            let mut c = c.clone();
            if other.by_cell && c.name_is_apart() {
                c.name_by_cell();
            }
            c.name
        };
        let whole = self.shows(text, true);
        (self.kind, name(self, found), whole) == (found.kind, name(found, self), found.shows(text, true))
            || !whole && self.shows(text, false) && self.runtime_id() == found.runtime_id()
    }

    /// For --list: its name, its state and its cells as one text.
    pub fn words(&self) -> String {
        norm(&format!("{} {} {}", self.name, self.state(), self.cells.join(" ")))
    }

    fn get<T: for<'a> TryFrom<&'a VARIANT>>(&self, property: UIA_PROPERTY_ID) -> Option<T> {
        T::try_from(&unsafe { self.e.GetCachedPropertyValue(property) }.ok()?).ok()
    }

    pub fn is(&self, property: UIA_PROPERTY_ID) -> bool {
        self.get(property).unwrap_or(false)
    }

    fn real(&self, property: UIA_PROPERTY_ID) -> f64 {
        self.get(property).unwrap_or(0.0)
    }

    fn text(&self, property: UIA_PROPERTY_ID) -> String {
        self.get::<BSTR>(property).unwrap_or_default().to_string()
    }

    /// A property as it is at this moment, not as it was at the last look.
    pub fn now<T: for<'a> TryFrom<&'a VARIANT>>(&self, property: UIA_PROPERTY_ID) -> Result<Option<T>> {
        Ok(T::try_from(&unsafe { self.e.GetCurrentPropertyValue(property)? }).ok())
    }

    /// Also an entry of a long list that is not on the screen, because it does not answer to that.
    pub fn enabled(&self) -> bool {
        self.get(UIA_IsEnabledPropertyId).unwrap_or(true)
    }

    /// Also when the app gives no answer to that. One that the window has replaced is what it was: no step can do anything with it.
    pub fn secret(&self) -> bool {
        match self.now::<bool>(UIA_IsPasswordPropertyId) {
            Err(e) if e.code().0 == GONE => self.get(UIA_IsPasswordPropertyId) != Some(false),
            answer => answer.ok().flatten() != Some(false),
        }
    }

    /// Whether it was a password field when the control was read.
    pub fn read_as_secret(&self) -> bool {
        self.is(UIA_IsPasswordPropertyId)
    }

    pub fn invokable(&self) -> bool {
        self.is(UIA_IsInvokePatternAvailablePropertyId)
    }

    pub fn toggles(&self) -> bool {
        self.is(UIA_IsTogglePatternAvailablePropertyId)
    }

    pub fn selectable(&self) -> bool {
        self.is(UIA_IsSelectionItemPatternAvailablePropertyId)
    }

    pub fn selected(&self) -> bool {
        const SELECTED: i32 = 2; // STATE_SYSTEM_SELECTED
        self.is(UIA_SelectionItemIsSelectedPropertyId)
            || self.drawn_row()
                && self.now::<i32>(UIA_LegacyIAccessibleStatePropertyId).is_ok_and(|state| state.unwrap_or(0) & SELECTED != 0)
    }

    pub fn expands(&self) -> bool {
        self.is(UIA_IsExpandCollapsePatternAvailablePropertyId)
    }

    /// 0 closed, 1 open, 2 partly open, 3 without anything to open.
    pub fn open_state(&self) -> i32 {
        self.get(UIA_ExpandCollapseExpandCollapseStatePropertyId).unwrap_or(0)
    }

    pub fn takes_value(&self) -> bool {
        self.is(UIA_IsValuePatternAvailablePropertyId) && !self.is(UIA_ValueIsReadOnlyPropertyId)
    }

    pub fn offscreen(&self) -> bool {
        self.is(UIA_IsOffscreenPropertyId)
    }

    pub fn id(&self) -> String {
        self.text(UIA_AutomationIdPropertyId)
    }

    pub fn class(&self) -> String {
        self.text(UIA_ClassNamePropertyId)
    }

    /// The window of its own that a classic control has, or 0.
    pub fn own_window(&self) -> isize {
        self.get::<i32>(UIA_NativeWindowHandlePropertyId).unwrap_or(0) as isize
    }

    /// "Win32", "WinForm", "WPF", "Chrome", "Qt" ...; empty for a part of a classic control.
    pub fn framework(&self) -> String {
        unsafe { self.e.CurrentFrameworkId() }.unwrap_or_default().to_string()
    }

    pub fn rect(&self) -> Option<[i32; 4]> {
        let r = unsafe { self.e.CachedBoundingRectangle() }.ok()?;
        (r.right > r.left && r.bottom > r.top).then_some([r.left, r.top, r.right, r.bottom])
    }

    pub fn ranged(&self) -> bool {
        self.is(UIA_IsRangeValuePatternAvailablePropertyId)
            && self.real(UIA_RangeValueMaximumPropertyId) > self.real(UIA_RangeValueMinimumPropertyId)
    }

    pub fn state(&self) -> String {
        self.words_or_text().unwrap_or_else(|text| text)
    }

    /// The text in a field or a document, but not in one for passwords.
    pub fn text_in(&self) -> String {
        let text = || unsafe { self.pattern::<IUIAutomationTextPattern>(UIA_TextPatternId)?.DocumentRange()?.GetText(-1) };
        match self.state() {
            state if state.is_empty() && !self.secret() => text().unwrap_or_default().to_string(),
            state => state,
        }
    }

    /// What it shows: words of Offhandy, as On or selected, or a text of the app.
    fn words_or_text(&self) -> std::result::Result<String, String> {
        if self.is(UIA_IsPasswordPropertyId) {
            return Ok("(password)".into());
        }
        if self.toggles() {
            return Ok(["Off", "On", "Mixed"][self.get::<i32>(UIA_ToggleToggleStatePropertyId).unwrap_or(0).clamp(0, 2) as usize].into());
        }
        let number = self.real(UIA_RangeValueValuePropertyId);
        if self.ranged() || self.is(UIA_IsRangeValuePatternAvailablePropertyId) && number != 0.0 {
            return Ok(number_text(number));
        }
        let value = if self.is(UIA_IsValuePatternAvailablePropertyId) { self.text(UIA_ValueValuePropertyId) } else { String::new() };
        if !value.is_empty() && (SETTABLE.contains(&self.kind) || norm(&value) != norm(&self.name)) {
            return Err(value);
        }
        if self.kind == "TreeItem" && self.expands() && self.open_state() < 3 {
            let open = if self.open_state() == 0 { "closed" } else { "open" };
            return Ok(if self.selected() { format!("{open}, selected") } else { open.into() });
        }
        if self.selectable() || self.drawn_row() {
            return Ok(if self.selected() { "selected".into() } else { String::new() });
        }
        if self.kind == "ComboBox" {
            let chosen = self
                .pattern::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
                .and_then(|p| unsafe { p.GetCurrentSelection()?.GetElement(0)?.CurrentName() });
            return Err(chosen.unwrap_or_default().to_string());
        }
        Ok(String::new())
    }

    /// Its name in quotation marks, for the output.
    pub fn quoted(&self) -> String {
        quote(&self.name, 120)
    }

    /// The same for the output: a text of the app in quotation marks.
    pub fn shown(&self, longest: usize) -> String {
        self.words_or_text().unwrap_or_else(|text| if text.is_empty() { text } else { value(&text, longest) })
    }

    pub fn line(&self, longest: usize) -> String {
        let state = match self.shown(longest) {
            state if state.is_empty() => state,
            state => {
                let limits = if self.ranged() {
                    limits(self.real(UIA_RangeValueMinimumPropertyId), self.real(UIA_RangeValueMaximumPropertyId))
                } else if self.class().to_lowercase().contains("trackbar") {
                    " (percent)".into()
                } else {
                    String::new()
                };
                format!(" = {state}{limits}")
            }
        };
        let (name, cell) = if longest <= 120 { (90, 60) } else { (longest, longest) };
        let cells: String = self.cells.iter().map(|text| format!(" | {}", value(text, cell))).collect();
        let disabled = if self.enabled() || self.kind == "Header" { "" } else { " (disabled)" };
        format!("{} {}{state}{disabled}{cells}", self.kind, quote(&self.name, name))
    }

    pub fn can_click(&self) -> bool {
        self.enabled() && (self.invokable() || self.selectable() || self.toggles() || self.expands() || self.drawn_row())
    }

    pub fn can_set(&self) -> bool {
        self.enabled()
            && (SETTABLE.contains(&self.kind) || self.kind == "Button" && self.toggles()) // a switch of the Windows settings is a button
            && (self.toggles()
                || self.ranged()
                || self.selectable()
                || self.kind == "ComboBox" && self.expands()
                || self.takes_value()
                    && (!matches!(self.kind, "Slider" | "ComboBox")
                        || !self.text(UIA_ValueValuePropertyId).is_empty()
                        || self.class().to_lowercase().contains("combobox")))
    }

    pub fn can_type(&self) -> bool {
        self.enabled()
            && matches!(self.kind, "Edit" | "ComboBox" | "Document" | "Spinner")
            && !self.is(UIA_ValueIsReadOnlyPropertyId)
            && !self.only_list()
    }

    /// A drop-down of a page in which nobody can type. Keys would change it: a letter takes the first entry with it.
    pub fn only_list(&self) -> bool {
        self.kind == "ComboBox" && is_chromium(self.window) && !self.is(UIA_IsTextPatternAvailablePropertyId) && self.expands()
    }

    pub fn can_use(&self) -> bool {
        !UNUSED.contains(&self.kind) && (self.can_click() || self.can_set() || self.can_type())
    }

    /// Whether it is a button for a digit, as on a number pad: "Digit 5", or one that shows only that, perhaps with the letters of a phone. The name can
    /// be a word for it then: "Five" in Calculator.
    pub fn shows_number(&self) -> bool {
        let is_digits = |text: &str| text.chars().all(char::is_numeric);
        let named = self
            .name
            .split_once(' ')
            .is_some_and(|(word, digit)| word.chars().all(char::is_alphabetic) && digit.chars().count() == 1 && is_digits(digit));
        let texts = || -> Result<Vec<String>> {
            let uia = uia().map_err(|_| SILENT)?;
            let (walker, mut texts) = (unsafe { uia.api.RawViewWalker()? }, Vec::new());
            let mut inner = found(unsafe { walker.GetFirstChildElementBuildCache(&self.e, &uia.names) })?;
            while let Some(e) = inner {
                inner = found(unsafe { walker.GetNextSiblingElementBuildCache(&e, &uia.names) })?;
                texts.push(Control::new(e, self.window).name.trim().to_string());
            }
            texts.retain(|text| !text.is_empty());
            Ok(texts)
        };
        let shows = || {
            let (digits, letters): (Vec<_>, Vec<_>) = texts().unwrap_or_default().into_iter().partition(|text| is_digits(text));
            !digits.is_empty() && letters.iter().all(|text| text.chars().count() <= 4)
        };
        self.kind == "Button" && (named || shows())
    }

    /// Whether the app says that it can be used now, but not how: a button that no call of UI Automation can press.
    pub fn is_mute(&self) -> bool {
        self.enabled() && !UNUSED.contains(&self.kind) && !self.can_use()
    }

    /// It with all that is in it, as it is now.
    pub fn whole(&self) -> std::result::Result<Control, Stop> {
        Ok(Control::new(self.read(&uia()?.whole)?, self.window))
    }

    fn read(&self, what: &IUIAutomationCacheRequest) -> Result<IUIAutomationElement> {
        if is_silent(self.window) {
            return Err(SILENT.into());
        }
        let read = unsafe { self.e.BuildUpdatedCache(what) };
        if read.as_ref().is_err_and(|e| e.code() == SILENT) {
            replies(self.window); // so that the next question need not wait
        }
        read
    }

    pub fn fresh(&self) -> std::result::Result<Control, Stop> {
        // a branch of a tree can hold thousands of entries
        let row = (self.by_cell || !self.cells.is_empty()) && self.kind != "TreeItem";
        let mut c = if row { self.whole()? } else { Control::new(self.read(&uia()?.one)?, self.window) };
        if self.kind == "TreeItem" {
            c.cells = self.cells.clone();
        } else if self.by_cell && !c.by_cell {
            c.name_by_cell();
        }
        Ok(c)
    }

    /// Not the address bar of the browser.
    pub fn in_page(&self) -> bool {
        is_chromium(self.window) && self.class() != "Textfield" && self.framework() == "Chrome" && !self.is_browser_bar()
    }

    pub fn is_browser_bar(&self) -> bool {
        is_chromium(self.window) && (BARS.contains(&&*self.class()) || self.in_web_toolbar())
    }

    pub fn in_web_toolbar(&self) -> bool {
        pages_in(self.window).len() > 1 && in_web_toolbar(&self.e)
    }

    /// The button that opens the list of a drop-down field.
    pub fn is_arrow(&self) -> bool {
        self.kind == "Button" && self.around().is_some_and(|field| field.kind == "ComboBox")
    }

    /// The control that this one is in.
    pub fn around(&self) -> Option<Control> {
        let uia = uia().ok()?;
        let around = unsafe { uia.api.ControlViewWalker().ok()?.GetParentElementBuildCache(&self.e, &uia.one) }.ok()?;
        Some(Control::new(around, self.window))
    }

    /// Whether a line break can be a part of its text, as far as the page says so.
    pub fn several_lines(&self) -> bool {
        !unsafe { self.e.CurrentAriaProperties() }.unwrap_or_default().to_string().contains("multiline=false")
    }

    /// A button of the window itself or of a tab, as "Close". No name means one of these.
    pub fn of_frame(&self) -> bool {
        let class = self.class();
        if is_chromium(self.window) {
            return class.ends_with("CaptionButton") || class.ends_with("TabCloseButton");
        }
        class.is_empty() && matches!(self.id().as_str(), "Close" | "Minimize-Restore" | "Maximize-Restore" | "Minimize" | "Maximize")
    }

    pub fn pattern<T: Interface>(&self, pattern: UIA_PATTERN_ID) -> Result<T> {
        unsafe { self.e.GetCurrentPatternAs(pattern) }
    }

    /// What the app calls this control: the same for as long as the control is there.
    pub fn runtime_id(&self) -> Arc<str> {
        unsafe fn numbers(array: *mut SAFEARRAY) -> Result<Vec<i32>> {
            let read = || {
                let (count, mut data) = (SafeArrayGetUBound(array, 1)? + 1, std::ptr::null_mut());
                SafeArrayAccessData(array, &mut data)?;
                let numbers = if count > 0 && !data.is_null() {
                    std::slice::from_raw_parts(data as *const i32, count as usize).to_vec()
                } else {
                    Vec::new()
                };
                SafeArrayUnaccessData(array)?;
                Ok(numbers)
            };
            let numbers = read();
            SafeArrayDestroy(array)?;
            numbers
        }
        let id = unsafe { self.e.GetRuntimeId().and_then(|array| numbers(array)) }.unwrap_or_default();
        if id.is_empty() {
            // no answer: then it is the same as no other control
            return format!("{:p}", self.e.as_raw()).into();
        }
        id.iter().map(i32::to_string).collect::<Vec<_>>().join(".").into()
    }
}

#[cfg(test)]
mod tests {
    use super::limits;

    #[test]
    fn only_real_limits_are_told() {
        assert_eq!(limits(0.0, 100.0), " (0 to 100)");
        assert_eq!(limits(-0.5, 1e6), " (-0.5 to 1000000)");
        assert_eq!(limits(f64::MIN, f64::MAX), "");
        assert_eq!(limits(0.0, f64::MAX), "");
    }
}
