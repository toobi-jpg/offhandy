//! The page of a session: its controls, when it is quiet, and real mouse and key events for it.

use crate::engine::app::desk::minimized;
use crate::engine::cdp::{taken, Chrome, Document, Fault, Link, State};
use crate::engine::run::{Run, Stop};
use crate::engine::text::{digits, norm, number_text, quote, value};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Control {
    pub sid: Arc<str>,
    pub document: Arc<str>,
    pub context: i64,
    pub node: i64,
    pub kind: &'static str,
    pub name: String,
    /// False when the name is only the id of the element.
    pub named: bool,
    pub value: String,
    pub disabled: bool,
    pub readonly: bool,
    pub editable: bool,
    pub secret: bool,
    pub on: Option<&'static str>,
    pub selected: Option<bool>,
    pub open: Option<bool>,
    pub range: Option<(f64, f64)>,
    /// A plain <select>.
    pub plain_list: bool,
    /// The plain <select> that this entry belongs to.
    pub list: Option<i64>,
    /// The element of the table row that it stands in, and a number that all in the same cell have. 0: it is the row itself.
    pub row: Option<(i64, usize)>,
    /// A text that the value of the editor around it holds too.
    pub told: bool,
    /// How many elements are around it. What stands in it comes right after it and has more.
    pub depth: usize,
}

impl Control {
    pub fn key(&self) -> (Arc<str>, i64) {
        (self.document.clone(), self.node)
    }

    /// Its state or its value, as the output has it. "" when it has none.
    pub fn state(&self, longest: usize) -> String {
        match (self.secret, self.on, self.selected) {
            (true, ..) => "(password)".into(),
            (_, Some(on), _) => on.into(),
            _ if !self.value.is_empty() => value(&self.value, longest),
            (.., Some(true)) => "selected".into(),
            _ => String::new(),
        }
    }

    /// Its name in quotation marks.
    pub fn title(&self) -> String {
        quote(&self.name, 90)
    }

    pub fn line(&self, longest: usize) -> String {
        let state = match self.state(longest) {
            s if s.is_empty() => s,
            s => {
                let real = self.range.filter(|(low, high)| low.abs().max(high.abs()) < 1e15); // the smallest and the largest number are none
                let limits = real.map(|(low, high)| format!(" ({} to {})", number_text(low), number_text(high)));
                format!(" = {s}{}", limits.unwrap_or_default())
            }
        };
        let name = quote(&self.name, if longest <= 120 { 90 } else { longest });
        format!("{} {name}{state}{}", self.kind, if self.disabled { " (disabled)" } else { "" })
    }

    pub fn can_click(&self) -> bool {
        const KINDS: [&str; 9] =
            ["Button", "Hyperlink", "MenuItem", "TabItem", "RadioButton", "CheckBox", "ComboBox", "TreeItem", "ListItem"];
        !self.disabled
            && (KINDS.contains(&self.kind) && (self.kind != "ListItem" || self.selected.is_some())
                || self.open.is_some()
                || self.kind == "Edit" && !self.editable) // a field for a colour or a date
    }

    pub fn can_set(&self) -> bool {
        !self.disabled
            && (self.on.is_some()
                || matches!(self.kind, "Slider" | "RadioButton" | "ComboBox")
                || matches!(self.kind, "Edit" | "Spinner") && !self.readonly)
    }

    pub fn can_type(&self) -> bool {
        !self.disabled && self.editable && !self.readonly && matches!(self.kind, "Edit" | "ComboBox" | "Spinner")
    }

    /// Whether a list shows what stands in it, whatever role the page gives it: then it has to be known whether that is a password.
    pub fn shows_text(&self) -> bool {
        // an editor has a text for each piece of what stands in it, and none of them is a field
        self.editable && self.kind != "Text" || !self.value.is_empty() && !matches!(self.kind, "Hyperlink" | "Document")
    }

    pub fn can_use(&self) -> bool {
        !matches!(self.kind, "Group" | "Pane" | "Text" | "Image" | "Document" | "DataItem")
            && (self.can_click() || self.can_set() || self.can_type())
    }
}

/// The names that Windows has for the kinds of controls, which the steps and the notes of earlier sessions use.
fn kind_of(role: &str) -> &'static str {
    match role {
        "RootWebArea" | "Iframe" | "document" | "article" => "Document",
        "button" | "DisclosureTriangle" | "DisclosureTriangleGrouped" | "PopUpButton" => "Button",
        "link" => "Hyperlink",
        "textbox" | "searchbox" | "Date" | "DateTime" | "InputTime" | "ColorWell" => "Edit",
        "combobox" => "ComboBox",
        "checkbox" | "switch" => "CheckBox",
        "radio" => "RadioButton",
        "menuitem" | "menuitemcheckbox" | "menuitemradio" => "MenuItem",
        "tab" => "TabItem",
        "option" | "listitem" => "ListItem",
        "treeitem" => "TreeItem",
        "row" | "cell" | "gridcell" | "columnheader" | "rowheader" => "DataItem",
        "slider" => "Slider",
        "spinbutton" => "Spinner",
        "progressbar" | "meter" => "ProgressBar",
        "heading" | "StaticText" | "caption" | "alert" => "Text",
        "image" | "img" | "Canvas" => "Image",
        "dialog" | "alertdialog" => "Window",
        "list" | "listbox" => "List",
        "tablist" => "Tab",
        "tree" => "Tree",
        "table" => "Table",
        "grid" | "treegrid" => "DataGrid",
        "menu" => "Menu",
        "menubar" => "MenuBar",
        "toolbar" => "ToolBar",
        "tooltip" => "ToolTip",
        _ => "Group",
    }
}

/// The accessibility tree of one frame.
struct Part {
    sid: Arc<str>,
    context: i64,
    document: Arc<str>,
    /// The session and the element of the frame in the page around it.
    owner: Option<(Arc<str>, i64)>,
    nodes: Vec<Value>,
    places: HashMap<String, usize>,
}

/// A page around a frame of another site: its session, the element of the frame there, and where that page begins.
type Outside = (String, i64, [f64; 2]);

/// What the controls around a node mean for it.
#[derive(Clone, Copy, Default)]
struct Around {
    /// Texts here are the name or the value of the control around them.
    leaf: bool,
    /// The control around it whose name can hold its text.
    named: Option<usize>,
    list: Option<i64>,
    row: Option<(i64, usize)>,
    rich: bool,
    told: bool,
    depth: usize,
}

struct Walk<'a> {
    parts: &'a [Part],
    /// The nodes that come next, the first one at the end.
    next: Vec<(usize, usize, Around)>,
    out: Vec<Control>,
    /// The number of the last table cell.
    cell: usize,
}

/// The controls of a page in reading order. Without recursion: a page can nest its elements so deep that the engine would end.
fn walk(parts: &[Part]) -> Vec<Control> {
    let mut walk = Walk { parts, next: Vec::new(), out: Vec::new(), cell: 0 };
    if !parts[0].nodes.is_empty() {
        walk.next.push((0, 0, Around::default()));
    }
    for _ in 0..parts.iter().map(|part| part.nodes.len()).sum() {
        let Some((part, at, around)) = walk.next.pop() else { break };
        let from = walk.next.len();
        walk.node(part, at, around);
        walk.next[from..].reverse();
    }
    walk.out
}

impl Walk<'_> {
    fn node(&mut self, part: usize, at: usize, mut around: Around) {
        let here = &self.parts[part];
        let node = &here.nodes[at];
        around.depth += 1;
        if node["ignored"] != true {
            let role = node["role"]["value"].as_str().unwrap_or("");
            if matches!(role, "InlineTextBox" | "ListMarker" | "LineBreak" | "splitter" | "separator" | "scrollbar") {
                return;
            }
            let mut c = control(here, node, role, around);
            match (role, around.row) {
                ("row", _) => around.row = Some((c.node, 0)),
                ("cell" | "gridcell" | "columnheader" | "rowheader", Some((row, _))) => {
                    self.cell += 1;
                    around.row = Some((row, self.cell));
                }
                _ => {}
            }
            (c.row, c.told) = (around.row, around.told && role == "StaticText");
            let inner = role == "StaticText"
                && (around.leaf
                    || c.name.trim().is_empty()
                    || around.named.is_some_and(|i| norm(&self.out[i].name).contains(&norm(&c.name))));
            if matches!(role, "Date" | "DateTime" | "InputTime")
                || c.kind == "Edit" && !around.rich && c.editable && node_text(node, "editable") == "plaintext"
            {
                self.out.push(c); // one field, without its parts
                return;
            }
            if c.plain_list {
                around.list = Some(c.node);
            }
            around.leaf = around.leaf && matches!(c.kind, "Text" | "Group")
                || matches!(
                    c.kind,
                    "Button" | "CheckBox" | "RadioButton" | "TabItem" | "Slider" | "Spinner" | "ProgressBar" | "Image" | "ComboBox"
                )
                || role == "option";
            around.rich |= node_text(node, "editable") == "richtext";
            around.told |= c.kind == "Edit" && !c.value.is_empty();
            // a frame is one whatever role the page gives it
            let inside = self.parts.iter().position(|p| p.owner.as_ref().is_some_and(|(sid, node)| *node == c.node && *sid == here.sid));
            let of_table = c.kind == "DataItem" && c.row.is_some(); // also an empty cell has its place in the row
            if !inner && (c.named || c.can_use() || c.kind == "Document" || of_table) {
                if c.named && !matches!(c.kind, "Document" | "Group" | "Window" | "List" | "Table" | "DataGrid" | "Menu" | "Tree") {
                    around.named = Some(self.out.len());
                }
                self.out.push(c);
            }
            if let Some(inside) = inside {
                if !self.parts[inside].nodes.is_empty() {
                    self.next.push((inside, 0, Around { depth: around.depth, ..Around::default() }));
                }
                return;
            }
        }
        for child in node["childIds"].as_array().into_iter().flatten() {
            if let Some(child) = child.as_str().and_then(|id| here.places.get(id)) {
                self.next.push((part, *child, around));
            }
        }
    }
}

fn first_child_role<'a>(part: &'a Part, node: &Value) -> &'a str {
    let child = node["childIds"][0].as_str().and_then(|id| part.places.get(id));
    child.and_then(|at| part.nodes[*at]["role"]["value"].as_str()).unwrap_or("")
}

fn node_text<'a>(node: &'a Value, property: &str) -> &'a str {
    let all = node["properties"].as_array().map(Vec::as_slice).unwrap_or_default();
    all.iter().find(|p| p["name"] == property).and_then(|p| p["value"]["value"].as_str()).unwrap_or("")
}

fn control(part: &Part, node: &Value, role: &str, around: Around) -> Control {
    let mut c = Control {
        sid: part.sid.clone(),
        document: part.document.clone(),
        context: part.context,
        node: node["backendDOMNodeId"].as_i64().unwrap_or(0),
        kind: kind_of(role),
        name: node["name"]["value"].as_str().unwrap_or("").to_string(),
        value: match &node["value"]["value"] {
            Value::String(text) => text.clone(),
            Value::Number(n) => number_text(n.as_f64().unwrap_or(0.0)),
            _ => String::new(),
        },
        plain_list: role == "combobox" && first_child_role(part, node) == "MenuListPopup",
        list: around.list.filter(|_| role == "option"),
        depth: around.depth,
        ..Control::default()
    };
    let (mut low, mut high, mut focusable, mut rich) = (0.0, 0.0, false, false);
    for p in node["properties"].as_array().into_iter().flatten() {
        let value = &p["value"]["value"];
        let on = || match value.as_str() {
            Some("true") => Some("On"),
            Some("mixed") => Some("Mixed"),
            _ => Some("Off"),
        };
        match p["name"].as_str().unwrap_or("") {
            "disabled" => c.disabled = value == true,
            "readonly" => c.readonly = value == true,
            "focusable" => focusable = value == true,
            "editable" => (c.editable, rich) = (true, value == "richtext"),
            "expanded" => c.open = value.as_bool(),
            "selected" => c.selected = value.as_bool(),
            "checked" if role == "radio" || role == "menuitemradio" => c.selected = Some(value == "true"),
            "checked" | "pressed" => c.on = on(),
            "valuemin" => low = value.as_f64().unwrap_or(0.0),
            "valuemax" => high = value.as_f64().unwrap_or(0.0),
            "url" if matches!(role, "link" | "RootWebArea") => c.value = value.as_str().unwrap_or("").to_string(),
            _ => {}
        }
    }
    if rich && focusable && !around.rich && c.kind == "Group" {
        c.kind = "Edit"; // an editor without a role
    }
    if matches!(c.kind, "Slider" | "Spinner" | "ProgressBar") && high > low {
        c.range = Some((low, high));
    }
    if c.kind == "Button" && !c.value.is_empty() && !c.editable {
        c.name = format!("{}: {}", c.name, c.value); // a field for files
    }
    c.named = !c.name.trim().is_empty();
    c
}

/// The controls of a page when they were read last.
pub struct Tree {
    at: Instant,
    /// So long after the reading it still counts: some changes come without a sign.
    until: Instant,
    of: Arc<str>,
    pub controls: Vec<Control>,
}

pub struct Acted {
    at: Instant,
    quiet: f64,
    cap: f64,
}

/// What the mouse does at a place.
#[derive(Clone, Copy, PartialEq)]
pub enum Press {
    Left,
    Right,
    Double,
}

/// Where a click hits a control, in the page's own pixels.
#[derive(Default)]
pub struct Aim {
    pub x: f64,
    pub y: f64,
    pub rect: [f64; 4],
    /// The element there: the control or something in it.
    pub hit: Option<Control>,
    /// The control itself, and the element of it that a click has to hit.
    pub of: Option<(Control, String)>,
}

/// The keys with a name: the name for the page, the place on the keyboard, the number in Windows and the text that it types.
pub const KEYS: [(&str, &str, &str, u32, &str); 14] = [
    ("enter", "Enter", "Enter", 13, "\r"),
    ("space", " ", "Space", 32, " "),
    ("tab", "Tab", "Tab", 9, ""),
    ("esc", "Escape", "Escape", 27, ""),
    ("backspace", "Backspace", "Backspace", 8, ""),
    ("delete", "Delete", "Delete", 46, ""),
    ("up", "ArrowUp", "ArrowUp", 38, ""),
    ("down", "ArrowDown", "ArrowDown", 40, ""),
    ("left", "ArrowLeft", "ArrowLeft", 37, ""),
    ("right", "ArrowRight", "ArrowRight", 39, ""),
    ("home", "Home", "Home", 36, ""),
    ("end", "End", "End", 35, ""),
    ("pageup", "PageUp", "PageUp", 33, ""),
    ("pagedown", "PageDown", "PageDown", 34, ""),
];

const ALT: u32 = 1;
const CTRL: u32 = 2;
const SHIFT: u32 = 8;

pub struct Key {
    key: String,
    code: String,
    number: u32,
    text: String,
    held: u32,
}

impl Key {
    /// "enter", "ctrl+shift+a" or "f5".
    pub fn of(mut name: &str) -> Option<Key> {
        let mut held = 0;
        while let Some((first, rest)) = name.split_once('+') {
            held |= [("alt", ALT), ("ctrl", CTRL), ("shift", SHIFT)].iter().find(|(name, _)| *name == first)?.1;
            name = rest;
        }
        let mut letters = name.chars();
        let (key, code, number, text) = match (letters.next()?, letters.as_str()) {
            (c @ 'a'..='z', "") => {
                let big = c.to_ascii_uppercase();
                let key = if held & SHIFT > 0 { big } else { c }.to_string();
                (key.clone(), format!("Key{big}"), big as u32, key)
            }
            // with Shift it is another sign on each keyboard
            (c @ '0'..='9', "") if held != SHIFT => (c.to_string(), format!("Digit{c}"), c as u32, c.to_string()),
            ('f', n) if digits(n).is_some_and(|n| (1..=12).contains(&n)) => {
                (name.to_uppercase(), name.to_uppercase(), 111 + digits(n)? as u32, String::new())
            }
            _ => {
                let (_, key, code, number, text) = KEYS.iter().find(|k| k.0 == name)?;
                (key.to_string(), code.to_string(), *number, text.to_string())
            }
        };
        Some(Key { key, code, number, text: if held & (ALT | CTRL) > 0 { String::new() } else { text }, held })
    }

    /// Copy, cut and paste.
    pub fn uses_clipboard(&self) -> bool {
        self.held & CTRL > 0 && ["KeyC", "KeyX", "KeyV"].contains(&self.code.as_str()) || self.held & SHIFT > 0 && self.key == "Delete"
    }

    /// Whether Chrome opens a plain drop-down for it.
    pub fn opens_list(&self) -> bool {
        self.key == " " || self.key == "F4" || self.held & ALT > 0 && ["ArrowUp", "ArrowDown"].contains(&self.key.as_str())
    }
}

impl State {
    pub fn last_change(&self, sid: &str) -> Option<Instant> {
        self.family(sid).iter().map(|(_, link)| link.changed.max(link.typed)).max()
    }

    pub fn busy_since(&self, sid: &str, start: Instant) -> bool {
        self.asked_since(sid, start).is_some()
    }

    /// When the page has asked for the newest answer that has not come yet. Only since `start`.
    pub fn asked_since(&self, sid: &str, start: Instant) -> Option<Instant> {
        self.family(sid).iter().flat_map(|(_, link)| link.requests.values()).copied().filter(|since| *since >= start).max()
    }
}

impl Run<'_> {
    pub fn chrome(&self) -> Result<Arc<Chrome>, Stop> {
        self.chrome
            .clone()
            .ok_or_else(|| Stop::Fail(format!("FAILED: this session has no open page; start with {}--open URL", self.prefix())))
    }

    // ---------------------------------------------------------------- controls

    /// Everything on the page that has a name or a use, in reading order.
    pub fn tree(&self) -> Result<Vec<Control>, Stop> {
        if let Some(controls) = self.read_before(false) {
            return Ok(controls);
        }
        let (at, sid) = (Instant::now(), self.sid()?);
        let controls = self.read_tree()?;
        *self.last_tree.borrow_mut() =
            Some(Tree { at, until: Instant::now() + Duration::from_millis(100), of: sid, controls: controls.clone() });
        Ok(controls)
    }

    /// What was read a moment ago, as long as the page has told of no change and no action has begun since then. `unheard`: only a text was typed
    /// since then that no script could hear, so nothing but that field has changed.
    pub fn read_before(&self, unheard: bool) -> Option<Vec<Control>> {
        let (chrome, sid, last) = (self.chrome().ok()?, self.sid().ok()?, self.last_tree.borrow());
        let tree = last.as_ref().filter(|tree| tree.of == sid && Instant::now() < tree.until && !self.has_dialog())?;
        let change = |link: &Link| if unheard { link.changed } else { link.changed.max(link.typed) };
        let changed = chrome.state().family(&sid).iter().map(|(_, link)| change(link)).max()?;
        (changed < tree.at && (unheard || tree.at > self.since)).then(|| tree.controls.clone())
    }

    fn read_tree(&self) -> Result<Vec<Control>, Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let main = |s: &State| s.links.get(&*sid).and_then(|link| link.frames.iter().position(|f| f.id == link.target));
        chrome.until(3.0, |s| main(s).is_some() || !s.links.contains_key(&*sid)); // while one page replaces the other there is none
        let mut parts = Vec::new();
        {
            let state = chrome.state();
            let first = main(&state);
            for (id, link) in state.family(&sid) {
                let id: Arc<str> = id.into();
                for (i, frame) in link.frames.iter().enumerate().take(40) {
                    let part = Part {
                        sid: id.clone(),
                        context: frame.context,
                        document: frame.document.clone(),
                        owner: None,
                        nodes: Vec::new(),
                        places: HashMap::new(),
                    };
                    let outer = if link.parent.is_some() && frame.id == link.target { link.parent.clone() } else { Some(id.to_string()) };
                    if *id == *sid && Some(i) == first {
                        parts.insert(0, (part, frame.id.clone(), None));
                    } else {
                        parts.push((part, frame.id.clone(), outer));
                    }
                }
            }
            if first.is_none() {
                return Err(Stop::Lost("the page has no content yet".into()));
            }
        }
        let calls: Vec<_> = parts
            .iter()
            .map(|(part, frame, outer)| {
                let owner = outer.as_ref().map(|sid| chrome.send(sid, "DOM.getFrameOwner", json!({"frameId": frame})));
                (owner, chrome.send(&part.sid, "Accessibility.getFullAXTree", json!({"frameId": frame})))
            })
            .collect();
        let end = Instant::now() + Duration::from_secs(6);
        let mut later = end;
        let mut fault = None;
        self.whole.set(true);
        for ((part, _, outer), (owner, tree)) in parts.iter_mut().zip(calls) {
            let main = outer.is_none();
            if let (Some(outer), Some(owner)) = (outer, owner) {
                let node = chrome.answer(outer, owner, later).ok().and_then(|a| a["backendNodeId"].as_i64());
                part.owner = node.map(|node| (outer.as_str().into(), node));
            }
            match chrome.answer(&part.sid, tree, later) {
                Ok(answer) => {
                    if let Value::Array(nodes) = taken(answer, "/nodes") {
                        part.places = nodes.iter().enumerate().filter_map(|(i, n)| Some((n["nodeId"].as_str()?.to_string(), i))).collect();
                        part.nodes = nodes;
                    }
                }
                Err(error) if main => fault = Some(error),
                Err(_) => self.whole.set(false), // a frame that hangs, mostly an advertisement
            }
            if main {
                later = end.min(Instant::now() + Duration::from_millis(1500));
            }
        }
        if let Some(fault) = fault {
            return Err(fault.into());
        }
        let parts: Vec<Part> = parts.into_iter().map(|(part, ..)| part).collect();
        Ok(walk(&parts))
    }

    /// The controls for a list: without the entries of a closed drop-down, and with what only the elements know.
    pub fn shown(&self) -> Result<Vec<Control>, Stop> {
        let opened = self.page().and_then(|p| p.opened_list.clone());
        let mut every = self.tree()?;
        every.retain(|c| c.list.is_none_or(|list| opened == Some((c.document.clone(), list))));
        self.describe(&mut every)?;
        Ok(every)
    }

    /// Finds out which of these fields hold a password, so that no output shows it, and gives a control without a name its id.
    pub fn describe(&self, every: &mut [Control]) -> Result<(), Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let mut left = 300;
        let mut unnamed = |c: &Control| {
            let one = !c.named && c.can_use() && left > 0;
            left -= one as i32;
            one
        };
        let calls: Vec<_> = (0..every.len())
            .filter(|i| every[*i].shows_text() || unnamed(&every[*i]))
            .map(|i| (i, chrome.send(&every[i].sid, "DOM.describeNode", json!({"backendNodeId": every[i].node}))))
            .collect();
        let end = Instant::now() + Duration::from_secs(2);
        let mut fault = None;
        for (i, call) in calls {
            let answer = match chrome.answer(&every[i].sid, call, end) {
                Ok(answer) => answer,
                Err(error) => {
                    every[i].secret = every[i].shows_text(); // nobody knows: the element is gone, or its frame hangs
                    if *every[i].sid == *sid && !matches!(error, Fault::Lost(_)) {
                        fault = Some(error);
                    }
                    continue;
                }
            };
            let attributes = answer["node"]["attributes"].as_array().cloned().unwrap_or_default();
            let get = |name: &str| attributes.chunks(2).find(|pair| pair[0] == name).and_then(|pair| pair.get(1)?.as_str());
            let c = &mut every[i];
            c.secret = is_secret(&answer["node"]);
            if !c.named {
                c.name = get("id").unwrap_or("").to_string();
            }
        }
        fault.map_or(Ok(()), |fault| Err(fault.into()))
    }

    // ---------------------------------------------------------------- questions to page.js

    pub fn object(&self, c: &Control) -> Result<String, Fault> {
        if let Some(object) = self.objects.borrow().get(&c.key()) {
            return Ok(object.clone());
        }
        let chrome = self.chrome().map_err(|_| Fault::Closed)?;
        let answer = chrome.call(
            &c.sid,
            "DOM.resolveNode",
            json!({"backendNodeId": c.node, "executionContextId": c.context, "objectGroup": "step"}),
            5.0,
        )?;
        let object = answer["object"]["objectId"].as_str().ok_or_else(|| Fault::Lost("the control is gone".into()))?;
        self.objects.borrow_mut().insert(c.key(), object.into());
        Ok(object.into())
    }

    /// Calls a function of page.js for an object of the page. `by_value`: its answer itself, not an object that stands for it.
    pub fn call_on(&self, sid: &str, object: &str, function: &str, args: &[Value], by_value: bool) -> Result<Value, Fault> {
        let args: Vec<Value> = args.iter().map(|a| if a["objectId"].is_string() { a.clone() } else { json!({"value": a}) }).collect();
        let code = format!("function (...more) {{ return offhandy.{function}(this, ...more); }}");
        let params = json!({"objectId": object, "functionDeclaration": code, "arguments": args, "returnByValue": by_value, "awaitPromise": true, "objectGroup": "step"});
        let answer = self.chrome().map_err(|_| Fault::Closed)?.call(sid, "Runtime.callFunctionOn", params, 5.0)?;
        Ok(taken(answer, if by_value { "/result/value" } else { "/result/objectId" }))
    }

    pub fn ask(&self, c: &Control, function: &str, args: &[Value]) -> Result<Value, Fault> {
        self.call_on(&c.sid, &self.object(c)?, function, args, true)
    }

    /// The answer of the page itself, or of the frame of another site with this session: one frame that hangs holds up no other.
    pub fn ask_main(&self, sid: &str, code: &str) -> Result<Value, Stop> {
        let chrome = self.chrome()?;
        let context = chrome.state().links.get(sid).and_then(|link| link.frames.iter().find(|f| f.id == link.target).map(|f| f.context));
        Ok(taken(
            chrome.call(sid, "Runtime.evaluate", json!({"expression": code, "contextId": context, "returnByValue": true}), 5.0)?,
            "/result/value",
        ))
    }

    /// The documents of the page and of all frames in it, the page first. Without the page itself, while another one takes its place, it is an
    /// error.
    fn frames(&self) -> Result<Vec<Document>, Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let state = chrome.state();
        let (mut frames, mut whole) = (Vec::new(), false);
        for (id, link) in state.family(&sid) {
            let id: Arc<str> = id.into();
            for frame in &link.frames {
                let page = *id == *sid && frame.id == link.target;
                frames.insert(if page { 0 } else { frames.len() }, (id.clone(), frame.context));
                whole |= page;
            }
        }
        if whole {
            Ok(frames)
        } else {
            Err(Stop::Lost("the page has no content yet".into()))
        }
    }

    /// The answers of these documents to a question about each as a whole.
    fn ask_all(&self, frames: &[Document], code: &str) -> Result<Vec<Result<Value, Fault>>, Stop> {
        let chrome = self.chrome()?;
        let calls: Vec<_> = frames
            .iter()
            .map(|(id, context)| {
                chrome.send(id, "Runtime.evaluate", json!({"expression": code, "contextId": context, "returnByValue": true}))
            })
            .collect();
        let end = Instant::now() + Duration::from_secs(3);
        Ok(frames.iter().zip(calls).map(|((id, _), call)| Ok(taken(chrome.answer(id, call, end)?, "/result/value"))).collect())
    }

    pub fn ask_frames(&self, code: &str) -> Result<Vec<Result<Value, Fault>>, Stop> {
        self.ask_all(&self.frames()?, code)
    }

    // ---------------------------------------------------------------- when the page is quiet

    /// Call it right before an action: from here on the page can be old, until nothing has changed for the quiet time.
    pub fn mark(&mut self, quiet: f64) {
        self.remember();
        let Ok((chrome, sid)) = self.chrome().and_then(|c| Ok((c, self.sid()?))) else { return };
        if let Some(page) = self.page() {
            chrome.acts(&page.root); // a step that chooses by script sends no input
        }
        let noisy = chrome.state().last_change(&sid).is_some_and(|t| t.elapsed().as_secs_f64() < 0.25);
        self.since = Instant::now();
        self.unheard = false;
        if let Some(page) = self.session.pages.last_mut() {
            page.acted = Some(self.since);
        }
        self.acted = Some(Acted { at: Instant::now(), quiet, cap: if noisy && quiet < 0.1 { 0.25 } else { 0.8 } });
    }

    /// Before a second look at a text that seems to be gone: the page can just draw itself anew, so it has to become quiet first.
    pub fn calm(&mut self) {
        self.acted = Some(Acted { at: Instant::now(), quiet: QUIET, cap: 0.8 });
    }

    /// Whether the page still waits for an answer that it asked for since the last action.
    pub fn loads(&self) -> Result<bool, Stop> {
        let sid = self.sid()?;
        Ok(self.chrome()?.state().busy_since(&sid, self.since))
    }

    /// After an action: waits until the page has reported its changes. False when it reported none.
    pub fn settle(&mut self) -> Result<bool, Stop> {
        self.first_look(1.0)?;
        let Some(Acted { at, quiet, cap }) = self.acted.take() else { return Ok(true) };
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let after = |seconds: f64| at + Duration::from_secs_f64(seconds);
        let mut state = chrome.state();
        let mut changed = false;
        loop {
            let now = Instant::now();
            let Some(link) = state.links.get(&*sid) else { break };
            if link.dialog.is_some() || state.closed {
                changed = true;
                break;
            }
            let (last, busy) = (link.changed.max(state.last_change(&sid).unwrap_or(at)), state.busy_since(&sid, at));
            changed |= last > at || busy;
            let end = if link.next_page.is_some() {
                changed = true;
                after(10.0) // the server still works on the next page
            } else if let Some(ended) = link.no_page.filter(|ended| *ended >= at && ended.elapsed() < Duration::from_secs(1)) {
                ended + Duration::from_secs(1)
            } else if !changed {
                after(0.13)
            } else if busy {
                after(cap)
            } else {
                after(cap).min(last + Duration::from_secs_f64(quiet))
            };
            if now >= end {
                break;
            }
            state = chrome.wait(state, end);
        }
        drop(state);
        self.turned |= self.began_since(at);
        self.follow_tabs()?;
        Ok(changed)
    }

    /// Waits until a page that was just opened has loaded, or until it stands still because it waits for a slow server or a
    /// script that hangs: its controls are there before it is complete.
    pub fn first_look(&mut self, limit: f64) -> Result<(), Stop> {
        if !std::mem::take(&mut self.opened) {
            return Ok(());
        }
        (self.turned, self.typed) = (false, None);
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let end = Instant::now() + Duration::from_secs_f64(limit);
        let mut state = chrome.state();
        while let Some(link) = state.links.get(&*sid).filter(|link| link.dialog.is_none() && Instant::now() < end) {
            let changed = state.last_change(&sid).unwrap_or(link.changed);
            let ready = if link.loaded && link.requests.is_empty() {
                changed + Duration::from_secs_f64(QUIET)
            } else {
                changed.max(link.traffic) + Duration::from_millis(400)
            };
            if Instant::now() >= ready {
                break;
            }
            state = chrome.wait(state, ready.min(end));
        }
        Ok(())
    }

    /// Whether another page has come in this tab since then.
    pub fn began_since(&self, start: Instant) -> bool {
        let (Ok(chrome), Ok(sid)) = (self.chrome(), self.sid()) else { return false };
        let state = chrome.state();
        state.links.get(&*sid).is_some_and(|link| link.began > Some(start))
    }

    /// Before the output tells what the page shows: what the steps have led to has to be there. Many pages wait until nobody has typed for a
    /// moment, and nothing tells of that. Another page has to load first, as after --open.
    pub fn before_look(&mut self) -> Result<(), Stop> {
        self.first_look(3.0)?;
        self.settle()?;
        let typed = self.typed.take().filter(|at| !self.began_since(*at) && !self.opened && at.elapsed() < PAUSE);
        if let Some(at) = typed.filter(|_| self.hears_keys().unwrap_or(true)) {
            sleep(PAUSE.saturating_sub(at.elapsed()));
            self.acted = Some(Acted { at, quiet: QUIET, cap: 0.8 });
            self.settle()?;
        }
        self.opened |= self.turned;
        self.first_look(3.0)
    }

    // ---------------------------------------------------------------- mouse and keys

    /// Where the mouse can hit the control. An error says what covers it; nothing has been sent then.
    pub fn aim(&self, c: &Control, may_scroll: bool) -> Result<Aim, Stop> {
        let object = self.object(c)?;
        let object = self.call_on(&c.sid, &object, "target", &[], false)?;
        let object = object.as_str().ok_or_else(|| Stop::Lost("the control is gone".into()))?;
        let mut cover = String::new();
        for scroll in [false, true] {
            if scroll && !may_scroll {
                break;
            }
            if self.call_on(&c.sid, object, "steady", &[json!(scroll)], true)? != true {
                return Err(Stop::Lost("the control has left the page".into()));
            }
            match self.spot(c, object)? {
                Ok(aim) => return Ok(aim),
                Err(what) => cover = what,
            }
        }
        Err(Stop::Covered(match cover.as_str() {
            "" => format!("FAILED: {} is not in the visible part of the page", c.line(120)),
            _ => format!("FAILED: {cover} covers {}; close it first", c.line(120)),
        }))
    }

    /// The place for a click, or what lies over the control ("" when it has no place in the window).
    fn spot(&self, c: &Control, object: &str) -> Result<Result<Aim, String>, Stop> {
        let chrome = self.chrome()?;
        let quads = match chrome.call(&c.sid, "DOM.getContentQuads", json!({"objectId": object}), 5.0) {
            Err(Fault::Lost(_)) => return Ok(Err(String::new())), // no size
            answer => answer?,
        };
        let boxes = quads["quads"].as_array().into_iter().flatten().map(|quad| {
            let at = |i: usize| quad[i].as_f64().unwrap_or(0.0);
            let side = |from: usize, max: bool| {
                [at(from), at(from + 2), at(from + 4), at(from + 6)]
                    .into_iter()
                    .reduce(if max { f64::max } else { f64::min })
                    .unwrap_or(0.0)
            };
            [side(0, false), side(1, false), side(0, true), side(1, true)]
        });
        let Some([l, t, r, b]) = boxes.max_by(|a, b| ((a[2] - a[0]) * (a[3] - a[1])).total_cmp(&((b[2] - b[0]) * (b[3] - b[1])))) else {
            return Ok(Err(String::new()));
        };
        let ((dx, dy, around), scrolled) = (self.frame_place(&c.sid)?, self.scrolled(&c.sid)?);
        let around = around
            .into_iter()
            .map(|(sid, frame, place)| Ok((self.scrolled(&sid)?, sid, frame, place)))
            .collect::<Result<Vec<_>, Stop>>()?;
        let (x, y) = ((l + r) / 2.0, (t + b) / 2.0);
        let (mut cover, mut second) = (String::new(), None);
        'places: for (x, y) in
            [(x, y), (l + ((r - l) / 4.0).min(12.0), y), (x, b - ((b - t) / 4.0).min(6.0)), (r - ((r - l) / 4.0).min(12.0), y)]
        {
            let hit = |sid: &str, x: f64, y: f64, [left, top]: [f64; 2]| {
                chrome.call(sid, "DOM.getNodeForLocation", json!({"x": (x + left).floor() as i64, "y": (y + top).floor() as i64}), 5.0)
            };
            let node = match hit(&c.sid, x, y, scrolled) {
                Err(Fault::Lost(_)) => continue, // outside of the window
                answer => answer?["backendNodeId"].as_i64().unwrap_or(0),
            };
            let mut aim = Aim { x: x + dx, y: y + dy, rect: [l + dx, t + dy, r + dx, b + dy], hit: None, of: None };
            for (scrolled, sid, frame, [left, top]) in &around {
                let over = hit(sid, aim.x - left, aim.y - top, *scrolled).ok().and_then(|a| a["backendNodeId"].as_i64());
                if over != Some(*frame) {
                    cover = if over.is_some() { "something around its frame".into() } else { cover };
                    continue 'places;
                }
            }
            let under = Control { node, ..c.clone() };
            let Ok(other) = self.object(&under) else {
                cover = "another frame".into();
                continue;
            };
            aim.hit = Some(under);
            aim.of = Some((c.clone(), object.to_string()));
            match self.call_on(&c.sid, object, "reaches", &[json!({"objectId": other})], true)?.as_i64() {
                Some(2) => return Ok(Ok(aim)),
                Some(1) => second = second.or(Some(aim)),
                _ => {
                    cover = about(&self.call_on(&c.sid, &other, "about", &[], true)?);
                }
            }
        }
        Ok(second.ok_or(cover))
    }

    /// The element at a place of the window, also in a frame.
    pub fn element_at(&self, x: f64, y: f64) -> Result<Option<Control>, Stop> {
        let (chrome, mut sid) = (self.chrome()?, self.sid()?);
        loop {
            let ((dx, dy, _), [left, top]) = (self.frame_place(&sid)?, self.scrolled(&sid)?);
            let place = json!({"x": (x - dx + left).floor() as i64, "y": (y - dy + top).floor() as i64});
            let found = match chrome.call(&sid, "DOM.getNodeForLocation", place, 5.0) {
                Err(Fault::Lost(_)) => return Ok(None),
                answer => answer?,
            };
            let node = found["backendNodeId"].as_i64().unwrap_or(0);
            let inside: Vec<_> = {
                let state = chrome.state();
                state
                    .links
                    .iter()
                    .filter(|(_, l)| l.parent.as_deref() == Some(&*sid))
                    .map(|(id, l)| (id.clone(), l.target.clone()))
                    .collect()
            };
            let owner =
                |target: &str| chrome.call(&sid, "DOM.getFrameOwner", json!({"frameId": target}), 5.0).ok()?["backendNodeId"].as_i64();
            if let Some((frame, _)) = inside.iter().find(|(_, target)| owner(target) == Some(node)) {
                sid = frame.as_str().into(); // a frame of another site
                continue;
            }
            let state = chrome.state();
            let frame = state.links.get(&*sid).and_then(|l| l.frames.iter().find(|f| found["frameId"] == f.id.as_str()));
            return Ok(frame.map(|f| Control {
                node,
                context: f.context,
                document: f.document.clone(),
                sid: sid.clone(),
                ..Control::default()
            }));
        }
    }

    /// How far the page is scrolled: Chrome looks for the element at a place of the document, not of the window.
    pub fn scrolled(&self, sid: &str) -> Result<[f64; 2], Stop> {
        let place = self.ask_main(sid, "[scrollX, scrollY]")?;
        Ok([0, 1].map(|i| place[i].as_f64().unwrap_or(0.0)))
    }

    /// Where a frame of another site begins in the window, and the pages around it.
    fn frame_place(&self, sid: &str) -> Result<(f64, f64, Vec<Outside>), Stop> {
        let chrome = self.chrome()?;
        let found = chrome.state().links.get(sid).and_then(|link| Some((link.parent.clone()?, link.target.clone())));
        let Some((parent, target)) = found else { return Ok((0.0, 0.0, Vec::new())) };
        let node = chrome.call(&parent, "DOM.getFrameOwner", json!({"frameId": target}), 5.0)?["backendNodeId"].as_i64().unwrap_or(0);
        let model = chrome.call(&parent, "DOM.getBoxModel", json!({"backendNodeId": node}), 5.0)?;
        let (x, y) = (model["model"]["content"][0].as_f64().unwrap_or(0.0), model["model"]["content"][1].as_f64().unwrap_or(0.0));
        let (dx, dy, mut around) = self.frame_place(&parent)?;
        around.push((parent, node, [dx, dy]));
        Ok((x + dx, y + dy, around))
    }

    /// One mouse event for the page: Windows and the user's own mouse have no part in it.
    pub fn mouse(&self, kind: &str, x: f64, y: f64, down: bool) -> Result<u64, Stop> {
        let button = if kind == "mouseMoved" && !down { "none" } else { "left" };
        self.button(kind, [x, y], button, down as i32, (kind != "mouseMoved") as i32)
    }

    fn button(&self, kind: &str, [x, y]: [f64; 2], button: &str, held: i32, count: i32) -> Result<u64, Stop> {
        let params = json!({"type": kind, "x": x, "y": y, "button": button, "buttons": held, "clickCount": count});
        self.input("Input.dispatchMouseEvent", params)
    }

    /// Sends a part of a click, a key or a text. From then on the step must not begin again.
    fn input(&self, method: &str, params: Value) -> Result<u64, Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        if chrome.is_theirs() {
            self.drawn(&chrome, &sid)?;
        }
        let call = chrome.input(&sid, method, params)?;
        self.sent.set(true);
        Ok(call)
    }

    /// Chrome drops a click or a key before the first picture of a page, and says nothing. Only Offhandy's own one has the switch against that. A page
    /// can have nothing to draw.
    fn drawn(&self, chrome: &Chrome, sid: &str) -> Result<(), Stop> {
        let end = Instant::now() + Duration::from_secs(3);
        while chrome.state().links.get(sid).is_some_and(|link| !link.drawn && link.dialog.is_none()) {
            let drawn = "performance.getEntriesByType('paint').length > 0";
            if self.ask_main(sid, drawn).is_ok_and(|drawn| drawn == true) || Instant::now() > end {
                chrome.state().links.entry(sid.to_string()).and_modify(|link| link.drawn = true);
            } else {
                self.alive()?;
                sleep(Duration::from_millis(20));
            }
        }
        Ok(())
    }

    /// A page with an open dialog stands still: it would get the input only later, or never.
    fn no_dialog(&self) -> Result<(), Stop> {
        if let Some(why) = self.canceled() {
            Err(Stop::Fail(format!("FAILED: {why}")))
        } else if self.has_dialog() {
            Err(Stop::Dialog)
        } else {
            Ok(())
        }
    }

    /// Refuses a link to a mail address, a phone number and the like, and a form that goes to one: Chrome would start another program of the
    /// user for it, in front.
    pub fn stays_here(&self, outside: &Value) -> Result<(), Stop> {
        match outside.as_str() {
            Some(address) if !address.is_empty() => Err(Stop::Fail(format!(
                "REFUSED: this opens another program of the user, so nothing was clicked or pressed. Its address is {}",
                quote(address, 300)
            ))),
            _ => Ok(()),
        }
    }

    /// One click on a control. When it has pressed anything, nothing that happens then makes it a second one.
    pub fn press_on(&mut self, aim: &Aim) -> Result<(), Stop> {
        self.press_as(aim, Press::Left)
    }

    pub fn press_as(&mut self, aim: &Aim, press: Press) -> Result<(), Stop> {
        let (Some(mut missed), Some((c, _))) = (self.press_once(aim, press)?, &aim.of) else { return Ok(()) };
        if missed["moved"] == true {
            if let Ok(aim) = self.aim(c, true) {
                match self.press_once(&aim, press)? {
                    Some(again) => missed = again,
                    None => return Ok(()),
                }
            }
        }
        if missed["pressed"] == true {
            let why = "the control moved away under the click, or something came over it";
            return Err(Stop::Fail(format!("FAILED: {why}, so the page gave it no click; look before you repeat it")));
        }
        let what = about(&missed["under"]);
        Err(Stop::Fail(format!(
            "FAILED: the page changed just then, and the click hit {what}, not {}; look before you repeat it",
            c.line(120)
        )))
    }

    /// Presses and lets go. When the click has not come to the control: what missed() in page.js says.
    fn press_once(&mut self, aim: &Aim, press: Press) -> Result<Option<Value>, Stop> {
        let (outside, to) = self.bring_mouse(aim, press)?;
        if press == Press::Right {
            if to.is_empty() {
                return Err(Stop::Fail(
                    "FAILED: a frame that tells nothing takes the mouse there, and Chrome could open its own menu over the windows of the user, so nothing was clicked".into(),
                ));
            }
        } else {
            self.stays_here(&outside)?;
        }
        let (x, y) = (aim.x, aim.y);
        self.no_dialog()?;
        self.mark(QUIET);
        self.mouse("mouseMoved", x, y, false)?;
        let came = self.came(&to)?;
        let chrome = self.chrome()?;
        let control = aim.of.as_ref().filter(|_| !to.is_empty());
        if let Some((c, _)) = control {
            chrome.state().links.entry(c.sid.to_string()).and_modify(|link| link.clicked = false);
        }
        let (button, held, clicks) = match press {
            Press::Left => ("left", 1, 1),
            Press::Right => ("right", 2, 1),
            Press::Double => ("left", 1, 2),
        };
        let mut last = 0;
        for click in 1..=clicks {
            self.button("mousePressed", [x, y], button, held, click)?;
            last = self.button("mouseReleased", [x, y], button, 0, click)?;
        }
        self.input_done(last, 0, "the mouse event")?;
        self.arrived(&to, came + 1, "the click")?;
        let Some((c, object)) = control else { return Ok(None) };
        // A frame of another site tells it a moment after the page has answered.
        if self.has_dialog() || chrome.until(0.02, |s| s.links.get(&*c.sid).is_none_or(|link| link.clicked)) {
            return Ok(None);
        }
        match self.call_on(&c.sid, object, "missed", &[], true) {
            Ok(missed) => Ok(Some(missed).filter(|m| !m.is_null())),
            Err(Fault::Lost(_) | Fault::Dialog) => Ok(None), // the click has led to another page, or it asks something
            Err(fault) => Err(fault.into()),
        }
    }

    /// Moves the mouse there until a frame of another site notices it: before Chrome has drawn the frame, the page around it gets the clicks.
    /// A window that the user has minimized draws nothing. Returns the address of another program that a click there would start, and the
    /// document that gets the click, if that can tell it.
    pub fn bring_mouse(&self, aim: &Aim, press: Press) -> Result<(Value, Vec<Document>), Stop> {
        let Some(hit) = &aim.hit else { return Ok((Value::Null, Vec::new())) };
        let of = aim.of.as_ref().map_or(Value::Null, |(_, object)| json!({"objectId": object}));
        let before = self.ask(hit, "before", &[of, json!(press == Press::Right)])?;
        if before["frame"] == true {
            return Ok((before["address"].clone(), Vec::new()));
        }
        let (chrome, window) = (self.chrome()?, self.tab().map_or(0, |tab| tab.window));
        let noticed = |s: &mut State| {
            let frame = s.links.get(&*hit.sid).filter(|link| link.parent.is_some());
            frame.is_none_or(|link| link.frames.iter().all(|f| f.context != hit.context || f.mouse))
        };
        let (end, sent) = (Instant::now() + Duration::from_secs(5), self.sent.get());
        let mut aside = 1.0;
        while !chrome.until(0.0, noticed) && !minimized(window) {
            self.no_dialog()?;
            if Instant::now() > end {
                return Err(Stop::Fail("FAILED: Chrome has not drawn this frame yet, so nothing was sent to it".into()));
            }
            self.mouse("mouseMoved", aim.x + aside, aim.y, false)?;
            self.sent.set(sent); // a mouse that only moves can do that again
            aside = 1.0 - aside;
            chrome.until(0.05, noticed);
        }
        Ok((before["address"].clone(), vec![(hit.sid.clone(), hit.context)]))
    }

    pub fn came(&self, to: &[Document]) -> Result<usize, Stop> {
        Ok(self.chrome()?.state().came(to).unwrap_or(0))
    }

    /// Whether what was sent has come to these documents, so that they have got so many clicks and keys now. Chrome can give it to another
    /// one or drop it, and says nothing.
    pub fn arrived(&self, to: &[Document], all: usize, what: &str) -> Result<(), Stop> {
        if to.is_empty() || self.has_dialog() || self.chrome()?.until(1.0, |s| s.came(to).is_none_or(|n| n >= all)) {
            return Ok(());
        }
        Err(Stop::Fail(format!("FAILED: {what} was sent, but Chrome did not give it to this part of the page; look before you repeat it")))
    }

    /// Waits until the page has taken the last event of the mouse, or of so many keys. It can open a dialog or close the page.
    pub fn input_done(&self, last: u64, keys: usize, what: &str) -> Result<(), Stop> {
        let (chrome, sid) = (self.chrome()?, self.sid()?);
        let end = Instant::now() + Duration::from_secs_f64(5.0 + 0.03 * keys as f64); // a heavy editor needs about 10 ms for each letter
        match chrome.answer(&sid, last, end) {
            Ok(_) | Err(Fault::Dialog) => Ok(()),
            Err(Fault::Lost(_)) if keys > 0 || !chrome.state().links.contains_key(&*sid) => Ok(()),
            Err(fault @ (Fault::Closed | Fault::Parted)) => Err(fault.into()),
            Err(_) => Err(Stop::Fail(format!("FAILED: {what} was sent, but the page did not answer; look before you repeat it"))),
        }
    }

    /// Presses a key and lets it go. Never as "rawKeyDown": that reaches also Chrome itself, where Ctrl+T opens a tab, and Ctrl+S a file
    /// dialog in front of the user.
    fn send_key(&self, Key { key, code, number, text, held }: &Key) -> Result<u64, Stop> {
        let mut params = json!({"type": "keyDown", "key": key, "code": code, "windowsVirtualKeyCode": number, "nativeVirtualKeyCode": number, "modifiers": held});
        let mut up = params.clone();
        up["type"] = "keyUp".into();
        if !text.is_empty() {
            params["text"] = text.as_str().into();
            params["unmodifiedText"] = text.as_str().into();
        }
        self.input("Input.dispatchKeyEvent", params)?;
        self.input("Input.dispatchKeyEvent", up)
    }

    pub fn key(&self, name: &str) -> Result<(), Stop> {
        let Some(key) = Key::of(name) else { return Ok(()) };
        self.no_dialog()?;
        let (kind, to) = self.no_secret(!key.text.is_empty())?;
        if kind == "list" && key.opens_list() {
            return Err(stays_closed(name));
        }
        if matches!(key.code.as_str(), "Enter" | "Space") {
            let outside = self.ask_focus(&format!("offhandy.outside_focus({})", key.code == "Enter"))?;
            outside.iter().try_for_each(|(_, address)| self.stays_here(address))?;
        }
        let came = self.came(&to)?;
        let last = self.send_key(&key)?;
        self.input_done(last, 1, "the key or text")?;
        if kind == "picker" {
            return Ok(());
        }
        self.arrived(&to, came + 1, "the key")
    }

    /// Whether a script of the page can hear that somebody types. Where none does, nothing comes that a step has to wait for.
    pub fn hears_keys(&self) -> Result<bool, Stop> {
        let (chrome, frames, end) = (self.chrome()?, self.frames()?, Instant::now() + Duration::from_secs(1));
        let [(sid, _)] = &frames[..] else { return Ok(true) }; // a script can listen in the frame of another
        let places =
            ["document", "window"].map(|place| chrome.send(sid, "Runtime.evaluate", json!({"expression": place, "objectGroup": "step"})));
        let calls = places.map(|call| -> Result<u64, Fault> {
            let object = taken(chrome.answer(sid, call, end)?, "/result/objectId");
            Ok(chrome.send(sid, "DOMDebugger.getEventListeners", json!({"objectId": object, "depth": -1, "pierce": true})))
        });
        // both are taken, or the second one would stay in the memory
        for found in calls.map(|call| chrome.answer(sid, call?, end)) {
            let found = found?;
            let deaf = |one: &Value| one["type"].as_str().is_some_and(|name| NO_KEYS.split(' ').any(|start| name.starts_with(start)));
            if !found["listeners"].as_array().is_some_and(|all| all.iter().all(deaf)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The document that has the focus itself, not in a frame of it, and its answer. Empty when none says so.
    fn ask_focus(&self, code: &str) -> Result<Vec<(Document, Value)>, Stop> {
        let (first, frames) = (self.ask_main(&self.sid()?, code)?, self.frames()?);
        let answers = if first.is_null() { self.ask_all(&frames, code)? } else { vec![Ok(first)] };
        let answers = frames.into_iter().zip(answers).filter(|(_, answer)| !matches!(answer, Ok(Value::Null) | Err(Fault::Lost(_)))); // or the frame is gone
        Ok(answers.map(|(of, answer)| Ok((of, answer?))).collect::<Result<_, Fault>>()?)
    }

    /// See focus_kind in page.js. "" when no frame knows.
    pub fn focus_kind(&self) -> Result<String, Stop> {
        Ok(self.ask_focus("offhandy.focus_kind()")?.first().and_then(|(_, kind)| kind.as_str()).unwrap_or("").to_string())
    }

    /// A text as what has the focus can take it, and whether its line breaks go in with Shift+Enter: Enter alone would send a message in
    /// many editors, and a form in a field of one line.
    pub fn fitting(&self, text: &str) -> Result<(String, bool), Stop> {
        let text = text.replace("\r\n", "\n");
        Ok(match if text.contains('\n') { self.focus_kind()? } else { String::new() }.as_str() {
            "line" => (text.trim_end_matches('\n').replace('\n', " "), false),
            kind => (text, kind != "lines"),
        })
    }

    /// Types into what has the focus now, letter by letter as a person does: editors often keep only such text.
    pub fn send_text(&self, text: &str, soft: bool) -> Result<(), Stop> {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 && soft {
                self.key("shift+enter")?;
            } else if i > 0 {
                self.no_dialog()?;
                self.insert_long("\n")?;
            }
            if line.is_empty() {
                continue;
            }
            self.no_dialog()?;
            let (kind, to) = self.no_secret(true)?;
            if kind == "list" && line.contains(' ') {
                return Err(stays_closed("space"));
            }
            let (mut all, mut last) = (self.came(&to)?, None);
            for c in line.chars() {
                let (code, number) = match c {
                    'a'..='z' | 'A'..='Z' => (format!("Key{}", c.to_ascii_uppercase()), c.to_ascii_uppercase() as u32),
                    '0'..='9' => (format!("Digit{c}"), c as u32),
                    ' ' => ("Space".into(), 32),
                    _ => (String::new(), 0), // which key it is depends on the keyboard
                };
                last = Some(match c {
                    ' '..='~' => {
                        all += 1;
                        self.send_key(&Key { key: c.into(), code, number, text: c.into(), held: 0 })?
                    }
                    _ => self.insert(&c.to_string())?,
                });
            }
            if let Some(last) = last {
                self.input_done(last, line.len(), "the key or text")?;
                self.arrived(&to, all, "the text")?;
            }
        }
        Ok(())
    }

    /// Whether the field has the focus and shows exactly this text.
    fn shows_exactly(&self, c: &Control, text: &str) -> Result<bool, Stop> {
        let look = || Ok(self.ask(c, "focused", &[])? == true && self.ask(c, "facts", &[])?["text"] == text);
        match look() {
            Err(Fault::Dialog) => Err(Stop::Dialog),
            answer => Ok(answer.unwrap_or(false)), // the page has replaced the field
        }
    }

    /// Without the focus the page takes letters as its shortcuts. A code or a date can go on in the next field by itself, and a page can
    /// put a new field in the place of this one. `typed`: so many letters are in it.
    fn has_focus(&self, c: &Control, typed: usize) -> Result<(), Stop> {
        let gone = match self.ask(c, "focused", &[]) {
            Ok(yes) => yes == false && self.focus_kind()? != "line",
            Err(Fault::Lost(_)) => !matches!(self.focus_kind()?.as_str(), "line" | "lines" | "rich"), // on a button a space is a click
            Err(fault) => return Err(fault.into()),
        };
        if gone {
            let text =
                format!("FAILED: the page took the focus away from {} after {typed} letters, so the rest was not typed", c.line(120));
            return Err(Stop::Fail(text));
        }
        Ok(())
    }

    /// Types into a field letter by letter. A big form can draw all of itself again for each letter, and the next one waits for that:
    /// 60 ms for each have been seen. `pieces`: on such a page the words after the first letters come in one piece, as the keyboard
    /// of a phone sends them. Masks react to digits, so these are always keys, and tags to a space or another sign, so that is in a
    /// piece only when the field has kept the same one as a key. The last letter is a key too, for a page that listens to keys only.
    /// A field that shows anything else than what was typed gets keys only.
    pub fn send_letters(&self, c: &Control, text: &str, soft: bool, pieces: bool) -> Result<(), Stop> {
        let text: Vec<char> = text.chars().collect();
        let part = |from: usize, to: usize| text[from..to].iter().collect::<String>();
        let (mut at, mut count, mut slow) = (0, 2, false);
        while at < text.len() {
            if at > 0 {
                self.has_focus(c, at)?;
            }
            let fits = |c: &&char| c.is_alphabetic() || !c.is_numeric() && **c != '\n' && text[..at].contains(c);
            let words = text[at..text.len() - 1].iter().take_while(fits).count();
            if slow && words > 2 {
                if !self.shows_exactly(c, &part(0, at))? {
                    return self.send_text(&part(at, text.len()), soft);
                }
                let last = self.insert(&part(at, at + words))?;
                self.input_done(last, words, "the key or text")?;
                at += words;
                let end = Instant::now() + Duration::from_millis(150);
                while !self.shows_exactly(c, &part(0, at))? {
                    if Instant::now() > end {
                        self.has_focus(c, at)?;
                        // it takes only keys: all once more
                        if self.ask(c, "focused", &[]).is_ok_and(|yes| yes == true) {
                            self.key("ctrl+a")?;
                            at = 0;
                        }
                        return self.send_text(&part(at, text.len()), soft);
                    }
                    sleep(Duration::from_millis(10));
                }
            }
            let (from, start) = (at, Instant::now());
            at = text.len().min(at + if slow && pieces { 1 } else { count });
            self.send_text(&part(from, at), soft)?;
            slow |= pieces && start.elapsed() > Duration::from_millis(20) * (at - from) as u32;
            count = 64.min(count * 2);
        }
        Ok(())
    }

    /// Refuses when the focus is in a password field. `text`: also when nobody knows where it is. Returns what `secret` in page.js says
    /// about it, "" when that is nothing special, and in which document it is.
    fn no_secret(&self, text: bool) -> Result<(&'static str, Vec<Document>), Stop> {
        let (to, answers): (Vec<_>, Vec<_>) = self.ask_focus("offhandy.secret()")?.into_iter().unzip();
        let closed = answers.iter().any(|answer| answer == "closed");
        let (hidden, inside) = if closed { self.closed_root()? } else { Default::default() };
        if answers.contains(&Value::Bool(true)) || any_inside(&hidden, is_secret) {
            return Err(Stop::Fail("REFUSED: this is a password field".into()));
        }
        if text && answers.is_empty() || any_inside(&hidden, is_hidden) {
            return Err(Stop::Fail(
                "REFUSED: the focus is in a part of the page that does not say what it is, so it can be a password field".into(),
            ));
        }
        let says = |what: &str| inside == what || answers.iter().any(|answer| answer == what);
        // in there it can be deeper once more: then nobody knows, and any drop-down counts
        let list = says("list") || !inside.is_boolean() && any_inside(&hidden, is_drop_down);
        Ok((
            if says("picker") {
                "picker"
            } else if list {
                "list"
            } else {
                ""
            },
            to,
        ))
    }

    /// The closed shadow root of what has the focus with all that is in it, and what `secret` in page.js says in there. Null when it has none.
    fn closed_root(&self) -> Result<(Value, Value), Stop> {
        let chrome = self.chrome()?;
        for (sid, context) in self.frames()? {
            let host = json!({"expression": "offhandy.focus_host()", "contextId": context, "objectGroup": "step"});
            let host = match chrome.call(&sid, "Runtime.evaluate", host, 3.0) {
                Err(Fault::Lost(_)) => continue, // another frame that has just gone
                host => host?,
            };
            if let Some(object) = host["result"]["objectId"].as_str() {
                let host = chrome.call(&sid, "DOM.describeNode", json!({"objectId": object}), 3.0)?;
                let Some(root) = host["node"]["shadowRoots"][0]["backendNodeId"].as_i64() else { return Ok(Default::default()) };
                // serde_json reads 128 levels, and a node takes two
                let node = chrome.call(&sid, "DOM.describeNode", json!({"backendNodeId": root, "depth": 50, "pierce": true}), 3.0)?;
                let root = json!({"backendNodeId": root, "executionContextId": context, "objectGroup": "step"});
                let root = chrome.call(&sid, "DOM.resolveNode", root, 3.0)?;
                let inside = self.call_on(&sid, root["object"]["objectId"].as_str().unwrap_or(""), "secret", &[], true)?;
                return Ok((taken(node, "/node"), inside));
            }
        }
        Err(Stop::Lost("the focus has moved".into()))
    }

    /// Text in one piece, as a keyboard for emoji or an input method sends it.
    pub fn insert(&self, text: &str) -> Result<u64, Stop> {
        self.input("Input.insertText", json!({"text": text}))
    }

    pub fn insert_long(&self, text: &str) -> Result<(), Stop> {
        self.no_secret(true)?;
        let last = self.insert(text)?;
        self.input_done(last, text.len(), "the key or text")
    }
}

/// For a key that would open a plain drop-down, when an earlier key or the page itself has brought the focus there.
fn stays_closed(key: &str) -> Stop {
    Stop::Fail(format!("FAILED: the key {key} was not sent, because the list of a plain drop-down would open over the windows of the user; --set NAME ENTRY takes an entry"))
}

/// What about() in page.js says of an element, as an error names it.
fn about(element: &Value) -> String {
    let (tag, text) = (element["tag"].as_str().unwrap_or(""), element["text"].as_str().unwrap_or(""));
    format!("<{tag}>{}", if text.is_empty() { String::new() } else { format!(" {}", quote(text, 60)) })
}

/// Whether a node, as DevTools describes it, is a password field.
fn is_secret(node: &Value) -> bool {
    let attributes = node["attributes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let secret = |text: &Value| text.as_str().is_some_and(|text| text.to_lowercase().contains("password"));
    attributes.chunks(2).any(|pair| (pair[0] == "type" || pair[0] == "autocomplete") && pair.get(1).is_some_and(secret))
}

/// Whether it is a plain drop-down, whose list Chrome opens in a window of its own.
fn is_drop_down(node: &Value) -> bool {
    let attributes = node["attributes"].as_array().map(Vec::as_slice).unwrap_or_default();
    let get = |name: &str| attributes.chunks(2).find(|pair| pair[0] == name).map(|pair| pair.get(1).and_then(Value::as_str).unwrap_or(""));
    node["localName"] == "select" && get("multiple").is_none() && get("size").is_none_or(|size| size.trim().parse::<u32>().unwrap_or(0) < 2)
}

/// Whether nobody knows what is in it: a frame of another site, or more levels than DevTools was asked for.
fn is_hidden(node: &Value) -> bool {
    node["nodeType"] == 1 && node["frameId"].is_string() && node["contentDocument"].is_null()
        || node["childNodeCount"].as_i64() > Some(0) && node["children"].is_null()
}

/// Whether the node or something in it is that.
fn any_inside(node: &Value, what: fn(&Value) -> bool) -> bool {
    let inside = ["children", "shadowRoots"].iter().flat_map(|part| node[*part].as_array().into_iter().flatten());
    what(node) || inside.chain(node.get("contentDocument")).any(|node| any_inside(node, what))
}

/// How the names of the events begin that no key brings.
const NO_KEYS: &str =
    "click dblclick mouse pointer touch wheel scroll drag drop submit resize load DOMContentLoaded beforeunload page popstate";

/// Seconds without a change after which an action counts as done.
pub const QUIET: f64 = 0.02;

/// So long after the last letter a page may begin with what depends on the text, such as the rows that fit.
const PAUSE: Duration = Duration::from_millis(400);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_nested_30000_deep() {
        let node = |i: usize, inside: &[usize]| {
            let inside: Vec<_> = inside.iter().map(usize::to_string).collect();
            json!({"nodeId": i.to_string(), "role": {"value": "button"}, "name": {"value": format!("B{i}")}, "childIds": inside})
        };
        let mut nodes: Vec<Value> = (0..30000).map(|i| node(i, &[i + 1])).collect();
        nodes[0] = node(0, &[1, 30001]);
        nodes.extend([node(30000, &[0]), node(30001, &[])]); // a tree that leads back to its beginning does not go on for ever
        let places = (0..nodes.len()).map(|i| (i.to_string(), i)).collect();
        let part = Part { sid: "".into(), context: 0, document: "".into(), owner: None, nodes, places };
        let names: Vec<_> = walk(&[part]).into_iter().map(|c| c.name).collect();
        assert_eq!((names.len(), &*names[1], &*names[30000]), (30002, "B1", "B30000"));
    }

    #[test]
    fn the_largest_numbers_are_no_limits() {
        let line = |low, high| {
            Control { kind: "Spinner", name: "Size".into(), value: "7".into(), range: Some((low, high)), ..Control::default() }.line(120)
        };
        assert_eq!((&*line(f64::MIN, f64::MAX), &*line(0.0, 100.0)), ("Spinner \"Size\" = 7", "Spinner \"Size\" = 7 (0 to 100)"));
    }

    #[test]
    fn what_devtools_leaves_out_is_hidden() {
        let deep = json!({"nodeType": 1, "childNodeCount": 1, "children": [{"nodeType": 1, "childNodeCount": 2}]});
        assert!(any_inside(&deep, is_hidden) && !any_inside(&json!({"nodeType": 1, "childNodeCount": 0}), is_hidden));
    }

    #[test]
    fn a_text_in_an_editor_is_no_field() {
        let text = Control { kind: "Text", editable: true, ..Control::default() };
        assert!(!text.shows_text() && Control { kind: "Edit", ..text.clone() }.shows_text());
        assert!(Control { value: "secret".into(), ..text }.shows_text()); // a field that the page calls a heading
    }
}
