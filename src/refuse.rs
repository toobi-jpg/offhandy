//! Windows that are for the user only, for reading and for every step: those that run commands, hold passwords, guard the PC, or belong to
//! Claude itself or to another AI agent. No list of them is complete, and a Claude with a shell can do all this without Offhandy. The barrier are the permission
//! rules of the user, and this keeps Offhandy from being a way around them.

use crate::engine::app::desk;
use crate::engine::app::start::id_of;
use crate::engine::app::uia::{found, uia, Control};
use crate::engine::app::verbs;
use crate::engine::text::quote;
use crate::engine::win;
use crate::start::wide;
use std::ffi::OsString;
use std::fs;
use std::iter;
use std::mem;
use std::net::Ipv4Addr;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path, PathBuf};
use std::ptr;
use windows_sys::Win32::Foundation::{FILETIME, HANDLE, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Shell::{
    AssocIsDangerous, AssocQueryStringW, PathCreateFromUrlW, SHGetFileInfoW, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR, ASSOCSTR_EXECUTABLE,
    SHGFI_EXETYPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetDlgItem, GA_PARENT};

// Why only the user may work there, and what Claude does instead.
const AGENTS: &str =
    "is where an AI agent runs, you or another one, and only the user may write to it and answer its questions. Use another window";
const COMMANDS: &str =
    "can run commands, and those go only through a shell in which the user can see and refuse them. Use your own tools for \
                        commands and files, or ask the user";
const PASSWORDS: &str = "holds the passwords of the user, and only they may look into it. Ask them to fill in what is needed";
const SECURITY: &str =
    "is a window of Windows for passwords, permissions or the safety of the PC, and only the user may answer there. Ask \
                        them to do that, then go on";

const UNKNOWN: &str = "is the frame of an app that Windows does not name now, so it can be one for the user only. Ask them to open it";
const NAMELESS: &str =
    "belongs to a program that Windows does not name: it has other rights, or it does not answer now. Ask the user to look at it";
const NOTICE: &str = "is a notification that does not answer now, or one of its texts sounds like a program for the user only, such as a \
                      password manager. Ask the user what it says, or go on in the window of the program that has sent it";

/// Programs by the names of their files.
const PROGRAMS: [(&str, &[&str]); 6] = [
    // Those from the Start menu have other names there: "Google.AntigravityIDE" and "OpenCode".
    (AGENTS, &["antigravity", "antigravity ide", "antigravityide", "claude", "codex", "cursor", "opencode", "opencode-desktop"]),
    (
        SECURITY,
        &[
            "consent",
            "credentialenrollmentmanager",
            "credentialuibroker",
            "lockapp",
            "logonui",
            "microsoft.aad.brokerplugin",
            "sechealthui",
            "smartscreen",
            "wwahost", // the sign-in with a Microsoft account
        ],
    ),
    (
        PASSWORDS,
        &[
            "1password",
            "authy desktop",
            "bitwarden",
            "buttercup",
            "dashlane",
            "enpass",
            "keeweb",
            "lastpass",
            "nordpass",
            "proton pass",
            "protonpass",
            "pwsafe",
            "roboform",
            "winauth",
            "yubico authenticator",
        ],
    ),
    // terminals
    (
        COMMANDS,
        &[
            "alacritty",
            "bash",
            "cmd",
            "conemu",
            "conemu64",
            "conhost",
            "ghostty",
            "git-bash",
            "hyper",
            "kitty",
            "mintty",
            "mobaxterm",
            "openconsole",
            "powershell",
            "powershell_ise",
            "putty",
            "pwsh",
            "rio",
            "securecrt",
            "tabby",
            "termius",
            "warp",
            "wezterm-gui",
            "windowsterminal",
            "wsl",
            "wt", // the command that opens Windows Terminal
            "xshell",
        ],
    ),
    // what starts any program or command by its name: the Start menu, the search and what people use in their place
    (
        COMMANDS,
        &[
            "flow.launcher",
            "keypirinha-x64",
            "microsoft.cmdpal.ui",
            "powertoys.powerlauncher",
            "raycast",
            "rundialog", // the entry "Run" of the Start menu
            "searchapp",
            "searchhost",
            "startmenuexperiencehost",
            "wox",
        ],
    ),
    // editors with a terminal inside. Those on Electron, as VS Code and all that is made from it, are known by its files.
    (
        COMMANDS,
        &[
            "clion64",
            "datagrip64",
            "dataspell64",
            "devenv",
            "eclipse",
            "emacs",
            "goland64",
            "gvim",
            "idea64",
            "neovide",
            "phpstorm64",
            "pycharm64",
            "rider64",
            "rstudio",
            "rubymine64",
            "runemacs",
            "rustrover64",
            "studio64",
            "webstorm64",
            "zed",
        ],
    ),
];

/// Their own windows are those of a console, which has a class of its own. Any other one is the window of a script, an app like all others.
const SHELLS: [&str; 7] = ["bash", "cmd", "conhost", "openconsole", "powershell", "pwsh", "wsl"];

/// Why only the user may read and use this window, and what to do instead. None when Claude may. `hosts` are the programs around Claude.
pub fn window(window: isize, hosts: &[u32]) -> Option<String> {
    let notice = || if shows_notifications(window) { notification(window).map(|_| NOTICE) } else { None };
    let why = why(window, hosts).or_else(notice)?;
    Some(format!("REFUSED: {} ({}) {why}", quote(&desk::title(window), 90), desk::program(window)))
}

pub const NOTIFICATION: &str = "REFUSED: only the user may answer a notification, because it does not say for sure which program has sent it. Ask the user to answer it, or use the window of that program";

pub const ALLOW: &str = "REFUSED: the user's browser asks them now whether to allow remote debugging, and only they may answer that. No step does anything in that browser until then";
pub const SWITCH: &str =
    "REFUSED: this is the page with the switch for remote debugging, and only the user may use it. Tell them what to do there";

/// Whether this is the address of that page, which each browser has under its own name.
pub fn has_switch(address: &str) -> bool {
    let address = address.trim().to_lowercase();
    ["chrome", "edge", "brave"].iter().any(|name| address.strip_prefix(name).is_some_and(|rest| rest.starts_with("://inspect")))
}

/// The program that shows the notifications of all others.
pub fn shows_notifications(window: isize) -> bool {
    desk::program(window) == "ShellExperienceHost"
}

/// The same for a notification, which has the name of its sender as one of its texts.
fn notification(window: isize) -> Option<&'static str> {
    let texts = move || {
        let uia = uia().ok()?;
        let all = uia.everything(&uia.window(window).ok()?).ok()?;
        Some(all.into_iter().map(|e| Control::new(e, window).name).collect::<Vec<_>>())
    };
    win::limited(5, texts).flatten().map_or(Some(NAMELESS), |texts| texts.iter().find_map(|text| sender(text)))
}

/// A text of a notification can look like a path, and no such file is looked for.
fn sender(text: &str) -> Option<&'static str> {
    program(Path::new(&text.trim().replace(['/', '\\', ':'], " ")))
}

/// Whether not even a picture may show this window.
pub fn holds_passwords(window: isize) -> bool {
    why(window, &[]) == Some(PASSWORDS)
}

fn why(window: isize, hosts: &[u32]) -> Option<&'static str> {
    // Windows draws the frame of a store app in a program of its own
    let (pids, class) = ([desk::pid_of(window), desk::app_pid(window)], desk::class(window));
    // the box "Run" of Windows is a dialog of Explorer with a field that has always had this number
    let runs = || class == "ConsoleWindowClass" || class == "#32770" && !unsafe { GetDlgItem(window as HWND, 12298) }.is_null();
    if pids.iter().any(|pid| hosts.contains(pid)) {
        Some(AGENTS)
    } else if runs() {
        Some(COMMANDS)
    } else {
        let shell = |file: &PathBuf| file.file_stem().is_some_and(|name| SHELLS.contains(&&*name.to_string_lossy().to_lowercase()));
        let files: Vec<PathBuf> = pids.iter().filter_map(|pid| file_of(*pid)).collect();
        if files.is_empty() && desk::exists(window) {
            return Some(NAMELESS);
        }
        let file = files.iter().filter(|file| !shell(file)).find_map(|file| program(file));
        // While the app is minimized or sleeps, it is not in its frame, but the frame has its id.
        file.or_else(|| if class == "ApplicationFrameWindow" { id_of(window).map_or(Some(UNKNOWN), |id| store_app(&id)) } else { None })
    }
}

/// The same for an entry of the Start menu, by the program that it starts, its name there and its id. An app from the Store tells no program.
pub fn entry(starts: Option<&Path>, called: &str, id: &str) -> Option<&'static str> {
    let console = || starts.is_some_and(is_for_a_console).then_some(COMMANDS);
    [starts.unwrap_or(Path::new("")), Path::new(called)].into_iter().find_map(program).or_else(|| store_app(id)).or_else(console)
}

/// Whether Windows opens a terminal for this program, as for Python.
fn is_for_a_console(file: &Path) -> bool {
    let file = wide(file.as_os_str());
    // "PE" without a version of Windows. A program with windows of its own tells that version, and all other files 0.
    unsafe { SHGetFileInfoW(file.as_ptr(), 0, ptr::null_mut(), 0, SHGFI_EXETYPE) == 0x4550 }
}

/// Whether this program runs what a file says: a terminal, or what Windows has for scripts.
pub fn is_shell(file: &Path) -> bool {
    let name = file.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let known = matches!(&*name, "git-bash" | "mintty" | "wscript" | "pyw" | "pythonw" | "rubyw" | "javaw");
    SHELLS.contains(&&*name) || known || is_for_a_console(file)
}

/// What Windows does with files that end so, such as ".txt". None when it would ask the user. Without a verb it is what a double click does.
pub fn association(end: &str, what: ASSOCSTR, verb: Option<&str>) -> Option<String> {
    let (end, verb, mut text, mut size) = (wide(end.as_ref()), verb.map(|verb| wide(verb.as_ref())), [0u16; 1024], 1024);
    let verb = verb.as_ref().map_or(ptr::null(), |verb| verb.as_ptr());
    let told = unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN, what, end.as_ptr(), verb, text.as_mut_ptr(), &mut size) } == 0;
    told.then(|| String::from_utf16_lossy(&text[..size.saturating_sub(1) as usize]))
}

/// Whether Windows runs this file when it opens it: a program, a script or a link that can start one.
pub fn runs(file: &Path) -> bool {
    // a file can have the whole name ".bat"
    let name = file.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let Some(end) = name.rfind('.').map(|at| &name[at..]) else { return false };
    // Windows does not count these as dangerous
    let dangerous = unsafe { AssocIsDangerous(wide(end.as_ref()).as_ptr()) } != 0;
    dangerous
        || matches!(end, ".py" | ".pyw" | ".pyz" | ".pyzw" | ".rbw" | ".jar" | ".ahk" | ".au3" | ".application")
        || matches!(end, ".msix" | ".msixbundle" | ".appx" | ".appxbundle" | ".appinstaller")
        || association(end, ASSOCSTR_EXECUTABLE, None).is_some_and(|by| is_shell(Path::new(&by)))
}

/// Whether this field is the address bar of Explorer, also in a dialog for files.
pub fn is_address_bar(c: &Control) -> bool {
    if c.own_window() != 0 && c.own_window() != c.window {
        // Windows 10, and the dialogs for files
        let up = |window: &isize| Some(unsafe { GetAncestor(*window as HWND, GA_PARENT) } as isize).filter(|up| *up != 0);
        return iter::successors(Some(c.own_window()), up).take(10).any(|window| desk::class(window) == "Address Band Root");
    }
    // only the field for the search and the cells of a file in the list are known to run nothing
    let own = c.clone();
    let other =
        move || id_around(&own).is_some_and(|id| id == "FileExplorerSearchBox") || own.framework() == "DirectUI" && own.row().is_some();
    desk::class(c.window) == "CabinetWClass" && c.can_type() && !win::limited(2, other).unwrap_or(false)
}

/// The id of what a control is in.
fn id_around(c: &Control) -> Option<String> {
    let uia = uia().ok()?;
    let around = found(unsafe { uia.api.RawViewWalker().ok()?.GetParentElementBuildCache(&c.e, &uia.one) }).ok()??;
    Some(Control::new(around, c.window).id())
}

/// Why this text must not go into this field: the address bar of Explorer runs what stands there, as the box "Run" does. Only the whole path of a
/// folder is known to run nothing. That of a browser opens other programs and files on servers too.
pub fn address_bar(c: &Control, text: &str) -> Option<String> {
    if is_address_bar(c) {
        address(text)
    } else if desk::class(c.window) == "#32770" {
        // the field for a name in a dialog for files. In another one "//cdn.example.com" is just a text
        text.split('"').find_map(strange_server).filter(|_| text.contains(r"\\") || verbs::has_files(c.window))
    } else if c.is_browser_bar() && !["http://", "https://"].iter().any(|start| text.starts_with(start)) {
        Some("REFUSED: the address bar of a browser opens other programs and files too, so only a whole address with https:// goes there. In a run without hands, --open URL is the way".into())
    } else {
        None
    }
}

/// Why nothing may touch this path: Windows signs in to a server with a proof of who the user is, and a page only has to get the model to use a
/// path on a server of its own.
pub fn strange_server(path: &str) -> Option<String> {
    // Windows takes \??\ for \\?\ too
    let whole = of_address(path.trim()).to_lowercase().replace('/', "\\").replace(r"\??\", r"\\?\");
    // a dialog for files opens an address too
    let whole = ["http:", "https:", "ftp:"].iter().find_map(|kind| whole.strip_prefix(kind)).unwrap_or(&whole);
    let rest = whole.strip_prefix(r"\\")?.trim_start_matches('\\');
    if rest.is_empty() {
        return None; // a search for backslashes
    }
    let name = rest.strip_prefix(r"?\unc\").unwrap_or(rest).split('\\').next()?;
    let drive = name == "?" && rest.chars().nth(3) == Some(':');
    let known = match name.parse::<Ipv4Addr>() {
        Ok(place) => place.is_private() || place.is_loopback() || place.is_link_local(),
        // a number is an address too, and so is 0x08080808
        Err(_) if name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_hexdigit() || c == 'x') => false,
        // other signs can lead on to a server: a port, a dot of another script, or \\;LanmanRedirector\NAME
        Err(_) => {
            !name.is_empty()
                && name.chars().all(|c| if c.is_ascii() { !"@?%:;".contains(c) } else { c.is_alphabetic() })
                && (!name.contains('.') || [".local", ".localhost", ".lan"].iter().any(|end| name.ends_with(end)))
        }
    };
    (!drive && !known).then(|| {
        let path = quote(path, 90);
        format!("REFUSED: {path} is on a server that can be anywhere, and Windows would sign the user in there. Use the short name of the server, or its drive letter")
    })
}

/// The path that Windows makes of a "file:" address. All other texts stay as they are.
fn of_address(text: &str) -> String {
    let (url, mut path, mut size) = (wide(text.as_ref()), vec![0; text.len() + 9], text.len() as u32 + 9);
    let is = unsafe { PathCreateFromUrlW(url.as_ptr(), path.as_mut_ptr(), &mut size, 0) } == 0;
    if is {
        String::from_utf16_lossy(&path[..size as usize])
    } else {
        text.into()
    }
}

fn address(text: &str) -> Option<String> {
    let text = text.trim().trim_matches('"').to_string();
    if let Some(why) = strange_server(&text) {
        return Some(why);
    }
    let place = text.strip_prefix("shell:").is_some_and(|name| !name.is_empty() && name.chars().all(char::is_alphanumeric));
    let folder = PathBuf::from(&text);
    let whole = folder.is_absolute() && folder.components().all(|part| part != Component::ParentDir);
    // a server that does not answer takes long
    if place || whole && win::limited(5, move || folder.is_dir()).unwrap_or(false) {
        return None;
    }
    Some(format!(
        "REFUSED: the address bar of Explorer {COMMANDS}. Only the whole path of a folder goes there, and {} is none",
        quote(&text, 90)
    ))
}

/// The same for an app from the Store, by its id: "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".
pub fn store_app(id: &str) -> Option<&'static str> {
    let package = id.split('_').next()?;
    if package.to_lowercase().starts_with("microsoft.windowsterminal") {
        return Some(COMMANDS); // the Preview is one too
    }
    [package, package.rsplit('.').next()?].into_iter().find_map(|name| program(Path::new(name)))
}

/// The same for all that a package brings, by its id and its folder. That of an editor lies in the folder of the editor.
pub fn package(id: &str, folder: &Path) -> Option<&'static str> {
    store_app(id).or_else(|| folder.ancestors().take(2).any(has_terminal).then_some(COMMANDS))
}

/// The same for a program that is not open yet, by its file or only the name of that.
pub fn program(file: &Path) -> Option<&'static str> {
    let name = file.file_name()?.to_string_lossy().to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    if let Some((why, _)) = PROGRAMS.iter().find(|(_, names)| names.contains(&name)) {
        return Some(why);
    }
    if name.contains("keepass") || name.contains("password") {
        return Some(PASSWORDS);
    }
    has_terminal(file.parent()?).then_some(COMMANDS)
}

/// Whether a program on Electron brings the module for terminals. VS Code keeps its files in a folder that is called after the version, a
/// number like 3f0a41.
fn has_terminal(folder: &Path) -> bool {
    const PLACES: [&str; 3] = ["app/node_modules", "app/node_modules.asar.unpacked", "app.asar.unpacked/node_modules"];
    let there = |folder: &Path| PLACES.iter().any(|place| folder.join("resources").join(place).join("node-pty").exists());
    let version = |name: OsString| name.to_string_lossy().chars().all(|c| c.is_ascii_hexdigit());
    !folder.as_os_str().is_empty()
        && (there(folder)
            || fs::read_dir(folder).into_iter().flatten().flatten().any(|inside| version(inside.file_name()) && there(&inside.path())))
}

/// A handle that closes itself.
pub fn owned(handle: HANDLE) -> Option<OwnedHandle> {
    // SAFETY: the callers pass a new handle that nobody else closes.
    (!handle.is_null() && handle != INVALID_HANDLE_VALUE).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub fn process(pid: u32) -> Option<OwnedHandle> {
    owned(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })
}

/// The file of a program that runs, under its long name: a program that was started as KEEPAS~1.EXE is KeePassXC. None when Windows does not tell.
pub fn file_of(pid: u32) -> Option<PathBuf> {
    let (process, mut path, mut size) = (process(pid)?, [0u16; 1024], 1024);
    let told = unsafe { QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut size) } != 0;
    if told && path.contains(&u16::from(b'~')) {
        let mut long = [0; 1024];
        let length = unsafe { GetLongPathNameW(path.as_ptr(), long.as_mut_ptr(), 1024) };
        if (1..1024).contains(&length) {
            (path, size) = (long, length);
        }
    }
    told.then(|| String::from_utf16_lossy(&path[..size as usize]).into())
}

/// When a program was started, in the time of Windows.
pub fn started(pid: u32) -> Option<u64> {
    let (process, mut times) = (process(pid)?, [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4]);
    let [start, end, kernel, user] = &mut times;
    let told = unsafe { GetProcessTimes(process.as_raw_handle(), start, end, kernel, user) } != 0;
    told.then(|| u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
}

/// The programs in which the caller runs, as a terminal, an editor or the Claude app: from its process up to the one that the desktop has
/// started.
pub fn hosts(caller: u32) -> Vec<u32> {
    let mut all = Vec::new();
    unsafe {
        let Some(list) = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)) else { return vec![caller] };
        let mut entry = PROCESSENTRY32W { dwSize: mem::size_of::<PROCESSENTRY32W>() as u32, ..mem::zeroed() };
        let mut more = Process32FirstW(list.as_raw_handle(), &mut entry);
        while more != 0 {
            let end = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
            all.push((entry.th32ProcessID, entry.th32ParentProcessID, String::from_utf16_lossy(&entry.szExeFile[..end])));
            more = Process32NextW(list.as_raw_handle(), &mut entry);
        }
    }
    let mut hosts = vec![caller];
    while let Some((child, parent, _)) = hosts.last().and_then(|last| all.iter().find(|(pid, ..)| pid == last)) {
        let desktop = all.iter().any(|(pid, _, name)| pid == parent && name.eq_ignore_ascii_case("explorer.exe"));
        // a parent that has ended leaves its number to a later program that has nothing to do with this one
        if desktop || hosts.contains(parent) || started(*parent).is_none_or(|start| Some(start) > started(*child)) {
            break;
        }
        hosts.push(*parent);
    }
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, RegisterClassW, WNDCLASSW,
    };

    #[test]
    fn the_page_with_the_switch() {
        for address in ["chrome://inspect/#remote-debugging", "edge://inspect", "brave://inspect/", "Chrome://Inspect/#devices"] {
            assert!(has_switch(address), "{address}");
        }
        for address in ["", "chrome://settings/", "https://example.com/?u=chrome://inspect", "https://inspect.example.com/"] {
            assert!(!has_switch(address), "{address}");
        }
    }

    #[test]
    fn a_server_of_a_stranger() {
        for path in [
            r"\\evil.example.com\s",
            r"\\8.8.8.8\s",
            "//evil.example.com/s",
            r"\\?\UNC\evil.example.com\s",
            r"\??\UNC\evil.example.com\s",
            r"\\;LanmanRedirector\evil.example.com\s",
            r"\\134744072\s",
            r"\\nas@80\s",
            r"\\.\pipe\x",
            "//?",
            "file://evil.example.com/s/a.txt",
            r"FILE:\\evil.example.com\s",
            "file:////evil%2eexample.com/s",
            "file:%5C%5Cevil.example.com/s",
            "https://evil.example.com/a.txt",
            "https://evil%2eexample.com/a.txt",
            "ftp://evil.example.com/a.txt",
            "https://[2606:4700::1111]/a.txt",
            "http://134744072:80/a.txt",
            // Windows reads these signs as a dot
            "\\\\evil\u{ff0e}example\u{ff0e}com\\s",
            "\\\\evil\u{3002}example\u{3002}com\\s",
        ] {
            assert!(strange_server(path).is_some(), "{path}");
        }
        for path in [
            r"\\nas\s",
            r"\\my-nas_2\s",
            r"\\",
            r"\\[a-z]+",
            r"\\172.16.0.2\s",
            r"\\wsl.localhost\x",
            r"\\wsl$\x",
            r"C:\a.b\c",
            r"\\?\C:\a",
            "file:///C:/a.b/c.txt",
            "report.pdf",
            "",
        ] {
            assert!(strange_server(path).is_none(), "{path}");
        }
    }

    #[test]
    fn files_that_run() {
        for file in [
            "a.bat",
            "a.CMD",
            "a.exe",
            "a.ps1",
            "a.vbs",
            "a.js",
            "a.lnk",
            "a.url",
            "a.msi",
            "a.reg",
            "a.py",
            "a.pyw",
            "a.pyzw",
            "a.ahk",
            "a.application",
            "a.scr",
            "a.cpl",
            "a.msp",
            "a.jar",
            "a.msix",
            "a.appinstaller",
            "a.txt.bat",
            ".bat",
        ] {
            assert!(runs(Path::new(file)), "{file}");
        }
        for file in ["a.txt", "a.png", "a.pdf", "a.html", "a.bat.txt", "a", r"C:\a.bat\b"] {
            assert!(!runs(Path::new(file)), "{file}");
        }
    }

    #[test]
    fn programs_for_the_user_only() {
        for (file, why) in [
            (r"C:\Windows\System32\consent.exe", Some(SECURITY)),
            (r"C:\Program Files\WindowsApps\Terminal\WindowsTerminal.exe", Some(COMMANDS)),
            (r"C:\Windows\System32\WindowsPowerShell\v1.0\PowerShell.EXE", Some(COMMANDS)),
            (r"C:\JetBrains\bin\idea64.exe", Some(COMMANDS)),
            (r"C:\Apps\KeePassXC.exe", Some(PASSWORDS)),
            (r"C:\Apps\Sticky Password.exe", Some(PASSWORDS)),
            ("1Password", Some(PASSWORDS)),
            ("claude.exe", Some(AGENTS)),
            (r"C:\Users\Any\AppData\Local\Programs\antigravity\Antigravity.exe", Some(AGENTS)),
            (r"C:\Users\Any\AppData\Local\Programs\Antigravity IDE\Antigravity IDE.exe", Some(AGENTS)),
            (r"C:\Users\Any\AppData\Local\Programs\cursor\Cursor.exe", Some(AGENTS)),
            (r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1.0.0_x64__2p2nqsd0c76g0\app\Codex.exe", Some(AGENTS)),
            (r"C:\Users\Any\AppData\Local\Programs\ai.opencode.desktop\opencode-desktop.exe", Some(AGENTS)),
            (r"C:\Windows\explorer.exe", None),
            (r"C:\Apps\MongoDBCompass.exe", None),
            ("Notepad", None),
            ("", None),
        ] {
            assert_eq!(program(Path::new(file)), why, "{file}");
        }
    }

    #[test]
    fn senders_for_the_user_only() {
        for (text, why) in [
            ("KeePassXC", Some(PASSWORDS)),
            (" Claude ", Some(AGENTS)),
            ("Meeting soon", None),
            (r"\\server\share\Claude", None),
            ("Claude/x", None),
            ("", None),
        ] {
            assert_eq!(sender(text), why, "{text}");
        }
    }

    #[test]
    fn store_apps_for_the_user_only() {
        for (id, why) in [
            ("Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI", Some(SECURITY)),
            ("Microsoft.AAD.BrokerPlugin_cw5n1h2txyewy!App", Some(SECURITY)),
            ("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", Some(COMMANDS)),
            ("Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe!App", Some(COMMANDS)),
            ("Claude_pzs8sxrjxfjjc!Claude", Some(AGENTS)),
            ("OpenAI.Codex_2p2nqsd0c76g0!App", Some(AGENTS)),
            ("electron.app.Antigravity", Some(AGENTS)),
            ("Google.AntigravityIDE", Some(AGENTS)),
            ("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", None),
            ("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", None),
        ] {
            assert_eq!(store_app(id), why, "{id}");
        }
    }

    #[test]
    fn entries_for_the_user_only() {
        for (starts, called, id, why) in [
            (Some(r"C:\Windows\System32\cmd.exe"), "Any Prompt", "Any.Id", Some(COMMANDS)),
            (Some(r"C:\Apps\any.exe"), "KeePassXC", "Any.Id", Some(PASSWORDS)),
            (None, "Terminal", "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", Some(COMMANDS)),
            (None, "Run", "Microsoft.Windows.Shell.RunDialog", Some(COMMANDS)),
            (None, "OpenCode", "ai.opencode.desktop", Some(AGENTS)),
            (Some(r"C:\Windows\System32\where.exe"), "Any Tool", "Any.Id", Some(COMMANDS)), // for a console
            (Some(r"C:\Windows\explorer.exe"), "Any App", "Any.Id", None),
            (Some(r"C:\Windows\System32\mspaint.exe"), "Paint", r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\mspaint.exe", None),
        ] {
            assert_eq!(entry(starts.map(Path::new), called, id), why, "{called}");
        }
    }

    #[test]
    fn an_address_bar_opens_only_folders() {
        for (text, opens) in [
            (r"C:\Windows", true),
            (r#" "C:\Windows\System32" "#, true),
            ("shell:startup", true),
            ("cmd", false),
            ("powershell -c calc", false),
            (r"C:\Windows\System32\cmd.exe", false),
            (r"C:\Windows\System32\cmd.exe /c calc \..\..\..\..\Windows", false),
            (r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", false),
            ("Windows", false),
            ("https://example.com", false),
            ("", false),
        ] {
            assert_eq!(address(text).is_none(), opens, "{text}");
        }
    }

    /// The frame that Windows draws for an app of the Store, without the app in it. Nobody sees it.
    #[test]
    fn a_frame_is_known_by_its_id_or_refused() {
        let class = wide("ApplicationFrameWindow".as_ref());
        let window = unsafe {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), lpszClassName: class.as_ptr(), ..mem::zeroed() });
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                9,
                9,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert_eq!(why(window as isize, &[]), Some(UNKNOWN));
        let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(windows::Win32::Foundation::HWND(window)) }.unwrap();
        for (id, is) in
            [("Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI", Some(SECURITY)), ("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", None)]
        {
            unsafe { store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(id)) }.unwrap();
            assert_eq!(why(window as isize, &[]), is, "{id}");
        }
        unsafe { DestroyWindow(window) };
    }

    /// dwm.exe runs as another user, so its window belongs to a program without a name, except for an administrator.
    #[test]
    fn a_program_without_a_name_is_refused() {
        let window = unsafe { FindWindowW(wide("Dwm".as_ref()).as_ptr(), ptr::null()) } as isize;
        if desk::exists(window) && file_of(desk::pid_of(window)).is_none() {
            assert_eq!(why(window, &[]), Some(NAMELESS));
        }
        assert_eq!(why(0, &[]), None); // it has closed
    }

    #[test]
    fn an_editor_is_known_by_its_terminal() {
        let folder = std::env::temp_dir().join(format!("offhandy-refuse-{}", std::process::id()));
        for (place, is) in [
            ("1/resources/app/node_modules/node-pty", true),
            ("2/a1b2/resources/app/node_modules.asar.unpacked/node-pty", true),
            ("3/resources/app", false),
        ] {
            fs::create_dir_all(folder.join(place)).unwrap();
            let file = folder.join(&place[..1]).join("Any Editor.exe");
            assert_eq!(program(&file), is.then_some(COMMANDS), "{place}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_programs_around_this_one() {
        let hosts = hosts(std::process::id());
        assert!(hosts[0] == std::process::id() && hosts.len() > 1, "{hosts:?}"); // cargo has started it
        assert!(hosts.iter().all(|pid| !file_of(*pid).is_some_and(|file| file.ends_with("explorer.exe"))), "{hosts:?}");
    }
}
