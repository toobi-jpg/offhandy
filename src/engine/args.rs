//! The command line: a window and steps in order.

/// Where the windows of a job stand: the setting `where`, or --where for one job.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Where {
    /// On the side screen, but a minimized one stays minimized.
    Auto,
    /// Where they are, and a new one behind the others.
    Background,
    /// Where the user sees them, also from minimized and with one screen.
    Front,
}

impl Where {
    pub fn of(text: &str) -> Option<Where> {
        match text.to_lowercase().as_str() {
            "auto" => Some(Where::Auto),
            "background" => Some(Where::Background),
            "front" => Some(Where::Front),
            _ => None,
        }
    }
}

#[derive(Clone, Default)]
pub struct Job {
    pub window: Option<String>,
    pub steps: Vec<(&'static str, Vec<String>)>,
    pub done: bool,
    pub close: bool,
    /// Seconds between two looks, minutes in all.
    pub every: Option<(f64, f64)>,
    pub place: Option<Where>,
}

/// The steps with the least and the largest number of values.
const STEPS: [(&str, usize, usize); 36] = [
    ("list", 0, 1),
    ("read", 0, 1),
    ("look", 0, 0),
    ("click", 1, 1),
    ("tap", 1, 1),
    ("right", 1, 1),
    ("double", 1, 1),
    ("hover", 1, 1),
    ("drag", 2, 2),
    ("scroll", 1, 2),
    ("set", 2, 2),
    ("type", 2, 2),
    ("enter", 2, 2),
    ("key", 2, 2),
    ("size", 1, 1),
    ("clipboard", 0, 1),
    ("save", 1, 1),
    ("wait", 1, 2),
    ("gone", 1, 2),
    ("open", 1, 1),
    ("new", 1, 1),
    ("back", 0, 0),
    ("forward", 0, 0),
    ("reload", 0, 0),
    ("tab", 1, 1),
    ("start", 1, 1),
    ("front", 0, 0),
    ("sign-in", 1, 1),
    ("note", 1, 1),
    ("fault", 1, 1),
    ("faults", 0, 0),
    ("fixed", 2, 2),
    ("done", 0, 0),
    ("close", 0, 0),
    ("every", 1, 2),
    ("where", 1, 1),
];

fn step(arg: &str) -> Option<&'static (&'static str, usize, usize)> {
    let name = arg.strip_prefix("--")?.split('=').next()?;
    STEPS.iter().find(|(step, ..)| *step == name)
}

/// Whether an argument looks like a step that does not exist, so that a slip is not taken for a text.
fn unknown(arg: &str) -> bool {
    arg.starts_with('-') && arg.len() > 1 && !arg.contains(' ') && arg.parse::<f64>().is_err()
}

pub fn parse(argv: &[String]) -> Result<Job, String> {
    let mut args = argv.iter().peekable();
    let window = args.next_if(|arg| step(arg).is_none() && !unknown(arg)).cloned();
    let mut job = Job { window, ..Job::default() };
    while let Some(arg) = args.next() {
        let Some((name, least, most)) = step(arg) else { return Err(format!("unrecognized arguments: {arg}")) };
        let mut values: Vec<String> = arg.split_once('=').map(|(_, value)| value.to_string()).into_iter().collect();
        while values.len() < *most {
            match args.next_if(|next| step(next).is_none() && (values.len() < *least || !unknown(next))) {
                Some(value) => values.push(value.clone()),
                None => break,
            }
        }
        if values.len() > *most {
            return Err(format!("argument --{name}: it takes no value"));
        }
        if values.len() < *least {
            let count = if *least == 1 { "one argument".into() } else { format!("{least} arguments") };
            return Err(format!("argument --{name}: expected {count}"));
        }
        let number = |text: &String| {
            text.parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0).ok_or(format!("argument --{name}: invalid number: '{text}'"))
        };
        match *name {
            "done" => job.done = true,
            "close" => job.close = true,
            "where" => {
                job.place = Some(Where::of(&values[0]).ok_or("argument --where: it takes auto, background or front")?);
            }
            "every" => job.every = Some((number(&values[0])?, values.get(1).map_or(Ok(60.0), number)?)),
            _ => {
                if matches!(*name, "wait" | "gone") {
                    values.get(1).map(number).transpose()?;
                    if values[0].contains('!') && values[0].split('|').all(|text| text.trim().is_empty() || text.trim().starts_with('!')) {
                        return Err(format!("argument --{name}: a text after ! only stops it, so it needs the text of the good end too"));
                    }
                }
                if *name == "clipboard" && arg == "--clipboard" && values == ["page"] {
                    return Err(
                        "argument --clipboard: 'page' stands first when it is the WINDOW, and --clipboard=page puts this word there".into(),
                    );
                }
                if *name == "clipboard" && values.iter().any(String::is_empty) {
                    return Err("argument --clipboard: the text is empty".into());
                    // else a text that got lost would show what the user has copied
                }
                if values.is_empty() {
                    values.push(String::new());
                }
                job.steps.push((name, values));
            }
        }
    }
    Ok(job)
}

/// The keys of --key in the names of Offhandy. Agents also know them by the names of other programs.
pub fn keys(text: &str) -> Vec<String> {
    let usual = |key: &str| match key {
        "return" => "enter".into(),
        "escape" => "esc".into(),
        "del" => "delete".into(),
        "control" => "ctrl".into(),
        "pgup" => "pageup".into(),
        "pgdn" => "pagedown".into(),
        _ => match key.strip_prefix("arrow") {
            Some(way @ ("up" | "down" | "left" | "right")) => way.to_string(),
            _ => key.to_string(),
        },
    };
    text.to_lowercase().split_whitespace().map(|keys| keys.split('+').map(usual).collect::<Vec<_>>().join("+")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::about;

    fn parsed(line: &[&str]) -> Result<Job, String> {
        parse(&line.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn other_names_of_keys() {
        assert_eq!(keys("shift+Return Escape  ArrowDown Control+Del a"), ["shift+enter", "esc", "down", "ctrl+delete", "a"]);
    }

    #[test]
    fn a_window_and_steps_in_order() {
        let job = parsed(&["My app", "--click", "OK", "--set", "Speed", "-5", "--list", "--wait", "Done", "3", "--done"]).unwrap();
        assert_eq!(job.window.as_deref(), Some("My app"));
        assert_eq!(job.steps.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["click", "set", "list", "wait"]);
        assert_eq!((&job.steps[1].1[..], &job.steps[2].1[..]), (&["Speed".to_string(), "-5".into()][..], &[String::new()][..]));
        assert!(job.done && !job.close);
        assert_eq!(parsed(&["--type=page", "a=b"]).unwrap().steps, [("type", vec!["page".to_string(), "a=b".into()])]);
        assert_eq!(parsed(&["--clipboard=page", "--clipboard=--done"]).unwrap().steps.len(), 2);
        assert_eq!(parsed(&["--every", "120", "--look"]).unwrap().every, Some((120.0, 60.0)));
        let job = parsed(&["My app", "--where", "Background", "--click", "OK"]).unwrap();
        assert!(job.place == Some(Where::Background) && job.steps.len() == 1);
    }

    #[test]
    fn a_slip_is_an_error() {
        for (line, words) in [
            (&["page", "--look", "chart"][..], "unrecognized arguments: chart"),
            (&["--look", "page"], "unrecognized arguments: page"),
            (&["page", "--clik", "OK"], "unrecognized arguments: --clik"),
            (&["-x"], "unrecognized arguments: -x"),
            (&["page", "--set", "Name", "--list"], "expected 2 arguments"),
            (&["page", "--look=x"], "takes no value"),
            (&["--clipboard", ""], "the text is empty"),
            (&["--clipboard", "page"], "'page' stands first"),
            (&["page", "--wait", "Done", "soon"], "invalid number: 'soon'"),
            (&["page", "--wait", "!Error"], "needs the text of the good end too"),
            (&["page", "--every", "-1"], "invalid number"),
            (&["page", "--where", "behind"], "auto, background or front"),
        ] {
            assert!(parsed(line).is_err_and(|error| error.contains(words)), "{line:?}");
        }
    }

    #[test]
    fn the_help_explains_each_step_alone() {
        let help = |words: &[&str]| about(&words.iter().map(|word| word.to_string()).collect::<Vec<_>>()).unwrap();
        let whole = help(&["--help"]);
        for (step, ..) in STEPS.iter().filter(|(step, ..)| whole.contains(&format!("--{step}"))) {
            let part = help(&["--help", step]);
            assert!(part.contains(&format!("--{step}")) && part.len() < whole.len() / 3, "{step}: {part}");
        }
        let key = help(&["--help", "--key"]);
        assert!(key.starts_with("  --key NAME") && key.contains("\"f1\" to \"f12\"") && !key.contains("--size"), "{key}");
        assert!(help(&["--help", "forward"]).contains("--back, --forward, --reload\n"));
        let open = help(&["--help", "open"]);
        assert!(["\n  edge --open", "\n  chrome --open", "\n  brave --open"].iter().all(|line| open.contains(line)), "{open}");
        assert!(help(&["--help", "close"]).contains("--done  ") && help(&["--help", "fault"]).contains("The list is the file faults.md"));
        assert!(help(&["--help", "xyz"]) == whole && help(&["-h", "--"]) == whole);
    }
}
