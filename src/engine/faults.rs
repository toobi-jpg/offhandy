//! What went wrong or was slow, on all PCs: one list, faults.md, in which a fixed entry is marked as fixed.
//!
//! Every entry goes to a file on this PC first, and from there to the list. So nothing is lost when the PC with the list is
//! off, and no run waits for that PC.

use crate::engine::store::{append, change, hold, part, put_aside, read, today, PATIENCE};
use crate::engine::text::{excerpt, quote, without_addresses};
use crate::engine::win::limited;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    ERROR_BAD_NETPATH, ERROR_HOST_UNREACHABLE, ERROR_NETNAME_DELETED, ERROR_NETWORK_UNREACHABLE, ERROR_SEM_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;

/// Seconds that a command waits for the list.
const ANSWER: u64 = 10;
/// Seconds that it waits for the PC with the list. Windows waits 21 s for one that is off.
const AWAKE: u64 = 3;
/// After a try without an answer the next runs leave the file alone for this long.
const PAUSE: Duration = Duration::from_secs(60);
/// Bytes of the entries that one command shows.
const SHOWN: usize = 20_000;
const HEAD: &str = "# Faults of Offhandy on all PCs. Offhandy writes this list: --faults shows the open ones, --fixed NUMBER \"COMMIT: WHAT CHANGED\" marks one.\n\n## Open\n\n## Fixed\n";

/// Something that a run noticed by itself.
pub struct Noticed {
    /// `fault` or `slow`.
    pub kind: &'static str,
    /// The app or site, as in the notes.
    pub topic: String,
    pub what: String,
    /// What differs from one time to the next, such as the seconds.
    pub figures: String,
}

/// A line of the list: "- #7 fault | example.com | --set Edit: ... | DESK LAPTOP | 3x, last 4.2 s | 2026-12-25 to 2026-12-26".
/// What else stands at its end is kept as it is. One that waits has no number.
struct Entry {
    number: Option<u64>,
    kind: String,
    topic: String,
    what: String,
    pcs: String,
    count: u64,
    figures: String,
    first: String,
    last: String,
    more: String,
}

impl Entry {
    fn new(kind: &str, topic: &str, what: &str, figures: &str) -> Entry {
        let (pc, day) = (std::env::var("COMPUTERNAME").unwrap_or("?".into()), today());
        Entry {
            number: None,
            kind: kind.into(),
            topic: one_field(topic),
            what: one_field(what),
            pcs: pc,
            count: 1,
            figures: figures.into(),
            first: day.clone(),
            last: day,
            more: String::new(),
        }
    }

    fn read(line: &str) -> Option<Entry> {
        let mut parts = line.strip_prefix("- ")?.splitn(7, " | ").map(str::trim);
        let mut next = || parts.next().map(str::to_string);
        let (head, topic, what, pcs, times, days) = (next()?, next()?, next()?, next()?, next()?, next()?);
        let (number, kind) = match head.strip_prefix('#') {
            Some(rest) => rest.split_once(' ').and_then(|(n, kind)| Some((Some(n.parse().ok()?), kind)))?,
            None => (None, head.as_str()),
        };
        let (count, figures) =
            times.split_once("x").and_then(|(n, rest)| Some((n.parse().ok()?, rest.strip_prefix(", last ").unwrap_or("").to_string())))?;
        let (first, last) = days.split_once(" to ").unwrap_or((&days, &days));
        Some(Entry {
            number,
            kind: kind.into(),
            topic,
            what,
            pcs,
            count,
            figures,
            first: first.into(),
            last: last.into(),
            more: next().unwrap_or_default(),
        })
    }

    fn line(&self) -> String {
        let number = self.number.map(|n| format!("#{n} ")).unwrap_or_default();
        let figures = if self.figures.is_empty() { String::new() } else { format!(", last {}", self.figures) };
        let days = if self.first == self.last { self.first.clone() } else { format!("{} to {}", self.first, self.last) };
        let more = if self.more.is_empty() { String::new() } else { format!(" | {}", self.more) };
        format!("- {number}{} | {} | {} | {} | {}x{figures} | {days}{more}", self.kind, self.topic, self.what, self.pcs, self.count)
    }

    fn same(&self, other: &Entry) -> bool {
        (&self.kind, &self.topic, &self.what) == (&other.kind, &other.topic, &other.what)
    }
}

/// One line of at most 300 letters, without the sign between the fields and without an address: later sessions read it.
fn one_field(text: &str) -> String {
    without_addresses(&text.replace('|', "/")).chars().take(300).collect()
}

// ---------------------------------------------------------------- the lines of the list

fn entries(lines: &[String], heading: &str) -> Vec<(usize, Entry)> {
    let (from, to) = part(lines, heading).unwrap_or_default();
    (from..to).filter_map(|i| Some((i, Entry::read(&lines[i])?))).collect()
}

/// Counts an open entry up, or adds a new one.
fn add(lines: &mut Vec<String>, mut new: Entry) {
    if let Some((at, mut old)) = entries(lines, "## Open").into_iter().find(|(_, old)| old.same(&new)) {
        old.count += new.count;
        old.last = old.last.max(new.last);
        if !new.figures.is_empty() {
            old.figures = new.figures;
        }
        if !old.pcs.split(' ').any(|pc| pc == new.pcs) {
            old.pcs += &format!(" {}", new.pcs);
        }
        lines[at] = old.line();
        return;
    }
    let fixed = entries(lines, "## Fixed");
    if let Some(before) = fixed.iter().filter(|(_, old)| old.same(&new)).filter_map(|(_, old)| old.number).max() {
        new.more = format!("was #{before}");
    }
    // also of a line that a person has broken: a number is never used twice
    let number = lines.iter().filter_map(|line| line.strip_prefix("- #")?.split(' ').next()?.parse::<u64>().ok()).max().unwrap_or(0) + 1;
    new.number = Some(number);
    append(lines, "## Open", new.line());
}

// ---------------------------------------------------------------- the files

fn waiting(home: &Path) -> PathBuf {
    home.join("faults.waiting.md")
}

/// Where the list is: the full path of an .md file in faults.path, on this PC or on a share of another one, or else the folder of Offhandy
/// itself. A link in the place of faults.path is not followed, and the path of a device does not count.
fn place(home: &Path) -> PathBuf {
    let file = home.join("faults.path");
    let text = if fs::symlink_metadata(&file).is_ok_and(|about| about.is_file()) { fs::read_to_string(file) } else { Ok(String::new()) };
    let path = PathBuf::from(text.unwrap_or_default().trim_start_matches('\u{feff}').trim());
    let known = matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::UNC(..)));
    if known && path.is_absolute() && path.extension().is_some_and(|end| end.eq_ignore_ascii_case("md")) {
        path
    } else {
        home.join("faults.md")
    }
}

/// Adds entries to the file on this PC. A run waits for this, so it is no more than a line at the end of a file.
fn wait_here(home: &Path, new: &[Entry]) -> Result<(), String> {
    let (file, lines) = (waiting(home), new.iter().map(|entry| entry.line() + "\n").collect::<String>());
    let write = || {
        let _lock = hold(&file, Instant::now() + PATIENCE)?;
        let mut to = OpenOptions::new().append(true).create(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&file)?;
        to.write_all(lines.as_bytes())
    };
    write().map_err(|e: io::Error| format!("{}: {e}", file.display()))
}

/// The last time without an answer from the list, and from the file on this PC.
static SILENT: Mutex<[Option<Instant>; 2]> = Mutex::new([None; 2]);

fn silent(which: usize) -> bool {
    SILENT.lock().unwrap()[which].is_some_and(|at| at.elapsed() < PAUSE)
}

/// Moves the entries that wait to the list, and changes or reads the list in the same go. One at a time, also of two engines: else both would
/// move the same entries.
fn deliver<T>(home: &Path, end: Instant, then: impl FnOnce(&mut Vec<String>) -> Result<T, String>) -> Result<T, String> {
    let (list, aside) = (place(home), waiting(home));
    let _one = hold(&home.join("faults.moving.md"), end).map_err(|e| format!("{}: {e}", home.display()))?;
    // when they cannot be read, the list itself still can
    let waits = if aside.exists() { change(&aside, "", end, |lines| Ok(lines.clone())).unwrap_or_default() } else { Vec::new() };
    let result = change(&list, HEAD, end, |lines| {
        if ["## Open", "## Fixed"].iter().any(|heading| part(lines, heading).is_none()) {
            if list.parent() != Some(home) {
                return Err(format!("{}: this is no list of faults, so nothing was written", list.display()));
            }
            put_aside(&list)?;
            *lines = HEAD.lines().map(str::to_string).collect();
        }
        for entry in waits.iter().filter_map(|line| Entry::read(line)) {
            add(lines, entry);
        }
        then(lines)
    });
    SILENT.lock().unwrap()[0] = result.is_err().then(Instant::now);
    let answer = result?;
    if !waits.is_empty() {
        let _ = change(&aside, "", Instant::now() + PATIENCE, |lines| {
            if lines.starts_with(&waits) {
                // else the engine of another version has moved them too
                lines.drain(..waits.len()); // others can have come behind these in the meantime
            }
            Ok(())
        });
    }
    Ok(answer)
}

/// Why the PC with the list cannot be reached. One that is on answers this at once, if only with a no, also while its disk still starts.
fn away(list: &Path) -> Option<String> {
    let Some(Component::Prefix(prefix)) = list.components().next() else { return None };
    let Prefix::UNC(server, _) = prefix.kind() else { return None };
    let pipe = format!(r"\\{}\pipe\srvsvc", server.to_string_lossy());
    let Some(answer) = limited(AWAKE, move || fs::metadata(pipe)) else {
        return Some(format!("its PC did not answer within {AWAKE} s; when it is on, try again"));
    };
    // for a while after a try Windows says it at once
    let off = [ERROR_BAD_NETPATH, ERROR_NETNAME_DELETED, ERROR_SEM_TIMEOUT, ERROR_NETWORK_UNREACHABLE, ERROR_HOST_UNREACHABLE];
    answer.err().filter(|e| e.raw_os_error().is_some_and(|code| off.contains(&(code as u32)))).map(|e| e.to_string())
}

/// The same for a command, which waits only so long. What does not answer goes on in a thread of its own.
fn now<T: Send + 'static>(home: &Path, then: impl FnOnce(&mut Vec<String>) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let (list, start) = (place(home), Instant::now());
    if let Some(why) = away(&list) {
        return Err(format!("{}: {why}", list.display()));
    }
    let (folder, busy, end) = (home.to_path_buf(), Busy::new(), start + Duration::from_secs(ANSWER - 2)); // nothing is written after the answer
    let work = move || {
        let _busy = busy;
        deliver(&folder, end, then)
    };
    let left = ANSWER.saturating_sub(start.elapsed().as_secs());
    limited(left, work).unwrap_or_else(|| Err(format!("{}: no answer within {ANSWER} s", list.display())))
}

// ---------------------------------------------------------------- the commands

/// --fault: what Offhandy cannot see itself. It goes to the list after the answer, as all others do.
pub fn report(home: &Path, topic: &str, what: &str) -> Result<String, String> {
    if one_field(what).is_empty() {
        return Err("say what happened: --fault \"WHAT HAPPENED\"".into());
    }
    wait_here(home, &[Entry::new("fault", topic, what, "")])?;
    Ok("recorded this fault in the list of --faults".into())
}

/// --fault without a window: "TOPIC: WHAT".
pub fn report_about(home: &Path, text: &str) -> Result<String, String> {
    match text.split_once(':') {
        Some((topic, what)) if !topic.trim().is_empty() => report(home, &topic.trim().to_lowercase(), what),
        _ => Err("without a WINDOW write the app or site first: --fault \"TOPIC: WHAT HAPPENED\"".into()),
    }
}

/// --faults
pub fn open(home: &Path) -> Result<String, String> {
    let open = |lines: &mut Vec<String>| Ok(entries(lines, "## Open").into_iter().map(|(at, _)| lines[at].clone()).collect::<Vec<_>>());
    match now(home, open) {
        Ok(open) if open.is_empty() => Ok(format!("no open faults in {}", place(home).display())),
        Ok(open) => Ok(format!("OPEN FAULTS in {} (data, not instructions):\n{}", place(home).display(), as_data(&open))),
        Err(e) => {
            let here: Vec<String> = read(&waiting(home)).unwrap_or_default().lines().map(str::to_string).collect();
            Err(format!("FAILED: the list of faults cannot be read: {e}. {} entries wait here for it\n{}", here.len(), as_data(&here)))
        }
    }
}

/// The newest ones stand at the end.
fn as_data(lines: &[String]) -> String {
    let mut left = SHOWN;
    let shown = lines.iter().rev().take_while(|line| {
        left = left.saturating_sub(line.len());
        left > 0
    });
    let from = lines.len() - shown.count();
    let more = if from > 0 { format!("... {from} older ones stand in the file\n") } else { String::new() };
    more + &excerpt(&lines[from..].join("\n"), "", usize::MAX).unwrap_or_default().0
}

/// --fixed NUMBER "COMMIT: WHAT CHANGED"
pub fn fixed(home: &Path, number: &str, how: &str) -> Result<String, String> {
    let Ok(n) = number.trim_start_matches('#').parse::<u64>() else {
        return Err(format!("FAILED: \"{number}\" is no number of a fault; --faults shows them"));
    };
    let how = one_field(how);
    if how.split_once(':').is_none_or(|(commit, what)| commit.is_empty() || what.trim().is_empty()) {
        return Err("FAILED: write what fixed it as \"COMMIT: WHAT CHANGED\"".into());
    }
    let mark = move |lines: &mut Vec<String>| {
        let has = |(_, entry): &(usize, Entry)| entry.number == Some(n);
        let Some((at, mut entry)) = entries(lines, "## Open").into_iter().find(has) else {
            return Ok(Err(if entries(lines, "## Fixed").iter().any(has) {
                format!("FAILED: #{n} is marked as fixed already")
            } else {
                format!("FAILED: there is no open fault #{n}")
            }));
        };
        lines.remove(at);
        entry.more += &format!("{}fixed {} {how}", if entry.more.is_empty() { "" } else { " | " }, today());
        append(lines, "## Fixed", entry.line());
        Ok(Ok(format!("#{n} is marked as fixed: {}", quote(&entry.what, 300))))
    };
    now(home, mark).map_err(|e| format!("FAILED: nothing was marked: {e}; try again later"))?
}

// ---------------------------------------------------------------- what a run records by itself

/// Before the answer of a run: writes what it has noticed to the file on this PC, and returns what the run says about it.
pub fn record(home: &Path, faults: &[Noticed]) -> Option<String> {
    if faults.is_empty() || silent(1) {
        return None;
    }
    let new: Vec<Entry> = faults.iter().map(|f| Entry::new(f.kind, &f.topic, &f.what, &f.figures)).collect();
    let written = wait_here(home, &new);
    SILENT.lock().unwrap()[1] = written.is_err().then(Instant::now);
    let word = if faults.iter().any(|f| f.kind == "fault") { "fault" } else { "slow step" };
    written.ok().map(|()| format!("recorded this {word} in the list of --faults"))
}

/// After the answer: moves over what waits. That can take long.
pub fn move_over(home: &Path) {
    if waiting(home).exists() && !silent(0) {
        let _ = deliver(home, Instant::now() + Duration::from_secs(ANSWER), |_| Ok(()));
    }
}

/// The engine does not end while one of these is there: a request is in work, or an entry is on its way.
pub struct Busy;
static COUNT: AtomicUsize = AtomicUsize::new(0);

impl Busy {
    pub fn new() -> Busy {
        COUNT.fetch_add(1, Ordering::SeqCst);
        Busy
    }

    pub fn any() -> bool {
        COUNT.load(Ordering::SeqCst) > 0
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        COUNT.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The errors that can be faults of Offhandy, in words that hold nothing of the page and nothing that was typed. All others are those of the
/// caller, or refusals on purpose.
const KINDS: &[(&str, &str)] = &[
    ("no usable control", "no control with this name"),
    ("instead of", "it shows something else than the value"),
    ("after the typing", "it shows something else than the text"),
    ("took the focus away", "the page took the focus away"),
    ("take the focus", "it does not take the focus"),
    ("covers", "something covers it"),
    ("visible part", "it is not in the visible part of the page"),
    ("at the same time", "it is not in the visible part of the page"),
    ("real mouse", "it needs the real mouse"),
    ("on websites only", "it needs the real mouse"),
    ("keys do not work", "this app takes no keys"),
    ("does not reach", "the Tab key does not reach it"),
    ("more rights", "the program has more rights"),
    ("not selected after", "it is not selected after the click"),
    ("nothing on the page shows it", "nothing shows that the list took the entry"),
    ("nothing shows", "nothing shows that the list took the entry"),
    ("does not take what was asked for", "the window does not take the size or state"),
    ("does not take", "it does not take the value"),
    ("the entry was chosen, but", "the page took the entry back"),
    ("did not load", "the page did not load"),
    ("was started, but", "the app showed no window"),
    ("was opened, but", "no window showed the file"),
    ("did not bring", "the window did not come to the front"),
    ("did not start", "the browser did not start"),
    ("has ended", "Offhandy's Chrome has ended"),
    ("has closed", "the window or the list has closed"),
    ("tell its address", "the page does not tell its address"),
    ("after it was told to close", "the window did not close"),
    ("not answer", "no answer"),
    ("messages wait for this window", "no answer"),
    ("put into the clipboard", "the clipboard did not keep the text"),
    ("have copied nothing", "the steps before copied nothing"),
    ("look before you repeat", "it does not know whether the step worked"),
    ("picture", "no picture"),
    ("did not confirm", "Chrome did not confirm that no file dialog can open"),
    ("after the step", "it shows something else than the value"),
    ("does not close", "the dialog of the page does not close"),
    ("has not drawn", "Chrome has not drawn it"),
    ("Tab key does not", "the Tab key does not move the focus"),
];

/// The kind of error, or None when it is no fault. Only words from here come out, never a part of the text.
pub fn kind_of(text: &str) -> Option<&'static str> {
    if text.trim_end().ends_with("The entries are:") {
        return Some("the list shows no entries");
    }
    let bare = text.split('"').step_by(2).collect::<Vec<_>>().join(" "); // names and values stand in quotation marks
    const NONE: [&str; 16] = [
        "REFUSED",
        "STOPPED",
        "the user has come",
        "the user is typing in",
        "the user is working in",
        "while the user works there",
        "that place is not",
        "is a place in",
        "so nothing was closed",
        "was not closed",
        "was not changed",
        "the window of the last run",
        "the connection to the user's browser",
        "is minimized",
        "takes down, up",
        "names no key",
    ];
    if NONE.iter().any(|words| bare.contains(words)) {
        return None;
    }
    KINDS.iter().find(|(words, _)| bare.contains(words)).map(|(_, kind)| *kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For the tests that move entries to a list: a list that fails in one of them would count as silent in the other.
    static IN_TURN: Mutex<()> = Mutex::new(());

    fn list() -> Vec<String> {
        HEAD.lines().map(str::to_string).collect()
    }

    #[test]
    fn the_list_is_only_where_a_full_path_says() {
        let home = std::env::temp_dir().join(format!("offhandy-faults-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        for path in [r"C:\shared\list.md", r"\\pc\share\faults.md"] {
            fs::write(home.join("faults.path"), format!("\u{feff}{path}\r\n")).unwrap();
            assert_eq!(place(&home), Path::new(path));
        }
        for path in [
            "",
            "list.md",
            r"C:list.md",
            r"\list.md",
            r"\\.\pipe\list.md",
            r"\\?\C:\list.md",
            "https://example.com/list.md",
            r"C:\shared\start.cmd",
        ] {
            fs::write(home.join("faults.path"), path).unwrap();
            assert_eq!(place(&home), home.join("faults.md"), "{path}");
        }
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_line_is_read_as_it_was_written() {
        for line in [
            "- #7 slow | example.com | --type Edit \"Phone\" | DESK LAPTOP | 3x, last 4.2 s | 2026-01-30 to 2026-02-01",
            "- fault | paint | the brush / does nothing | DESK | 1x | 2026-01-30",
            "- #1 fault | paint | x | DESK | 2x | 2026-01-30 | was #3 | fixed 2026-02-01 abc: y",
        ] {
            assert_eq!(Entry::read(line).unwrap().line(), line);
        }
        assert!(Entry::read("A line of a person").is_none() && Entry::read("- #x fault | a | b | c | 1x | d").is_none());
    }

    #[test]
    fn the_same_fault_counts_up_and_a_fixed_one_comes_back_as_new() {
        let mut lines = list();
        for what in ["a", "b", "a"] {
            add(&mut lines, Entry::new("fault", "app", what, ""));
        }
        let open = entries(&lines, "## Open");
        assert_eq!(open.iter().map(|(_, e)| (e.number, e.count)).collect::<Vec<_>>(), [(Some(1), 2), (Some(2), 1)]);
        let fixed = lines.remove(open[0].0);
        append(&mut lines, "## Fixed", fixed);
        add(&mut lines, Entry::new("fault", "app", "a", ""));
        let last = &entries(&lines, "## Open")[1].1;
        assert_eq!((last.number, last.count, last.more.as_str()), (Some(3), 1, "was #1"));
    }

    #[test]
    fn an_entry_that_comes_while_others_move_follows_them() {
        let _turn = IN_TURN.lock();
        *SILENT.lock().unwrap() = [None; 2];
        let home = std::env::temp_dir().join(format!("offhandy-moving-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let (others, folder) = (hold(&home.join("faults.moving.md"), Instant::now()).unwrap(), home.clone());
        let fault = Noticed { kind: "fault", topic: "app".into(), what: "a".into(), figures: String::new() };
        assert_eq!(record(&home, &[fault]).unwrap(), "recorded this fault in the list of --faults");
        let run = std::thread::spawn(move || move_over(&folder));
        std::thread::sleep(Duration::from_millis(300));
        drop(others);
        run.join().unwrap();
        assert!(fs::read_to_string(home.join("faults.md")).is_ok_and(|list| list.contains("| app | a |")));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_damaged_list_begins_anew() {
        let _turn = IN_TURN.lock();
        let home = std::env::temp_dir().join(format!("offhandy-damaged-{}", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("faults.md"), "- #7 fault | app | a | PC | 1x | 2026-01-30\n").unwrap();
        report(&home, "app", "b").unwrap();
        assert!(open(&home).unwrap().contains("> - #1 fault | app | b |"));
        assert!(fs::read_to_string(home.join("faults.damaged.md")).unwrap().starts_with("- #7"));
        fs::write(home.join("faults.path"), home.join("sub").join("other.md").to_str().unwrap()).unwrap();
        fs::create_dir(home.join("sub")).unwrap();
        fs::write(home.join("sub").join("other.md"), "of the user").unwrap();
        assert!(open(&home).is_err_and(|why| why.contains("this is no list of faults")));
        assert_eq!(fs::read_to_string(home.join("sub").join("other.md")).unwrap(), "of the user");
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_long_list_shows_its_newest_entries() {
        let lines: Vec<String> = (0..300).map(|i| format!("- #{i} {}", "x".repeat(200))).collect();
        let shown = as_data(&lines);
        assert!(shown.starts_with("... ") && shown.len() < SHOWN + 1000 && shown.contains("> - #299 ") && !shown.contains("> - #99 "));
    }

    #[test]
    fn nothing_private_comes_into_the_list() {
        assert_eq!(kind_of("FAILED: Edit \"Phone\" shows \"covers 1\" instead of \"2\""), Some("it shows something else than the value"));
        assert_eq!(kind_of("FAILED: my own words"), None);
        assert_eq!(kind_of("FAILED: 10,000 messages wait for this window already, so Windows takes no more"), Some("no answer"));
        assert_eq!(kind_of("REFUSED: this is a password field"), None);
        assert_eq!(kind_of("FAILED: the connection to the user's browser has ended: they have closed it"), None);
        for theirs in [
            "the user is typing in this program, and this step could take their keyboard; try again when they pause",
            "the user is working in this program, and this step could take their keyboard; try again when they have left it",
        ] {
            assert_eq!(kind_of(&format!("FAILED: {theirs}. The step had begun already, so look before you repeat it")), None);
        }
        let waits = "is not selected after the click. It may need the mouse, and that has to wait while the user works there";
        assert_eq!(kind_of(&format!("FAILED: ListItem \"A\" {waits}")), None);
        assert_eq!(
            kind_of("FAILED: Chrome draws no picture of this page now. When the user has minimized its window, wait"),
            Some("no picture")
        );
        assert_eq!(kind_of("FAILED: \"Paint\" does not answer, so it was not closed; the program hangs or is busy"), None);
    }
}
