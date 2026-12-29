//! --start: opens an app by its name in the Start menu, or what a path leads to (path.rs), or takes the window that it has. Explorer opens it, as after a click of the user.
//! So the app sees the real AppData, which a child of a packaged app such as Claude does not. And it cannot take the front: a child of the
//! program in front may, and the engine is one when the user works in the window in which Claude runs.

use super::browsers::{Browser, BROWSERS};
use super::desk::{
    answers, asleep, cloaked, exists, is_new, on_desktop, owner, pid_of, program, stop_flash, title, to_back, user_is_in, windows,
};
use super::verbs::text;
use super::{fail, path, seconds, App};
use crate::engine::run::Stop;
use crate::engine::text::{has, norm, perhaps, quote};
use crate::engine::{watch, win};
use crate::refuse;
use crate::start::wide;
use std::collections::HashSet;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use windows::core::{Interface, BSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_Arguments, PKEY_Link_TargetParsingPath};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::{VARIANT, VT_UI1, VT_VECTOR};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD;
use windows_sys::Win32::Foundation::FreeLibrary;
use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows_sys::Win32::System::LibraryLoader::{
    FindResourceW, LoadLibraryExW, LoadResource, LockResource, SizeofResource, LOAD_LIBRARY_AS_DATAFILE,
};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetShellWindow, GetWindowLongW, CREATEPROCESS_MANIFEST_RESOURCE_ID, GWL_STYLE, RT_MANIFEST, SW_SHOWNOACTIVATE, WS_CAPTION,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

/// The settings of Windows. Each of their pages has an address.
const ADDRESS: &str = "ms-settings:";
const SETTINGS: &str = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";

/// The link in the Start menu that stands for an app, as the shell names it. No header of Windows has it.
const BEST_SHORTCUT: PROPERTYKEY = PROPERTYKEY { fmtid: PKEY_AppUserModel_ID.fmtid, pid: 10 };

/// The seconds in which an app shows its window. A large project can need half a minute.
const OPENS: f64 = 60.0;
/// The seconds in which the user leaves the desktop.
const LEAVES: f64 = 20.0;

pub struct Entry {
    /// The name in the language of the user.
    pub called: String,
    /// What the shell opens.
    pub target: String,
    /// The windows of the app tell the taskbar the same id, if they tell one.
    pub id: String,
    pub program: Option<PathBuf>,
    /// It starts that program with something more, so not each of its windows is meant.
    pub more: bool,
    /// One of its names is all that was asked for, and not only has it in it.
    pub whole: bool,
    /// The file of its link in the Start menu.
    pub link: Option<PathBuf>,
    /// The document or the folder that the program opens.
    pub file: Option<PathBuf>,
}

impl Entry {
    pub fn owns(&self, window: isize) -> bool {
        let same =
            |program: &Path| !self.more && refuse::file_of(pid_of(window)).is_some_and(|file| norm_path(&file) == norm_path(program));
        id_of(window).is_some_and(|id| id.eq_ignore_ascii_case(&self.id)) || self.program.as_deref().is_some_and(same)
    }
}

fn norm_path(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// The id with which a window or its program stands in the taskbar.
pub fn id_of(window: isize) -> Option<String> {
    let own = || unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(window as _))?;
        BSTR::try_from(&store.GetValue(&PKEY_AppUserModel_ID)?)
    };
    own().ok().map(|id| id.to_string()).filter(|id| !id.is_empty()).or_else(|| package_id(pid_of(window)))
}

/// The id of a program from the Store.
pub fn package_id(pid: u32) -> Option<String> {
    let (process, mut id, mut size) = (refuse::process(pid)?, [0u16; 200], 200);
    let told = unsafe { GetApplicationUserModelId(process.as_raw_handle(), &mut size, id.as_mut_ptr()) } == 0;
    told.then(|| String::from_utf16_lossy(&id[..(size as usize).saturating_sub(1)]))
}

/// The windows that the user can see or has minimized. One of a closed app from the Store can be there still, but Windows hides it.
pub fn shown(without: &[u32]) -> Vec<isize> {
    windows(without).into_iter().filter(|w| *w != shell() && owner(*w) == *w && !title(*w).is_empty() && !cloaked(*w)).collect()
}

/// The desktop, a window of Explorer.
fn shell() -> isize {
    unsafe { GetShellWindow() as isize }
}

/// Works with the shell, which calls extensions of other programs: they want a thread like that of a window.
pub fn in_shell<T: Send + 'static>(work: impl FnOnce() -> windows::core::Result<T> + Send + 'static) -> Result<T, Stop> {
    let answer = win::limited(15, move || unsafe {
        let apartment = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let answer = work();
        if apartment.is_ok() {
            CoUninitialize();
        }
        answer
    });
    match answer {
        Some(Ok(answer)) => Ok(answer),
        Some(Err(e)) => fail(format!("FAILED: Explorer, which has the Start menu, did not do it: {e}")),
        None => fail("FAILED: Explorer, which has the Start menu, does not answer"),
    }
}

/// Apps of Windows whose id says something else than their English name.
const OTHER_NAMES: [(&str, &str); 8] = [
    ("Microsoft.ScreenSketch", "Snipping Tool"),
    ("Microsoft.Windows.Explorer", "File Explorer"),
    ("Microsoft.WindowsAlarms", "Clock"),
    ("Microsoft.WindowsSoundRecorder", "Voice Recorder"), // in Windows 10
    ("Microsoft.YourPhone", "Phone Link"),
    ("Microsoft.ZuneMusic", "Media Player"),
    ("Microsoft.ZuneVideo", "Movies & TV"),
    ("windows.immersivecontrolpanel", "Settings"),
];

/// An app of the Start menu with all that can name it.
struct Known {
    /// The name in the language of the user.
    called: String,
    id: String,
    program: Option<PathBuf>,
    /// What the program gets from the link, and the file of that.
    arguments: String,
    link: Option<PathBuf>,
    /// The names that are the same in every language.
    english: Vec<String>,
}

impl Known {
    fn new(called: String, id: String, program: Option<PathBuf>, arguments: String, link: Option<PathBuf>) -> Known {
        let stem = |file: &PathBuf| file.file_stem().map(|stem| stem.to_string_lossy().into_owned());
        let package = package_of(&id);
        let other = OTHER_NAMES.iter().find(|(known, _)| known.eq_ignore_ascii_case(package)).map(|(_, name)| name.to_string());
        // the names of other programs are the same everywhere, and their ids say little: "Example.Desktop", "dev.example.app"
        let of_windows = ["microsoft", "windows."].iter().any(|start| id.to_lowercase().starts_with(start)) && !id.contains('{');
        let parts = [package, id.split_once('!').map_or("", |(_, app)| app)];
        let parts = parts.into_iter().filter(|_| of_windows).filter_map(|part| part.rsplit('.').next()).filter(|part| *part != "App");
        let names =
            |part: &str| [part.strip_prefix("Windows").map(in_words), Some(in_words(part))].into_iter().flatten().collect::<Vec<_>>();
        // with arguments the program can be any one that opens something, as msiexec
        let own = program.as_ref().filter(|_| arguments.is_empty()).and_then(stem);
        let mut english: Vec<String> =
            other.into_iter().chain(link.as_ref().and_then(stem)).chain(parts.flat_map(names)).chain(own).collect();
        let mut told = HashSet::from([letters(&called)]);
        english.retain(|name| letters(name).chars().count() > 2 && told.insert(letters(name)));
        Known { called, id, program, arguments, link, english }
    }

    /// How well the app fits a name, the best first. A whole name is better than a part of one, and then the name in the language of the user is
    /// better than the others.
    fn fits(&self, wanted: &str) -> Option<u8> {
        let (id, name) = (wanted.trim(), norm(wanted));
        let file = letters(name.strip_suffix(".exe").unwrap_or(&name));
        if norm(&self.called) == name || [self.id.as_str(), package_of(&self.id)].iter().any(|own| own.eq_ignore_ascii_case(id)) {
            Some(0)
        } else if self.english.iter().any(|own| letters(own) == file) {
            Some(1)
        } else if has(wanted, &self.called) {
            Some(2)
        } else {
            self.english.iter().any(|own| has(wanted, own)).then_some(3)
        }
    }

    /// Two links can open the same.
    fn same(&self, other: &Known) -> bool {
        let program = |known: &Known| known.program.as_deref().map(norm_path);
        self.id == other.id || self.program.is_some() && program(self) == program(other) && self.arguments == other.arguments
    }
}

/// "Microsoft.WindowsCalculator" of "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", and all of an id without a package.
fn package_of(id: &str) -> &str {
    id.split_once('!').and_then(|(family, _)| family.rsplit_once('_')).map_or(id, |(package, _)| package)
}

/// "SoundRecorder" as "Sound Recorder".
fn in_words(name: &str) -> String {
    let (letters, mut words) = (name.chars().collect::<Vec<_>>(), String::new());
    for (i, c) in letters.iter().enumerate() {
        let after_small = i > 0 && letters[i - 1].is_lowercase();
        let before_small = i > 0 && letters[i - 1].is_uppercase() && letters.get(i + 1).is_some_and(|next| next.is_lowercase());
        if c.is_uppercase() && (after_small || before_small) {
            words.push(' ');
        }
        words.push(*c);
    }
    words
}

/// Only the letters and digits of a name.
fn letters(name: &str) -> String {
    norm(name).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The app that the name fits best. Err: the end of the message why there is none, or not only one.
fn best(wanted: &str, all: Vec<Known>) -> Result<Known, String> {
    let Some(rate) = all.iter().filter_map(|known| known.fits(wanted)).min() else {
        let names = all.iter().flat_map(|known| [&known.called].into_iter().chain(&known.english));
        return Err(format!(
            "no app in the Start menu has the name \"{wanted}\"{}",
            perhaps(wanted, names, |name| ("app", name), |_| true)
        ));
    };
    let mut found: Vec<Known> = Vec::new();
    for known in all {
        if known.fits(wanted) == Some(rate) && !found.iter().any(|other| other.same(&known)) {
            found.push(known);
        }
    }
    if found.len() > 1 {
        // "Audacity 4.0" and not "Uninstall Audacity 4.0"
        let mut begin = (0..found.len()).filter(|i| norm(&found[*i].called).starts_with(&norm(wanted)));
        if let (Some(one), None) = (begin.next(), begin.next()) {
            return Ok(found.swap_remove(one));
        }
    }
    if found.len() == 1 {
        return Ok(found.remove(0));
    }
    let twice = |known: &Known| found.iter().filter(|other| norm(&other.called) == norm(&known.called)).count() > 1;
    let line = |known: &Known| quote(if twice(known) { &known.id } else { &known.called }, 200);
    let lines: Vec<String> = found.iter().take(8).map(line).collect();
    let more = if found.len() > 8 { format!(" and {} more", found.len() - 8) } else { String::new() };
    Err(format!("{} apps in the Start menu fit \"{wanted}\" equally well, so none was started: {}{more}", found.len(), lines.join(", ")))
}

/// The file of the link behind an entry. Its name stays English where the Start menu shows another one.
unsafe fn link_of(item: &IShellItem2) -> Option<PathBuf> {
    let list = item.GetProperty(&BEST_SHORTCUT).ok()?;
    let value = &list.Anonymous.Anonymous;
    let bytes = value.Anonymous.caub;
    if value.vt != VT_VECTOR | VT_UI1 || bytes.cElems < 2 {
        return None;
    }
    let mut path = [0u16; 260];
    SHGetPathFromIDListW(bytes.pElems.cast(), &mut path).ok().ok()?;
    Some(String::from_utf16_lossy(&path[..path.iter().position(|unit| *unit == 0)?]).into())
}

/// Each entry of the Start menu with its name in the language of the user.
unsafe fn start_menu() -> windows::core::Result<Vec<(String, IShellItem)>> {
    let folder: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide("shell:AppsFolder".as_ref()).as_ptr()), None)?;
    let every: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    let mut entries = Vec::new();
    loop {
        let mut item = [None];
        let _ = every.Next(&mut item, None);
        let [Some(item)] = item else { break };
        if let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
            entries.push((taken(name), item));
        }
    }
    Ok(entries)
}

unsafe fn known(called: String, item: &IShellItem) -> windows::core::Result<Known> {
    let id = taken(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)?);
    let link: IShellItem2 = item.cast()?;
    let text = |key: &PROPERTYKEY| link.GetString(key).ok().map(taken).filter(|text| !text.is_empty());
    let program = text(&PKEY_Link_TargetParsingPath).map(PathBuf::from);
    Ok(Known::new(called, id, program, text(&PKEY_Link_Arguments).unwrap_or_default(), link_of(&link)))
}

/// The names of the apps in the Start menu that only the user may use, and why. None when Windows does not answer now.
pub fn user_only() -> Option<Vec<(String, &'static str)>> {
    in_shell(|| unsafe {
        let all = start_menu()?.into_iter().filter_map(|(called, item)| known(called, &item).ok());
        let refused = |app: Known| Some((refuse::entry(app.program.as_deref(), &app.called, &app.id)?, app));
        Ok(all
            .filter_map(refused)
            .flat_map(|(why, app)| app.english.into_iter().chain([app.called]).map(move |name| (name, why)))
            .collect())
    })
    .ok()
}

/// The entry of the Start menu that the name fits best.
pub fn entry(name: &str) -> Result<Entry, Stop> {
    let wanted = name.to_string();
    let found = in_shell(move || unsafe {
        let mut entries = start_menu()?;
        if entries.iter().any(|(called, _)| norm(called) == norm(&wanted)) {
            entries.retain(|(called, _)| norm(called) == norm(&wanted)); // the rest takes longer to read
        }
        // one that Windows cannot read must not stop the others
        Ok(best(&wanted, entries.into_iter().filter_map(|(called, item)| known(called, &item).ok()).collect()))
    })?;
    match found {
        Ok(known) => {
            let whole = known.fits(name).is_some_and(|rate| rate < 2);
            let Known { called, id, program, arguments, link, .. } = known;
            Ok(Entry {
                called,
                target: format!(r"shell:AppsFolder\{id}"),
                id,
                program,
                more: !arguments.is_empty(),
                whole,
                link,
                file: None,
            })
        }
        Err(why) => fail(format!("FAILED: {why}")),
    }
}

/// A text that the shell has made for the caller.
pub fn taken(text: PWSTR) -> String {
    let own = unsafe { text.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    own
}

/// Lets Explorer open something and show its window in this way. Where it is not the shell, the engine does it. A program begins in the folder of
/// the file, as after a double click.
pub fn open(target: String, show: i32) -> Result<(), Stop> {
    let place = Path::new(&target).parent().filter(|folder| folder.is_absolute()).map(|folder| folder.to_string_lossy().into_owned());
    in_shell(move || unsafe {
        if shell() == 0 {
            let (open, target, place) = (wide("open".as_ref()), wide(target.as_ref()), place.map(|place| wide(place.as_ref())));
            let place = PCWSTR(place.as_ref().map_or(std::ptr::null(), |place| place.as_ptr()));
            let answer = ShellExecuteW(None, PCWSTR(open.as_ptr()), PCWSTR(target.as_ptr()), None, place, SHOW_WINDOW_CMD(show));
            return if answer.0 as usize > 32 { Ok(()) } else { Err(windows::core::Error::from_win32()) };
        }
        let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let desktop = all.FindWindowSW(&VARIANT::from(0), &VARIANT::default(), SWC_DESKTOP, &mut 0, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
        // Explorer gives it only as an IDispatch first
        let folder: IShellFolderViewDual = browser.QueryActiveShellView()?.GetItemObject::<IDispatch>(SVGIO_BACKGROUND)?.cast()?;
        let explorer: IShellDispatch2 = folder.Application()?.cast()?;
        let none = VARIANT::default();
        let place = place.map_or(VARIANT::default(), |place| VARIANT::from(place.as_str()));
        explorer.ShellExecute(&BSTR::from(target), &none, &place, &VARIANT::from("open"), &VARIANT::from(show))
    })
}

const ASKS: &str = "ConsentPromptBehaviorAdmin";

/// What is chosen for the questions of Windows about more rights.
fn policy(name: &str) -> Option<u32> {
    const POLICY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System";
    let (key, name, mut value, mut size) = (wide(POLICY.as_ref()), wide(name.as_ref()), 0u32, 4);
    let to = (&raw mut value).cast();
    let read =
        unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), to, &mut size) };
    (read == 0).then_some(value)
}

/// Whether Windows asks before it gives a program more rights. An administrator can have switched that off.
fn asks_the_user() -> bool {
    policy("EnableLUA") != Some(0) && policy(ASKS) != Some(0)
}

/// "Run as administrator" in the properties of a link: a flag in its file.
fn link_wants_more_rights(link: &Path) -> bool {
    std::fs::read(link).is_ok_and(|file| file.get(21).is_some_and(|flags| flags & 0x20 != 0))
}

/// Whether a program says in its manifest that it wants more rights than other ones. Windows gives them to a few of its own without a question,
/// unless the user has chosen that it always asks. `asks`: what is chosen for administrators.
fn wants_more_rights(program: &Path, asks: Option<u32>) -> bool {
    // "Run this program as an administrator" in its properties
    const LAYERS: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
    let chosen = |root| text(root, LAYERS, &program.to_string_lossy()).is_some_and(|flags| flags.contains("RUNASADMIN"));
    if chosen(HKEY_CURRENT_USER) || chosen(HKEY_LOCAL_MACHINE) {
        return true;
    }
    // Windows opens its own consoles without a question, unless it always asks. One of another maker is not among them
    if program.extension().is_some_and(|end| end.eq_ignore_ascii_case("msc")) {
        let windows = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase() + "\\";
        return asks.is_some_and(|asks| asks != 5) || !program.to_string_lossy().to_lowercase().starts_with(&windows);
    }
    let file = wide(program.as_os_str());
    unsafe {
        let module = LoadLibraryExW(file.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_AS_DATAFILE);
        if module.is_null() {
            return false;
        }
        let found = FindResourceW(module, CREATEPROCESS_MANIFEST_RESOURCE_ID as usize as *const u16, RT_MANIFEST);
        let (data, size) = (LockResource(LoadResource(module, found)), SizeofResource(module, found) as usize);
        let bytes = if found.is_null() || data.is_null() { &[][..] } else { std::slice::from_raw_parts(data.cast::<u8>(), size) };
        let text = String::from_utf8_lossy(bytes).replace(char::is_whitespace, "").to_lowercase();
        FreeLibrary(module);
        let quietly = asks.is_none_or(|asks| asks == 5)
            && text.split("autoelevate").nth(1).and_then(|rest| rest.split_once('>')).is_some_and(|(_, rest)| rest.starts_with("true"));
        !quietly && ["requireadministrator", "highestavailable"].iter().any(|level| text.contains(level))
    }
}

/// Why this app is not started, for `hands` too. None when nothing speaks against it.
pub fn not_started(entry: &Entry) -> Option<String> {
    if entry.id.contains("://") {
        Some(format!("\"{}\" is a link to a website; use --open URL", entry.called))
    } else if asks_the_user()
        && (entry.link.as_deref().is_some_and(link_wants_more_rights)
            || entry.program.as_deref().is_some_and(|program| wants_more_rights(program, policy(ASKS))))
    {
        Some(format!(
            "{} wants more rights, and the question of Windows for them would cover the screen of the user, so it was not started. Ask the user to open it",
            entry.whose()
        ))
    } else {
        None
    }
}

/// Whether the user works on the desktop, or did a moment ago.
pub fn works_on_desktop() -> bool {
    on_desktop() && win::idle() <= seconds(10.0)
}

impl App<'_, '_> {
    /// The app is the WINDOW of the next steps.
    pub fn start(&mut self, name: &str) -> Result<(), Stop> {
        let page = name.get(..ADDRESS.len()).is_some_and(|start| start.eq_ignore_ascii_case(ADDRESS));
        let entry = if page {
            Entry {
                called: "Settings".into(),
                target: name.into(),
                id: SETTINGS.into(),
                program: None,
                more: false,
                whole: true,
                link: None,
                file: None,
            }
        } else if let Some(path) = path::given(name) {
            path::entry(path)?
        } else {
            entry(name)?
        };
        let app = if entry.file.is_some() { "" } else { &entry.called }; // the name of a document says nothing about its program
        if let Some(why) = refuse::entry(entry.program.as_deref(), app, &entry.id) {
            return fail(format!("REFUSED: {} {why}", entry.whose()));
        }
        let stem = entry.program.as_deref().and_then(Path::file_stem).map(|stem| stem.to_string_lossy().to_lowercase()).unwrap_or_default();
        // the one of Brave is called chrome_proxy.exe too
        let beside = |browser: &Browser| {
            let main = entry.program.as_deref().map(|program| program.with_file_name(format!("{}.exe", browser.program)));
            stem.ends_with("_proxy") && main.is_some_and(|main| main.is_file())
        };
        if let Some(browser) = BROWSERS.iter().find(|browser| stem == browser.program || beside(browser)) {
            let (called, window) = (browser.called, browser.window);
            if entry.file.is_some() {
                return fail(format!("FAILED: \"{}\" opens in the user's {called}, and {window} --open takes only the address of a website, so it was not opened. Read the file itself, or ask the user to open it", entry.called));
            }
            return fail(format!("FAILED: \"{}\" opens in the user's {called}; use {window} --open URL", entry.called));
        }
        let folder = entry.file.as_deref().is_some_and(Path::is_dir);
        if shell() == 0 && (entry.id.contains('!') || folder) {
            let what = if folder { "is a folder" } else { "is an app of the Store" };
            return fail(format!("FAILED: \"{}\" {what}, and only Explorer opens these, which does not run here", entry.called));
        }
        let own = self.run.own_chrome();
        let before = shown(&own);
        let mut mine: Vec<isize> = match entry.file {
            Some(_) => entry.showing(&before),
            None => before.iter().copied().filter(|w| entry.owns(*w)).collect(),
        };
        if !mine.iter().all(|w| asleep(*w)) {
            mine.retain(|w| !asleep(*w));
        }
        let there = !mine.is_empty();
        if let Some(why) = not_started(&entry).filter(|_| !there) {
            return fail(format!("FAILED: {why}"));
        }
        let changes = |w: &isize| page && mine.contains(w) || entry.file.is_some() && !there && entry.opens_in(*w);
        for window in before.iter().filter(|w| changes(w)) {
            self.free(*window)?; // it leaves the page or the document there, but not into their typing
        }
        let (entry, opens) = (Arc::new(entry), !there || page);
        if opens {
            self.leave_desktop()?;
            let its = entry.clone();
            watch::starts(move |window| its.opens_in(window), seconds(OPENS));
            self.mark(0.3);
            self.s.sent = true;
            open(entry.target.clone(), SW_SHOWNOACTIVATE)?;
            if !there {
                mine = vec![self.its_window(&entry, &before, &own)?];
            }
        }
        let there = before.contains(&mine[0]); // the program can show a file in a window that it had
        self.s.there = there;
        self.s.kept = mine.iter().map(|w| (*w, title(*w))).collect();
        self.s.pids = mine.iter().map(|w| pid_of(*w)).collect();
        self.s.program = program(mine[0]).to_lowercase();
        self.s.window = title(mine[0]);
        self.windows()?; // fails for one that only the user may use
        if opens {
            // the frame comes first, and what is in it a moment later
            let start = Instant::now();
            self.until(5.0, 0.03, |app| {
                let every = app.controls(true)?;
                let quiet = app.last_change().is_none_or(|t| t.elapsed() > seconds(0.3));
                Ok(quiet && start.elapsed() > seconds(0.3) && every.iter().filter(|c| c.can_use() && !c.of_frame()).count() > 3)
            })?;
        }
        self.s.acted = None;
        self.get_ready(true)?;
        if !there {
            stop_flash(mine[0]);
        }
        let (called, later) = (&entry.called, format!("WINDOW for later runs: {}", quote(&title(mine[0]), 90)));
        self.run.say(&match entry.file {
            Some(_) if !opens && !folder => format!("\"{called}\" is open already, as the title of its window says. {later}"),
            Some(_) if there && opens => format!("opened \"{called}\" in a window that its program had open before. {later}"),
            Some(_) if opens => format!("opened \"{called}\" behind the windows of the user. {later}"),
            _ if there => format!("\"{called}\" is open already. {later}"),
            _ => format!("started \"{called}\" behind the windows of the user. {later}"),
        });
        if entry.file.is_some() && entry.showing(&mine).is_empty() {
            self.run.say("note: this window is new, but its title does not name the file, so look whether it shows it");
        }
        Ok(())
    }

    /// Waits while the user works on the desktop: from there each new window may take the front.
    pub fn leave_desktop(&mut self) -> Result<(), Stop> {
        if self.until(LEAVES, 0.1, |app| app.run.alive().map(|()| !works_on_desktop()))? {
            return Ok(());
        }
        fail("FAILED: the user is working on the desktop, and a window that opens now would take their keyboard; try again when they have left it")
    }

    /// Waits for the window of an app that has just started, and puts it behind the others. A file can also come in a window that was there before.
    fn its_window(&mut self, entry: &Entry, before: &[isize], own: &[u32]) -> Result<isize, Stop> {
        let style = |w: isize| unsafe { GetWindowLongW(w as _, GWL_STYLE) as u32 };
        let framed = |w: isize| style(w) & WS_CAPTION == WS_CAPTION;
        // a program that ran before can have the name in a title too, as the folder that the user has just opened
        let named = |w: isize| has(&entry.called, &title(w)) && (is_new(w) || !user_is_in(w));
        let (start, mut new, mut found, mut nameless) = (Instant::now(), Vec::new(), None, None::<Instant>);
        self.until(OPENS, if entry.file.is_some() { 0.05 } else { 0.01 }, |app| {
            app.run.alive()?;
            let (all, waited) = (shown(own), start.elapsed());
            let over = waited > seconds(OPENS - 1.0);
            // A picture without a frame can stand there until the app is ready. An app that draws its frame itself still has the bits for the
            // buttons in it, and a mere picture has none.
            let ready =
                |w: &isize| framed(*w) || waited > seconds(5.0) && style(*w) & (WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX) != 0 || over;
            found = entry.showing(&all).into_iter().find(ready);
            if found.is_some() {
                return Ok(true);
            }
            new = all.into_iter().filter(|w| !before.contains(w)).collect();
            let mine: Vec<isize> = new.iter().copied().filter(|w| entry.owns(*w) || named(*w)).collect();
            let framed = |sure: &dyn Fn(isize) -> bool| mine.iter().copied().find(|w| framed(*w) && sure(*w));
            found = framed(&|w| entry.owns(w)).or_else(|| framed(&is_new));
            if waited > seconds(1.5) {
                found = found.or_else(|| mine.iter().copied().find(ready));
            }
            if let Some(window) = found.filter(|_| entry.file.is_some() && !over) {
                // the title names the file only when the program has read it, and not every program does it
                let since = nameless.get_or_insert_with(Instant::now).elapsed();
                found = found.filter(|_| since > seconds(3.0) && answers(window));
            }
            Ok(found.is_some())
        })?;
        let Some(window) = found.filter(|w| exists(*w)) else {
            if entry.file.is_some() {
                let its: Vec<String> = windows(own)
                    .into_iter()
                    .filter(|w| entry.opens_in(*w))
                    .map(title)
                    .filter(|t| !t.is_empty())
                    .map(|t| quote(&t, 90))
                    .collect();
                let its = if its.is_empty() {
                    "The program has no window".into()
                } else {
                    format!("The windows of the program are {}", its.join(", "))
                };
                return fail(format!(
                    "FAILED: \"{}\" was opened, but in {OPENS} s no new window has come, and the title of none names it. {its}",
                    entry.called
                ));
            }
            let others: Vec<String> = new.iter().map(|w| quote(&title(*w), 90)).collect();
            let others = if others.is_empty() { String::new() } else { format!(". New is only {}", others.join(", ")) };
            return fail(format!(
                "FAILED: \"{}\" was started, but no window of it has come in {OPENS} s{others}. It can wait for a permission that only the user gives, or stand in the taskbar",
                entry.called
            ));
        };
        if !before.contains(&window) {
            win::limited(2, move || to_back(window));
        }
        Ok(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apps of a Windows in another language, and some of other makers.
    fn apps() -> Vec<Known> {
        let store = |called: &str, id: &str| Known::new(called.into(), id.into(), None, String::new(), None);
        let link = |called: &str, id: &str, program: &str, arguments: &str, link: &str| {
            let menu = Path::new(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs");
            Known::new(called.into(), id.into(), Some(program.into()), arguments.into(), Some(menu.join(link)))
        };
        vec![
            store("Calculadora", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            store("Bloco de Notas", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
            store("Fotos", "Microsoft.Windows.Photos_8wekyb3d8bbwe!App"),
            store("Relógio", "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App"),
            store("Ferramenta de Captura", "Microsoft.ScreenSketch_8wekyb3d8bbwe!App"),
            store("Gravador de Som", "Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe!App"),
            store("Correio", "microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.mail"),
            store("Calendário", "microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.calendar"),
            store("Explorador de Arquivos", "Microsoft.Windows.Explorer"),
            store("Painel de Controle", "Microsoft.Windows.ControlPanel"),
            store("Loja", "Example.Desktop_0123456789abc!Example.Desktop"),
            link("Mapa de Caracteres", r"{1AC1}\charmap.exe", r"C:\Windows\System32\charmap.exe", "", "Character Map.lnk"),
            link("Gerenciador de Tarefas", "Microsoft.AutoGenerated.{2412}", r"C:\Windows\System32\Taskmgr.exe", "/7", "Task Manager.lnk"),
            link("Photos of Example", "Example.Photos", r"C:\Example\gallery.exe", "", "Photos of Example.lnk"),
            link("Desinstalar Example", "Microsoft.AutoGenerated.{1006}", r"C:\Windows\System32\msiexec.exe", "/x 1", "Remove Example.lnk"),
            link("Studio 2019", "Studio.1", r"C:\Studio\19.exe", "", "Studio 2019.lnk"),
            link("Studio 2022", "Studio.2", r"C:\Studio\22.exe", "", "Studio 2022.lnk"),
            link("Studio 2022 Preview", "Studio.3", r"C:\Studio\23.exe", "", "Studio 2022 Preview.lnk"),
            link("Sketch Professional Edition", "Sketch.1", r"C:\Sketch\sk.exe", "", "Sketch Professional Edition.lnk"),
            link("Uninstall Sketch", "Sketch.2", r"C:\Sketch\un.exe", "", "Uninstall Sketch.lnk"),
            link("Editor", "Editor.1", r"C:\Editor\editor.exe", "", "Editor.lnk"),
            link("Editor", "Editor.2", r"C:\EDITOR\editor.exe", "", "Editor (2).lnk"),
            link("Tool", "Tool.1", r"C:\Tool\1.exe", "", "Tool.lnk"),
            link("Tool", "Tool.2", r"C:\Tool\2.exe", "", "Tool.lnk"),
        ]
    }

    #[test]
    fn an_app_is_known_by_its_name_in_english_too() {
        for (wanted, called) in [
            ("calculadora", "Calculadora"),
            ("Calculator", "Calculadora"),
            ("Windows Calculator", "Calculadora"),
            ("Microsoft.WindowsCalculator", "Calculadora"),
            ("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculadora"),
            ("Notepad", "Bloco de Notas"),
            ("notepad.exe", "Bloco de Notas"),
            ("Photos", "Fotos"), // and not the longer name that has the word in it
            ("Photos of", "Photos of Example"),
            ("Clock", "Relógio"),
            ("Snipping Tool", "Ferramenta de Captura"),
            ("Sound Recorder", "Gravador de Som"),
            ("Voice Recorder", "Gravador de Som"),
            ("Recorder", "Gravador de Som"),
            ("Mail", "Correio"),
            ("File Explorer", "Explorador de Arquivos"),
            ("Control Panel", "Painel de Controle"),
            ("Character Map", "Mapa de Caracteres"),
            ("charmap", "Mapa de Caracteres"),
            ("Task Manager", "Gerenciador de Tarefas"),
            ("Studio 2022", "Studio 2022"),
            ("Sketch", "Sketch Professional Edition"), // and not "Uninstall Sketch"
            ("Editor", "Editor"),                      // two links to one program
        ] {
            assert_eq!(best(wanted, apps()).map(|known| known.called), Ok(called.to_string()), "{wanted}");
        }
    }

    #[test]
    fn a_program_that_wants_more_rights() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let quiet = r"System32\msconfig.exe"; // gets them without a question, unless Windows always asks
        let console = r"System32\services.msc";
        for (file, asks, wants) in [
            ("regedit.exe", 5, true),
            (quiet, 5, false),
            (quiet, 2, true),
            (console, 5, false),
            (console, 2, true),
            (r"C:\Apps\of another maker.msc", 5, true),
            (r"System32\charmap.exe", 2, false),
            ("none.exe", 2, false),
        ] {
            assert_eq!(wants_more_rights(&windows.join(file), Some(asks)), wants, "{file}, {asks}");
        }
        let link = std::env::temp_dir().join(format!("offhandy-{}.lnk", std::process::id()));
        for (flags, wants) in [(0x20, true), (0x80, false)] {
            std::fs::write(&link, [&[0; 21][..], &[flags, 0]].concat()).unwrap();
            assert_eq!(link_wants_more_rights(&link), wants);
        }
        std::fs::remove_file(link).unwrap();
    }

    #[test]
    fn an_app_that_nobody_named_does_not_start() {
        for (wanted, why) in [
            (
                "Internet Explorer",
                "no app in the Start menu has the name \"Internet Explorer\". Perhaps you mean app \"Explorer\" or app \"File Explorer\"",
            ),
            ("Calculater", "no app in the Start menu has the name \"Calculater\". Perhaps you mean app \"Calculator\""),
            ("msiexec", "no app in the Start menu has the name \"msiexec\""),
            ("Desktop", "no app in the Start menu has the name \"Desktop\""),
            (r"C:\Windows\System32\charmap.exe", "no app in the Start menu has the name"),
            ("App", "no app in the Start menu has the name \"App\""),
            ("...", "no app in the Start menu has the name \"...\""),
            (
                "Studio",
                "3 apps in the Start menu fit \"Studio\" equally well, so none was started: \"Studio 2019\", \"Studio 2022\", \"Studio 2022 Preview\"",
            ),
            ("Tool", "2 apps in the Start menu fit \"Tool\" equally well, so none was started: \"Tool.1\", \"Tool.2\""),
        ] {
            let told = best(wanted, apps()).map(|known| known.called);
            assert!(told.as_ref().is_err_and(|told| told.starts_with(why)), "{wanted}: {told:?}");
        }
    }
}
