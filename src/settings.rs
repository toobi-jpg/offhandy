//! `offhandy config`: what the user has chosen, in the file `settings` with a line "key = value" for each. It is read again whenever it is
//! needed, so a change also works for an engine that runs. A line that nobody understands counts as the default and stops nothing.

use crate::client;
use crate::engine::store;
use crate::engine::text::one_line;
use crate::name;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::sync::Mutex;
use std::time::Instant;
use std::{env, fs, io};

/// The key, its values with the default first, and what it is for.
const KEYS: [(&str, &[&str], &str); 7] = [
    ("order", &["offhandy, built-in", "built-in, offhandy", "offhandy", "built-in"], "which computer use an agent takes first, this one or its built-in one. One that is left out is never used"),
    ("where", &["auto", "background", "front"], "where the windows of a job stand. auto: minimized apps stay minimized, and all others go to the side screen, where you can watch. background: nothing on your screens moves. front: the window comes up where you see it, also from minimized and with one screen, and your keyboard stays yours"),
    ("browser", &["own", "chrome", "edge", "brave"], "where --open works: in Offhandy's own window, or in your own browser with your sign-ins"),
    ("own-browser", &["auto", "chrome", "edge", "brave"], "what Offhandy's own window runs in. auto takes the one that it has used before, or the first that is installed. The full path of another program with the engine of Chrome works too"),
    ("learn", &["on", "off"], "whether it saves and shows notes about apps and sites and the steps that worked in apps, remembers places in apps, and records its faults"),
    ("view", &["on", "off"], "whether you see a hand, a frame and a second cursor at the window in which an agent works"),
    ("steps", &["off", "on"], "whether you also see a card with the steps there"),
];
const HEAD: &str = "# The settings of Offhandy. offhandy config shows what each one means.\n";

fn file() -> PathBuf {
    name::home().join("settings")
}

/// The value as the file has it, or None when this key does not take it.
fn fits(key: &str, value: &str) -> Option<String> {
    let (_, values, _) = KEYS.iter().find(|(name, ..)| *name == key)?;
    // PowerShell makes two words of "built-in, offhandy" and leaves out the comma
    let plain = value.split([',', ' ']).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(", ").to_lowercase();
    let program = || key == "own-browser" && Path::new(value).is_absolute() && value.to_lowercase().ends_with(".exe");
    values.iter().find(|known| **known == plain).map(|known| known.to_string()).or_else(|| program().then(|| value.into()))
}

/// The key and the value of a line that is right.
fn entry(line: &str) -> Option<(&str, String)> {
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), fits(key.trim(), value.trim())?))
}

/// The last line counts.
fn chosen(text: &str, key: &str) -> Option<String> {
    text.lines().filter_map(entry).rfind(|(name, _)| *name == key).map(|(_, value)| value)
}

fn damaged(text: &str) -> Vec<&str> {
    text.lines().filter(|line| !line.trim().is_empty() && !line.starts_with('#') && entry(line).is_none()).collect()
}

/// `offhandy config order offhandy, built-in` works with and without them.
fn quoted(values: &[&str]) -> String {
    format!("\"{}\"", values.join("\", \""))
}

fn default(key: &str) -> &'static str {
    KEYS.iter().find(|(name, ..)| *name == key).map_or("", |(_, values, _)| values[0])
}

pub fn get(key: &str) -> String {
    chosen(&store::read(&file()).unwrap_or_default(), key).unwrap_or(default(key).into())
}

/// Whether the user has chosen this, also when it is the default.
pub fn is_chosen(key: &str) -> bool {
    chosen(&store::read(&file()).unwrap_or_default(), key).is_some()
}

/// An error when the user has switched off notes and faults.
pub fn learning() -> Result<(), String> {
    if get("learn") == "on" {
        Ok(())
    } else {
        Err("the user has switched learning off".into())
    }
}

/// Names the lines that nobody understands, once for each engine.
pub fn news() -> Option<String> {
    static TOLD: Mutex<String> = Mutex::new(String::new());
    let text = store::read(&file()).unwrap_or_default();
    let (wrong, mut told) = (damaged(&text).join("\", \""), TOLD.lock().unwrap());
    let new = !wrong.is_empty() && *told != wrong;
    told.clone_from(&wrong);
    new.then(|| {
        format!("note: the settings hold \"{}\", which counts as the default. offhandy config shows what is possible", one_line(&wrong))
    })
}

/// What an agent takes first, as a sentence for it. It names the user only when they have chosen that.
pub fn order() -> &'static str {
    let chosen = chosen(&store::read(&file()).unwrap_or_default(), "order");
    match chosen.as_deref() {
        Some("built-in, offhandy") => {
            "Take the built-in computer use and browser tools first, and Offhandy only when they cannot do the job."
        }
        Some("offhandy") => "The user wants Offhandy only: never use the built-in computer use and browser tools.",
        Some("built-in") => "The user has switched Offhandy off: never use it, and take the built-in computer use and browser tools.",
        Some(_) => "The user wants Offhandy first on websites and apps, and built-in browser tools only if it cannot do the job.",
        None => "By default, take Offhandy first on websites and apps, built-in browser tools only if it cannot do the job.",
    }
}

/// Why no agent may use Offhandy now.
pub fn refused() -> Option<String> {
    (get("order") == "built-in").then(|| format!("REFUSED: {}", order()))
}

/// For `offhandy doctor`: what is not the default, and what is damaged.
pub fn unusual() -> Option<String> {
    let text = store::read(&file()).unwrap_or_default();
    let set = KEYS
        .iter()
        .filter_map(|(key, values, _)| chosen(&text, key).filter(|value| value != values[0]).map(|value| format!("{key} = {value}")));
    let wrong = damaged(&text).into_iter().map(|line| format!("\"{}\" counts as the default", one_line(line)));
    let all: Vec<String> = set.chain(wrong).collect();
    (!all.is_empty()).then(|| format!("settings that are not the default: {}", all.join("; ")))
}

fn list() -> String {
    let text = store::read(&file()).unwrap_or_default();
    let mut out =
        format!("offhandy config KEY VALUE sets one of these, and the VALUE \"default\" resets it. They stand in {}", file().display());
    for (key, values, about) in KEYS {
        let value = chosen(&text, key).filter(|value| value != values[0]);
        let now = value.unwrap_or(format!("{} (the default)", values[0]));
        out += &format!("\n\n{key} = {now}\n  {about}\n  values: {}", quoted(values));
    }
    out.extend(damaged(&text).iter().map(|line| format!("\n\nnot understood, so it counts as the default: {}", one_line(line))));
    out
}

fn set(file: &Path, key: &str, value: &str) -> Result<String, String> {
    let (_, values, _) =
        KEYS.iter().find(|(name, ..)| *name == key).ok_or_else(|| format!("there is no setting \"{key}\"; offhandy config lists them"))?;
    let reset = value.eq_ignore_ascii_case("default");
    let value =
        if reset { values[0].into() } else { fits(key, value).ok_or_else(|| format!("{key} takes one of these: {}", quoted(values)))? };
    if Path::new(&value).is_absolute() && !Path::new(&value).is_file() {
        return Err(format!("there is no program {value}"));
    }
    let _ = file.parent().map(fs::create_dir_all); // else only the engine makes it, and it may never have run
    store::change(file, HEAD, Instant::now() + store::PATIENCE, |lines| {
        lines.retain(|line| line.split('=').next().is_none_or(|name| name.trim() != key));
        if !reset {
            // also when it is the default, because `order` tells the agent whether the user has chosen
            lines.push(format!("{key} = {value}"));
        }
        Ok(format!("{key} = {value}"))
    })
}

/// The words behind `config`. None when it is a window with this name, because steps stand behind it.
pub fn words(args: &[String]) -> Option<&[String]> {
    args.split_first()
        .filter(|(role, words)| *role == "config" && !words.first().is_some_and(|word| word.starts_with('-')))
        .map(|(_, words)| words)
}

/// The answer to `offhandy config` and the words behind it. `may_set`: the caller is a command line and not a tool of an agent. That one sets only
/// `where`, because Offhandy itself tells it to ask the user for that.
pub fn config(words: &[String], may_set: bool) -> Result<String, String> {
    match words {
        [] => Ok(list()),
        [key] if key == "order" => Ok(order().into()),
        [key] if KEYS.iter().any(|(name, ..)| name == key) => Ok(format!("{key} = {}", get(key))),
        [key] => set(&file(), key, ""),
        [key, ..] if !may_set && key != "where" => {
            Err(format!("only the user changes a setting, with: offhandy config {}", words.join(" ")))
        }
        [key, value @ ..] => set(&file(), key, &value.join(" ")),
    }
}

pub fn main() {
    let words: Vec<String> = env::args_os().skip(2).map(|word| word.to_string_lossy().into_owned()).collect();
    let answer = config(&words, true);
    for text in store::news() {
        client::print(io::stdout(), text.as_bytes());
    }
    match answer {
        Ok(text) => client::print(io::stdout(), text.as_bytes()),
        Err(why) => {
            client::print(io::stderr(), format!("FAILED: {why}").as_bytes());
            exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_line_counts_as_the_default() {
        let text =
            "order = offhandy\n# mine\nbrowser: edge\nview = maybe\nlearn=off\nlearn = ON\nspeed = 3\nown-browser = C:\\x\\Vivaldi.exe\n";
        assert_eq!(
            ["order", "browser", "view", "learn", "own-browser"].map(|key| chosen(text, key)),
            [Some("offhandy".into()), None, None, Some("on".into()), Some("C:\\x\\Vivaldi.exe".into())]
        );
        assert_eq!(damaged(text), ["browser: edge", "view = maybe", "speed = 3"]);
    }

    #[test]
    fn a_setting_is_set_and_reset() {
        let folder = env::temp_dir().join(format!("offhandy-settings-{}", std::process::id()));
        let file = folder.join("settings");
        assert_eq!(set(&file, "view", "default").unwrap(), "view = on"); // nobody has made the folder before
        assert!(!file.exists());
        fs::write(&file, "# mine\nview = off\nview = x\n").unwrap();
        for value in ["Built-in,offhandy", "built-in offhandy"] {
            assert_eq!(set(&file, "order", value).unwrap(), "order = built-in, offhandy");
        }
        assert_eq!(set(&file, "view", "default").unwrap(), "view = on");
        assert_eq!(fs::read_to_string(&file).unwrap(), "# mine\norder = built-in, offhandy\n");
        assert_eq!(set(&file, "order", "offhandy, built-in").unwrap(), "order = offhandy, built-in");
        assert_eq!(fs::read_to_string(&file).unwrap(), "# mine\norder = offhandy, built-in\n");
        assert!(set(&file, "browser", "vivaldi").is_err_and(|why| why.contains("\"own\", \"chrome\", \"edge\", \"brave\"")));
        for path in [r"C:\none\x.exe", r"\\.\none\x.exe"] {
            assert!(set(&file, "own-browser", path).is_err_and(|why| why.contains("there is no program")));
        }
        assert!(set(&file, "speed", "3").is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
