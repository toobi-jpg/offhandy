//! The entries of the menus for files that open what only the user may use: "Open in Terminal" of File Explorer, and the names in its menu "Open
//! with". They have other names in each language and on each PC, so Windows tells them: the verbs of the registry with their commands, what a
//! package from the Store or an editor adds, and the names of the apps.

use super::context::is_menu_of;
use super::desk::{class, is_chrome, program};
use super::files::{is_explorer, may_open_chosen};
use super::menu::{bare, program_windows};
use super::start::{in_shell, taken, user_only};
use super::uia::Control;
use super::{fail, App};
use crate::engine::run::Stop;
use crate::engine::text::cut;
use crate::refuse;
use crate::start::wide;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL, REGDB_E_CLASSNOTREG};
use windows::Win32::System::Com::{CLSIDFromString, CoCreateInstance, CLSCTX_LOCAL_SERVER};
use windows::Win32::UI::Shell::IExplorerCommand;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};
use windows_sys::Win32::UI::Shell::{AssocQueryStringW, SHLoadIndirectString, ASSOCF_INIT_BYEXENAME, ASSOCSTR_FRIENDLYAPPNAME};
use windows_sys::Win32::UI::WindowsAndMessaging::EnumChildWindows;

/// The names, and why each is for the user only.
type Names = HashMap<String, &'static str>;

/// The verbs of these are in the menu of every file, folder or drive, or of the empty place around them.
const EVERYWHERE: [&str; 9] = [
    "*",
    "AllFilesystemObjects",
    "DesktopBackground",
    "Directory",
    r"Directory\Background",
    "Drive",
    "Folder",
    "LibraryFolder",
    r"LibraryFolder\Background",
];

/// Why only the user takes a program that runs scripts.
const RUNS: &str = "runs scripts, and only the user does that";

/// The verbs of the bar and the menu "File" of File Explorer.
const COMMAND_STORE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CommandStore\shell";

/// Verbs that Windows names itself. Their names are those of harmless entries too.
const PLAIN: [&str; 7] = ["open", "opennew", "edit", "explore", "find", "print", "printto"];

/// "Open", "Run as administrator" and "Run as different user" for what is chosen in a list of files, and the names that "Open" has there for some
/// types: "Install", "Repair", "Uninstall" and "Apply Patch", "Merge", "Open with Command Prompt", "Run with PowerShell", "Open with Control
/// Panel", and "Configure" and "Install" of a screen saver.
const OPEN: [&str; 13] = [
    "@shell32.dll,-12850",
    "@shell32.dll,-37417",
    "@shell32.dll,-50944",
    r"@%SystemRoot%\System32\msimsg.dll,-36",
    r"@%SystemRoot%\System32\msimsg.dll,-37",
    r"@%SystemRoot%\System32\msimsg.dll,-38",
    r"@%SystemRoot%\System32\msimsg.dll,-39",
    r"@%SystemRoot%\regedit.exe,-310",
    r"@%SystemRoot%\System32\wshext.dll,-4511",
    r"@%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe,-108",
    "@shell32.dll,-10208",
    "@shell32.dll,-10209",
    "@shell32.dll,-10210",
];

/// Whether an entry with this name opens what is chosen in a list of files.
fn opens(name: &str) -> bool {
    let test = text(HKEY_CLASSES_ROOT, r"scrfile\shell\open", ""); // "Test" of a screen saver
    OPEN.iter().map(|open| (*open).into()).chain(test).any(|open| plain(&shown(open)) == name)
}

/// A verb: its key, its name as the registry has it, and the program that it starts.
struct Verb {
    key: String,
    name: String,
    program: Option<PathBuf>,
}

/// The names of those verbs that start what only the user may use.
fn names_of(verbs: Vec<Verb>) -> Names {
    let why = |verb: &Verb| match &verb.program {
        Some(file) => refuse::program(file),
        // those of Windows itself have no command, but their keys are the same in every language: "Windows.location.Powershell"
        None => ["cmd", "powershell"]
            .iter()
            .find(|shell| verb.key.to_lowercase().rsplit('.').next().is_some_and(|key| key.starts_with(*shell)))
            .and_then(|shell| refuse::program(Path::new(shell))),
    };
    let named = verbs.into_iter().filter(|verb| !verb.name.is_empty() && !PLAIN.contains(&verb.key.to_lowercase().as_str()));
    named.filter_map(|verb| Some((why(&verb)?, verb))).map(|(why, verb)| (plain(&shown(verb.name)), why)).collect()
}

/// A name without the sign for its key: "Open w&ith Code", and "Code で開く(&I)" in languages with other letters.
fn plain(name: &str) -> String {
    let name = bare(&name.replace("&&", "\0").replace('&', "").replace('\0', "&"));
    let letter = |rest: &str| rest.chars().count() == 2 && rest.ends_with(')');
    match name.rsplit_once('(') {
        Some((before, rest)) if letter(rest) => bare(before),
        _ => name,
    }
}

/// The program that a command starts. Its path can have spaces without standing in quotation marks.
fn program_of(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let file = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => match command.to_ascii_lowercase().find(".exe") {
            Some(at) => &command[..at + 4],
            None => command.split(' ').next()?,
        },
    };
    (!file.is_empty()).then(|| file.into())
}

/// A text of the registry. The name "" is the text of the key itself.
pub fn text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name, mut text, mut size) = (wide(key.as_ref()), wide(name.as_ref()), [0u16; 2048], 4096);
    let answer =
        unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
    let text = String::from_utf16_lossy(text.split(|unit| *unit == 0).next()?);
    (answer == 0 && !text.is_empty()).then_some(text)
}

/// The names of the keys in this one.
fn keys(root: HKEY, key: &str) -> Vec<String> {
    let (key, mut open, mut names) = (wide(key.as_ref()), ptr::null_mut(), Vec::new());
    if unsafe { RegOpenKeyExW(root, key.as_ptr(), 0, KEY_READ, &mut open) } != 0 {
        return names;
    }
    loop {
        let (mut name, mut size) = ([0u16; 256], 256);
        let (at, none) = (names.len() as u32, ptr::null_mut());
        if unsafe { RegEnumKeyExW(open, at, name.as_mut_ptr(), &mut size, ptr::null(), none, ptr::null_mut(), ptr::null_mut()) } != 0 {
            break;
        }
        names.push(String::from_utf16_lossy(&name[..size as usize]));
    }
    unsafe { RegCloseKey(open) };
    names
}

/// A text as Windows shows it: "@shell32.dll,-8506" stands for one in the language of the user.
fn shown(text: String) -> String {
    let (from, mut out) = (wide(text.as_ref()), [0u16; 512]);
    if !text.starts_with('@') || unsafe { SHLoadIndirectString(from.as_ptr(), out.as_mut_ptr(), 512, ptr::null()) } != 0 {
        return text;
    }
    String::from_utf16_lossy(out.split(|unit| *unit == 0).next().unwrap_or_default())
}

/// The verbs in this key, and those in the menus that they open.
fn verbs(root: HKEY, shell: &str, depth: usize, out: &mut Vec<Verb>) {
    for key in keys(root, shell) {
        let at = format!(r"{shell}\{key}");
        let name = text(root, &at, "MUIVerb").or_else(|| text(root, &at, "")).unwrap_or_default();
        if depth > 0 {
            verbs(root, &format!(r"{at}\shell"), depth - 1, out);
            if let Some(other) = text(root, &at, "ExtendedSubCommandsKey") {
                verbs(HKEY_CLASSES_ROOT, &format!(r"{other}\shell"), depth - 1, out);
            }
        }
        let program = text(root, &format!(r"{at}\command"), "").and_then(|command| program_of(&command));
        out.push(Verb { key, name, program });
    }
}

/// The names that the packages of refused programs give their entries, as Windows Terminal does. Their own code tells them, in a process of
/// Windows, as it does for File Explorer.
fn ask_packages() -> Option<Answer> {
    const PACKAGES: &str = r"PackagedCom\Package";
    const FOLDERS: &str = r"Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";
    let mut classes = Vec::new();
    for id in keys(HKEY_CLASSES_ROOT, PACKAGES) {
        let folder = text(HKEY_CLASSES_ROOT, &format!(r"{FOLDERS}\{id}"), "PackageRootFolder").unwrap_or_default();
        let Some(why) = refuse::package(&id, Path::new(&folder)) else { continue };
        let of = format!(r"{PACKAGES}\{id}\Class");
        // the others are programs of the package, and to ask one would start it
        let library = |class: &String| text(HKEY_CLASSES_ROOT, &format!(r"{of}\{class}"), "DllPath").is_some();
        classes.extend(keys(HKEY_CLASSES_ROOT, &of).into_iter().filter(library).map(|class| (class, why)));
    }
    if classes.is_empty() {
        return Some((Names::new(), true));
    }
    let title = |class: &str| unsafe {
        let id = CLSIDFromString(PCWSTR(wide(class.as_ref()).as_ptr()))?;
        CoCreateInstance::<_, IExplorerCommand>(&id, None, CLSCTX_LOCAL_SERVER)?.GetTitle(None).map(taken)
    };
    in_shell(move || {
        let (mut names, mut complete) = (Names::new(), true);
        for (class, why) in classes {
            match title(&class) {
                Ok(name) => _ = names.insert(plain(&name), why),
                // one that gives no name has no entry in File Explorer either
                Err(e) => complete &= [E_NOINTERFACE, E_NOTIMPL, REGDB_E_CLASSNOTREG].contains(&e.code()),
            }
        }
        names.remove("");
        Ok((names, complete))
    })
    .ok()
}

/// The names, and whether these are all.
type Answer = (Names, bool);

/// Asks Windows, and keeps a complete answer.
fn once(kept: &Mutex<Option<Arc<Names>>>, ask: impl FnOnce() -> Option<Answer>) -> (Arc<Names>, bool) {
    let Ok(mut kept) = kept.lock() else { return Default::default() };
    if let Some(names) = &*kept {
        return (names.clone(), true);
    }
    let (names, complete) = ask().unwrap_or_default();
    let names = Arc::new(names);
    *kept = complete.then(|| names.clone());
    (names, complete)
}

/// The names of the entries of packages.
fn packaged() -> (Arc<Names>, bool) {
    static NAMES: Mutex<Option<Arc<Names>>> = Mutex::new(None);
    once(&NAMES, ask_packages)
}

/// The names of entries that nobody but the user takes, in the menu of any program: file managers show those of File Explorer too.
fn anywhere() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut all = Vec::new();
        EVERYWHERE.iter().for_each(|class| verbs(HKEY_CLASSES_ROOT, &format!(r"{class}\shell"), 2, &mut all));
        verbs(HKEY_LOCAL_MACHINE, COMMAND_STORE, 0, &mut all);
        names_of(all).into_iter().filter(|(name, _)| !name.is_empty()).collect()
    })
}

/// The same for a menu of files only: the apps in "Open with", and the verbs of one type of file, as "Run with PowerShell". In another program
/// such a short name can mean something else.
fn for_files() -> (Arc<Names>, bool) {
    static NAMES: Mutex<Option<Arc<Names>>> = Mutex::new(None);
    once(&NAMES, || {
        let apps = user_only()?;
        let mut all = Vec::new();
        keys(HKEY_CLASSES_ROOT, "").iter().for_each(|class| verbs(HKEY_CLASSES_ROOT, &format!(r"{class}\shell"), 0, &mut all));
        let mut names = names_of(all);
        for file in keys(HKEY_CLASSES_ROOT, "Applications") {
            let command = text(HKEY_CLASSES_ROOT, &format!(r"Applications\{file}\shell\open\command"), "");
            let program = command.and_then(|command| program_of(&command)).unwrap_or_else(|| file.clone().into());
            if let Some(why) = refuse::program(&program).or_else(|| refuse::is_shell(&program).then_some(RUNS)) {
                names.insert(plain(&app_name(&file)), why);
            }
        }
        names.extend(apps.into_iter().map(|(name, why)| (plain(&name), why)));
        names.remove("");
        Some((names, true))
    })
}

/// The name of a program in the menu "Open with".
fn app_name(file: &str) -> String {
    let (file, mut name, mut size) = (wide(file.as_ref()), [0u16; 300], 300);
    let asked = (ASSOCF_INIT_BYEXENAME, ASSOCSTR_FRIENDLYAPPNAME);
    let answer = unsafe { AssocQueryStringW(asked.0, asked.1, file.as_ptr(), ptr::null(), name.as_mut_ptr(), &mut size) };
    if answer == 0 {
        String::from_utf16_lossy(name.split(|unit| *unit == 0).next().unwrap_or_default())
    } else {
        String::new()
    }
}

/// Whether the program of this window shows files: it is File Explorer, or one of its windows has the list of files of Windows in it, as a
/// dialog for files.
pub fn shows_files(window: isize) -> bool {
    program(window).eq_ignore_ascii_case("explorer") || program_windows(window).into_iter().any(has_files)
}

/// Whether the list of files of Windows is in this window.
pub fn has_files(window: isize) -> bool {
    unsafe extern "system" fn look(child: HWND, found: LPARAM) -> i32 {
        let is_list = class(child as isize) == "SHELLDLL_DefView";
        if is_list {
            // SAFETY: the caller waits, and it passes the address of its own bool.
            unsafe { *(found as *mut bool) = true };
        }
        i32::from(!is_list)
    }
    let mut found = false;
    unsafe { EnumChildWindows(window as HWND, Some(look), (&raw mut found) as LPARAM) };
    found
}

/// Reads the names now, because it can take a second, and the step that takes an entry comes a moment later.
pub fn get_ready(window: isize) {
    thread::spawn(move || {
        anywhere();
        packaged();
        if shows_files(window) {
            for_files();
        }
    });
}

/// Fails when this entry of a menu opens what only the user may use. `path` is its name for the output. The menu can be a window of its own, so the
/// one of the `kept` windows of the job that it belongs to tells the file.
fn may_take(mut kept: Vec<isize>, window: isize, name: &str, path: &str) -> Result<(), Stop> {
    let (name, files) = (plain(name), shows_files(window));
    let mut asked = vec![packaged()];
    if files {
        asked.push(for_files());
    }
    kept.retain(|kept| is_menu_of(window, *kept));
    kept.push(window);
    match anywhere().get(&name).or_else(|| asked.iter().find_map(|(names, _)| names.get(&name))) {
        Some(why) => fail(format!("REFUSED: \"{path}\" {why}")),
        None if files && asked.iter().any(|(_, complete)| !complete) => {
            fail("FAILED: Windows does not tell now what this entry opens, so nothing was clicked; try again")
        }
        None if files && opens(&name) => may_open_chosen(kept, path),
        None => Ok(()),
    }
}

/// The same for a control of any kind that a step uses.
pub fn may_use(kept: Vec<isize>, c: &Control) -> Result<(), Stop> {
    match c.kind {
        "MenuItem" if !is_chrome(c.window) => may_take(kept, c.window, &c.name, &cut(&c.name, 300)),
        // the ribbon of Windows 10
        "Button" | "SplitButton" if is_explorer(c.window) && opens(&plain(&c.name)) => may_open_chosen(vec![c.window], &c.name),
        _ => Ok(()),
    }
}

impl App<'_, '_> {
    fn kept(&self) -> Vec<isize> {
        self.s.kept.iter().map(|(kept, _)| *kept).collect()
    }

    pub fn may_take(&self, window: isize, name: &str, path: &str) -> Result<(), Stop> {
        may_take(self.kept(), window, name, path)
    }

    pub fn may_use(&self, c: &Control) -> Result<(), Stop> {
        may_use(self.kept(), c)
    }

    /// The same for Enter or space: the keys before it can have opened a menu, and gone to one of its entries. `known`: the windows of the program
    /// where that is not so.
    pub fn may_press(&self, top: isize, known: &[isize]) -> Result<(), Stop> {
        for window in program_windows(top).into_iter().filter(|window| !known.contains(window)) {
            self.focus_in(window)?.map_or(Ok(()), |c| self.may_use(&c))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_is_known_by_what_it_starts() {
        let verb = |key: &str, name: &str, command: &str| Verb { key: key.into(), name: name.into(), program: program_of(command) };
        let names = names_of(vec![
            verb("any", "\u{d6}ffnen in &Konsole", r#"cmd.exe /s /k pushd "%V""#),
            verb("git_shell", "Any Ba&sh here...", r#""C:\Program Files\Git\git-bash.exe" "--cd=%v.""#),
            verb("plain", "No quotes", r"C:\Program Files\Any Terminal\WindowsTerminal.exe -d ."),
            verb("Windows.location.PowershellAsAdmin", "As administrator", ""),
            verb("letters", "\u{958b}\u{304f}(&P)", "pwsh -NoExit"),
            verb("safe", "\u{d6}ffnen in Konsole Plus", r#""C:\Apps\plus.exe" "%1""#),
            verb("Windows.newfolder", "New folder", ""),
            verb("edit", "Edit", "powershell_ise.exe"),
            verb("nameless", "", "cmd.exe"),
        ]);
        let mut known: Vec<&str> = names.keys().map(String::as_str).collect();
        known.sort_unstable();
        assert_eq!(known, ["any bash here", "as administrator", "no quotes", "\u{f6}ffnen in konsole", "\u{958b}\u{304f}"]);
        for (entry, taken) in
            [("\u{d6}ffnen in Konsole", false), ("Any Bash here", false), ("\u{958b}\u{304f}(P)", false), ("Any Bash there", true)]
        {
            assert_eq!(!names.contains_key(&plain(entry)), taken, "{entry}");
        }
    }

    /// Each Windows has these verbs in the menu of a folder, and shows them in its own language.
    #[test]
    fn the_verbs_of_this_windows() {
        let name = shown(text(HKEY_CLASSES_ROOT, r"Directory\shell\Powershell", "").unwrap());
        assert!(!name.starts_with('@') && anywhere().contains_key(&plain(&name)), "{name}: {:?}", anywhere().keys());
        let (files, _) = for_files();
        assert!(!anywhere().contains_key("open") && !files.contains_key("open"));
        assert!(files.keys().any(|name| name.starts_with("windows powershell")), "{:?}", files.keys());
        // the same in every language, and on a server "Windows PowerShell 5.1"
        let unknown: Vec<&&str> = OPEN.iter().filter(|open| shown((**open).into()).starts_with('@')).collect();
        assert!(unknown.is_empty(), "{unknown:?}");
    }

    #[test]
    fn an_answer_with_gaps_is_asked_for_again() {
        let kept = Mutex::new(None);
        let answer = |name: &str, complete| Some((Names::from([(name.to_string(), "why")]), complete));
        let asks = [(None, "", false), (answer("a", false), "a", false), (answer("b", true), "b", true), (None, "b", true)];
        for (ask, name, whole) in asks {
            let (names, complete) = once(&kept, || ask);
            assert_eq!((names.contains_key(name), complete), (!name.is_empty(), whole), "{name}");
        }
    }
}
