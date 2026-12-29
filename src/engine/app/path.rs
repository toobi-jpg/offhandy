//! --start with a path: a program, a document, a folder, or a link to one. Here is what Windows would open it with, and what speaks against that.
//! What an entry of the Start menu may not do, a path may not either.

use super::desk::pid_of;
use super::fail;
use super::start::{in_shell, Entry};
use crate::engine::run::Stop;
use crate::engine::text::{norm, perhaps, quote};
use crate::refuse;
use crate::start::wide;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows_sys::Win32::UI::Shell::{ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE};

const EXPLORER: &str = "Microsoft.Windows.Explorer";

/// Signs that stand between a name and the rest of a title.
const MARKS: [char; 7] = [' ', '*', '•', '●', '[', '(', '\''];
const DASHES: [char; 4] = ['-', '–', '—', '|'];

/// The path, when --start got one and not the name of an app.
pub fn given(name: &str) -> Option<String> {
    let path = name.trim().replace('"', "").replace('/', "\\");
    let drive = path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && path.get(1..3) == Some(":\\");
    (drive || path.starts_with(r"\\")).then_some(path)
}

/// What the path stands for. Nothing is opened, and nothing asks a server.
pub fn entry(path: String) -> Result<Entry, Stop> {
    in_shell(move || Ok(judge(&path)))?.or_else(fail)
}

fn judge(path: &str) -> Result<Entry, String> {
    let (mut file, mut link) = (there(path)?, None);
    if ends(&file, "lnk") {
        let to = there(&leads_to(&file)?)?;
        link = Some(std::mem::replace(&mut file, to));
    }
    let called = file.file_name().unwrap_or(file.as_os_str()).to_string_lossy().into_owned();
    let (shown, folder) = (quote(&called, 200), file.is_dir());
    let mut target = file.to_string_lossy().into_owned();
    if !folder && ends(&file, "exe") {
        if marked(&file) {
            return Err(format!("REFUSED: {shown} is a program from the internet, and only the user starts one. Ask them to open it"));
        }
        let called = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        return Ok(Entry { called, target, id: String::new(), program: Some(file), more: false, whole: true, link, file: None });
    }
    if !folder && refuse::runs(&file) {
        return Err(format!(
            "REFUSED: {shown} can run commands when it opens, and only the user does that. Use your own tools for it, or ask the user"
        ));
    }
    let end = file.extension().map(|end| format!(".{}", end.to_string_lossy()));
    let kinds = if folder { vec!["Directory".into(), "Folder".into()] } else { end.into_iter().collect() };
    let opens = |what| kinds.iter().find_map(|kind: &String| refuse::association(kind, what, Some("open")));
    let id = opens(ASSOCSTR_APPID).unwrap_or_default();
    let program = opens(ASSOCSTR_EXECUTABLE).map(PathBuf::from).filter(|program| ends(program, "exe"));
    let program = program.map(|program| real(&program).unwrap_or(program));
    if program.is_none() && id.is_empty() {
        return Err(format!(
            "FAILED: Windows does not tell which program opens {shown}, or would ask the user, so it was not opened. Ask them to open it"
        ));
    }
    let explorer = id == EXPLORER || program.as_deref().is_some_and(|program| program.ends_with("explorer.exe"));
    if !folder && explorer {
        return Err(format!(
            "REFUSED: Explorer itself opens {shown}, and such a file can lead to a server or be a disk. Ask the user to open it"
        ));
    }
    if program.as_deref().is_some_and(refuse::is_shell) {
        return Err(format!("REFUSED: the program that opens {shown} runs what a file says, and only the user does that"));
    }
    if folder && !target.ends_with('\\') {
        target.push('\\'); // else Windows could take a program with the same name beside it
    }
    let id = if program.is_some() { String::new() } else { id };
    Ok(Entry { called, target, id, program, more: false, whole: true, link, file: Some(file) })
}

fn ends(file: &Path, end: &str) -> bool {
    file.extension().is_some_and(|own| own.eq_ignore_ascii_case(end))
}

/// The file or folder with this path under its real name: a short one such as KEEPAS~1.EXE or a point at the end would hide what it is.
fn there(path: &str) -> Result<PathBuf, String> {
    let shown = quote(path, 200);
    if on_server(Path::new(path), 9, &|part| fs::read_link(part).ok()) {
        return Err(format!("REFUSED: {shown} is on a server, and Windows would sign the user in there. --start opens only what is on a drive with a letter"));
    }
    // a second colon is for a part of a file that no folder shows
    let whole = path.get(1..3) == Some(":\\") && !path[2..].contains(':');
    real(Path::new(path)).filter(|_| whole).ok_or_else(|| missing(path))
}

fn real(path: &Path) -> Option<PathBuf> {
    let full = fs::canonicalize(path).ok()?;
    let local = full.to_string_lossy().strip_prefix(r"\\?\").filter(|rest| rest.get(1..2) == Some(":")).map(PathBuf::from);
    // a drive letter that stands for a server keeps its letter: the user has signed in there
    local.or_else(|| Some(full.file_name().map_or(path.into(), |name| path.with_file_name(name))))
}

/// Whether a path is on a server, also behind a link of the file system. `leads` reads one link: Windows itself would follow them all.
fn on_server(path: &Path, links: u8, leads: &dyn Fn(&Path) -> Option<PathBuf>) -> bool {
    let text = path.to_string_lossy().to_lowercase();
    let local = |rest: &str| rest.starts_with(r"?\") && (rest.get(3..4) == Some(":") || rest.starts_with(r"?\volume{"));
    if links == 0 || text.strip_prefix(r"\\").is_some_and(|rest| !local(rest)) {
        return true;
    }
    let mut parts: Vec<&Path> = path.ancestors().collect();
    parts.reverse();
    parts.into_iter().find_map(|part| Some((part, leads(part)?))).is_some_and(|(part, to)| {
        let mut next = part.parent().unwrap_or(part).join(to);
        next.extend(path.strip_prefix(part).unwrap_or(Path::new("")));
        on_server(&next, links - 1, leads)
    })
}

fn missing(path: &str) -> String {
    let shown = quote(path, 200);
    // not through a link, which nothing has checked for this shorter path
    let is_file = |start: &&str| fs::symlink_metadata(start).is_ok_and(|told| told.is_file());
    let file = path.match_indices(' ').map(|(at, _)| &path[..at]).find(is_file);
    if let Some(file) = file {
        let more = quote(path[file.len()..].trim(), 90);
        return format!("FAILED: --start takes only a path and nothing after it, so {} was not started with {more}", quote(file, 200));
    }
    let (folder, name) = (Path::new(path).parent(), Path::new(path).file_name().unwrap_or_default().to_string_lossy());
    let Some(Ok(all)) = folder.map(fs::read_dir) else { return format!("FAILED: there is no {shown}, and its folder is not there either") };
    let names = all.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned());
    format!("FAILED: there is no {shown}{}", perhaps(&name, names, |name| ("file", name), |_| true))
}

/// The path that a link leads to. The link itself is never opened: it can say more than it shows here.
fn leads_to(link: &Path) -> Result<String, String> {
    let read = || unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.cast::<IPersistFile>()?.Load(PCWSTR(wide(link.as_os_str()).as_ptr()), STGM_READ)?;
        let (mut to, mut arguments) = ([0u16; 1024], [0u16; 1024]);
        shell.GetPath(&mut to, std::ptr::null_mut(), 0)?;
        shell.GetArguments(&mut arguments)?;
        Ok::<_, windows::core::Error>([to, arguments].map(|text| text.iter().copied().take_while(|unit| *unit != 0).collect::<Vec<_>>()))
    };
    let shown = quote(&link.file_name().unwrap_or_default().to_string_lossy(), 200);
    match read().map(|texts| texts.map(|text| String::from_utf16_lossy(&text))) {
        Ok([_, arguments]) if !arguments.trim().is_empty() => Err(format!("REFUSED: the link {shown} also tells its program what to do, and --start only opens. Give the name of the app in the Start menu, or ask the user to open the link")),
        Ok([to, _]) if !to.is_empty() => Ok(to),
        _ => Err(format!("FAILED: the link {shown} leads to no file or folder. For an app, give its name in the Start menu")),
    }
}

/// Whether Windows has marked the file as one from the internet.
fn marked(file: &Path) -> bool {
    let mut mark = file.as_os_str().to_owned();
    mark.push(":Zone.Identifier");
    let zone = |line: &str| matches!(&*line.trim().to_lowercase(), "zoneid=3" | "zoneid=4");
    fs::read(mark).is_ok_and(|text| String::from_utf8_lossy(&text).lines().any(zone))
}

/// Whether a title names this file: "a.txt - Any app", "*a - Any app", "Any app: C:\x\a.txt". A title with a whole path means only that one.
pub fn names(title: &str, file: &Path) -> bool {
    let (title, text) = (norm(title).replace('/', "\\"), |part: Option<&OsStr>| norm(&part.unwrap_or_default().to_string_lossy()));
    let has = |text: &str, ends: &dyn Fn(&str) -> bool| {
        !text.is_empty()
            && title.match_indices(text).any(|(at, _)| {
                let before = title[..at].trim_end_matches(MARKS);
                (before.is_empty() || before.ends_with(DASHES) || before.ends_with([':', '\\'])) && ends(&title[at + text.len()..])
            })
    };
    let over = |rest: &str| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '.');
    let alone = |rest: &str| {
        let rest = rest.trim_start_matches([' ', '*', '•', '●']);
        rest.is_empty() || rest.starts_with(DASHES)
    };
    if title.contains(":\\") {
        has(&text(Some(file.as_os_str())), &over)
    } else {
        has(&text(file.file_name()), &over) || !file.is_dir() && has(&text(file.file_stem()), &alone)
    }
}

impl Entry {
    /// Whether the window is of the program that opens the file. LibreOffice shows its windows in another program of the same folder, but the
    /// programs of Windows share one and have nothing to do with each other.
    pub fn opens_in(&self, window: isize) -> bool {
        let windows = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase();
        let folder = |program: &Path| program.parent().map(norm_folder).filter(|folder| !folder.starts_with(&windows));
        let its = self.program.as_deref().filter(|_| self.file.is_some()).and_then(folder);
        self.owns(window) || its.is_some() && its == refuse::file_of(pid_of(window)).as_deref().and_then(folder)
    }

    /// The windows among these that show the file. An Explorer tells it, and of any other program only the title does.
    pub fn showing(&self, windows: &[isize]) -> Vec<isize> {
        let Some(file) = &self.file else { return Vec::new() };
        let its = windows.iter().copied().filter(|w| self.opens_in(*w));
        if its.clone().any(super::files::is_explorer) {
            let folders = super::files::folders().unwrap_or_default();
            its.filter(|w| folders.iter().any(|(at, folder)| at == w && norm_folder(folder) == norm_folder(file))).collect()
        } else {
            its.filter(|w| names(&super::desk::title(*w), file)).collect()
        }
    }

    /// The app or the file in a message about its program.
    pub fn whose(&self) -> String {
        let program = self.program.as_deref().and_then(Path::file_stem).unwrap_or_default().to_string_lossy();
        match self.file {
            Some(_) if !program.is_empty() => format!("\"{program}\", which opens {},", quote(&self.called, 200)),
            _ => quote(&self.called, 200),
        }
    }
}

fn norm_folder(folder: &Path) -> String {
    folder.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_and_no_name() {
        for (name, path) in [
            (r"C:\My files\a.odt", Some(r"C:\My files\a.odt")),
            ("\"d:/a b/c.txt\" ", Some(r"d:\a b\c.txt")),
            ("//nas/a.txt", Some(r"\\nas\a.txt")),
            ("Calculator", None),
            ("ms-settings:display", None),
            ("C:a.txt", None),
            ("é:\\a", None),
            ("", None),
        ] {
            assert_eq!(given(name).as_deref(), path, "{name}");
        }
    }

    #[test]
    fn a_title_names_a_file() {
        let file = Path::new(r"C:\Docs\Team - My plan.odt");
        for title in [
            "Team - My plan.odt - Any Editor 2026",
            "Any Editor 2026 - Team - My plan.odt",
            "*Team - My Plan – Any app",
            r"C:\docs\Team - My plan.odt - Notepad++",
            "Any app: [C:/Docs/Team - My plan.odt]",
            "Team - My plan.odt @ 100% (RGB/8)",
        ] {
            assert!(names(title, file), "{title}");
        }
        for title in [
            "",
            "Any Editor 2026",
            "The Team - My plan.odt - Any Editor 2026",
            "Team - My plan.odt.bak - Notepad",
            "Team - My plan 2 - Any Editor 2026",
            r"C:\Other\Team - My plan.odt - Notepad++",
        ] {
            assert!(!names(title, file), "{title}");
        }
    }

    #[test]
    fn a_link_to_a_server_is_seen_before_windows_follows_it() {
        let leads = |part: &Path| match part.to_str()? {
            r"C:\far" => Some(r"\\nas\share".into()),
            r"C:\near" => Some("far".into()),
            r"C:\here" => Some(r"\\?\D:\files".into()),
            r"C:\round" => Some(r"C:\round".into()),
            _ => None,
        };
        for path in [
            r"\\nas\a.txt",
            r"\\?\UNC\nas\a.txt",
            r"\\.\pipe\a",
            r"\\?\GLOBALROOT\Device\Mup\nas\a",
            r"C:\far\a.txt",
            r"C:\near\b\a.txt",
            r"C:\round",
        ] {
            assert!(on_server(Path::new(path), 9, &leads), "{path}");
        }
        for path in [r"C:\a.txt", r"C:\here\a.txt", r"\\?\C:\a.txt"] {
            assert!(!on_server(Path::new(path), 9, &leads), "{path}");
        }
    }
}
