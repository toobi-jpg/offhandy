//! The command line of `offhandy hands`: steps in order. All of it is read before the first step, so a slip never stops a job midway.

use super::input::{self, Chord};
use std::time::Duration;

/// A place in the last picture, or the name of a visible control.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    At(i32, i32),
    Name(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    None,
    Left,
    Double,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Look(Option<usize>),
    List(String),
    Mouse(Press, Place),
    Drag(Place, Place),
    /// Notches of the wheel, down or with a minus up.
    Scroll(Place, i32),
    Type(String),
    Key(Vec<Chord>),
    Wait(String, Duration),
    App(String),
    Done,
}

impl Step {
    /// Whether it needs the mouse, the keyboard or the front window.
    pub fn acts(&self) -> bool {
        !matches!(self, Step::Look(_) | Step::List(_) | Step::Wait(..) | Step::Done)
    }
}

/// The steps with the least and the largest number of values.
const STEPS: [(&str, usize, usize); 13] = [
    ("look", 0, 1),
    ("list", 0, 1),
    ("move", 1, 1),
    ("click", 1, 1),
    ("double", 1, 1),
    ("right", 1, 1),
    ("drag", 2, 2),
    ("scroll", 2, 2),
    ("type", 1, 1),
    ("key", 1, 1),
    ("wait", 1, 2),
    ("app", 1, 1),
    ("done", 0, 0),
];

pub fn parse(args: &[String]) -> Result<Vec<Step>, String> {
    let known = |arg: &str| {
        let name = arg.strip_prefix("--")?.split('=').next()?;
        STEPS.iter().find(|(step, ..)| *step == name)
    };
    let (mut steps, mut args) = (Vec::new(), args.iter().peekable());
    while let Some(arg) = args.next() {
        let Some((name, least, most)) = known(arg) else {
            let names: Vec<String> = STEPS.iter().map(|(name, ..)| format!("--{name}")).collect();
            return Err(format!("hands has no step \"{arg}\", only {}", names.join(" ")));
        };
        let mut values: Vec<&str> = arg.split_once('=').map(|(_, value)| value).into_iter().collect();
        while values.len() < *most {
            // a value that may be missing never looks like a step, so that a slip is not taken for a text
            match args.next_if(|next| known(next).is_none() && (values.len() < *least || !next.starts_with("--"))) {
                Some(value) => values.push(value),
                None => break,
            }
        }
        if values.len() < *least {
            return Err(format!("--{name} needs {least} value{}", if *least > 1 { "s" } else { "" }));
        }
        steps.push(step(name, &values).map_err(|why| format!("--{name}: {why}"))?);
    }
    Ok(steps)
}

fn step(name: &str, values: &[&str]) -> Result<Step, String> {
    let first = values.first().copied().unwrap_or("");
    let filled = || if first.trim().is_empty() { Err("the value is empty".to_string()) } else { Ok(first.to_string()) };
    Ok(match name {
        "look" if first.is_empty() => Step::Look(None),
        "look" => Step::Look(Some(first.parse().ok().filter(|n| *n > 0).ok_or("the number of a screen is 1, 2 ...")?)),
        "list" => Step::List(first.into()),
        "move" => Step::Mouse(Press::None, place(first)?),
        "click" => Step::Mouse(Press::Left, place(first)?),
        "double" => Step::Mouse(Press::Double, place(first)?),
        "right" => Step::Mouse(Press::Right, place(first)?),
        "drag" => Step::Drag(place(first)?, place(values[1])?),
        "scroll" => {
            let notches = values[1].parse().ok().filter(|n| (-100..=100).contains(n) && *n != 0);
            Step::Scroll(
                place(first)?,
                notches.ok_or("the amount is a number of notches of the wheel, 1 to 100, with a minus to scroll up")?,
            )
        }
        "type" if first.is_empty() => return Err("the text is empty".into()),
        "type" if first.contains(|c: char| c.is_control() && !"\r\n\t".contains(c)) => {
            return Err("the text has a control character".into())
        }
        "type" => Step::Type(first.replace("\r\n", "\n").replace('\r', "\n")),
        "key" => Step::Key(input::chords(&filled()?)?),
        "wait" => {
            let seconds = values.get(1).map_or(Some(60.0), |n| n.parse().ok()).filter(|n| (0.0..=120.0).contains(n));
            Step::Wait(filled()?, Duration::from_secs_f64(seconds.ok_or("the seconds are a number from 0 to 120")?))
        }
        "app" => Step::App(filled()?),
        _ => Step::Done,
    })
}

fn place(text: &str) -> Result<Place, String> {
    if text.trim().is_empty() {
        return Err("a place is \"X,Y\" in the last picture, or the name of a control".into());
    }
    let numbers = text.split_once(',').and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)));
    Ok(numbers.map_or_else(|| Place::Name(text.into()), |(x, y)| Place::At(x, y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Vec<Step>, String> {
        parse(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn steps_in_order() {
        let steps = read(&[
            "--look",
            "--click",
            "640, 200",
            "--right",
            "File name:",
            "--drag",
            "1,2",
            "Bin",
            "--scroll",
            "5,6",
            "-3",
            "--look",
            "2",
            "--done",
        ]);
        assert_eq!(
            steps.unwrap(),
            [
                Step::Look(None),
                Step::Mouse(Press::Left, Place::At(640, 200)),
                Step::Mouse(Press::Right, Place::Name("File name:".into())),
                Step::Drag(Place::At(1, 2), Place::Name("Bin".into())),
                Step::Scroll(Place::At(5, 6), -3),
                Step::Look(Some(2)),
                Step::Done,
            ]
        );
    }

    #[test]
    fn values() {
        assert_eq!(read(&["--wait", "Saved|!Error", "2.5"]).unwrap(), [Step::Wait("Saved|!Error".into(), Duration::from_millis(2500))]);
        assert_eq!(read(&["--wait", "Saved"]).unwrap(), [Step::Wait("Saved".into(), Duration::from_secs(60))]);
        assert_eq!(read(&["--type", "a\r\nb\tc"]).unwrap(), [Step::Type("a\nb\tc".into())]);
        assert_eq!(read(&["--type", "--help"]).unwrap(), [Step::Type("--help".into())]);
        assert_eq!(read(&["--type=--click"]).unwrap(), [Step::Type("--click".into())]);
        assert_eq!(read(&["--list", "--done"]).unwrap(), [Step::List(String::new()), Step::Done]);
        assert_eq!(read(&["--click", "1,000 items"]).unwrap(), [Step::Mouse(Press::Left, Place::Name("1,000 items".into()))]);
    }

    #[test]
    fn slips() {
        for (args, why) in [
            (&["--clik", "1,2"][..], "no step"),
            (&["Notepad"], "no step"),
            (&["--click"], "needs 1 value"),
            (&["--click", "--done"], "needs 1 value"),
            (&["--drag", "1,2"], "needs 2 values"),
            (&["--list", "--lok"], "no step"),
            (&["--click", " "], "a place is"),
            (&["--look", "0"], "number of a screen"),
            (&["--scroll", "1,2", "0"], "notches"),
            (&["--scroll", "1,2", "9999"], "notches"),
            (&["--type", ""], "empty"),
            (&["--type", "a\u{1b}b"], "control character"),
            (&["--key", "ctrl+wat"], "wat"),
            (&["--wait", "A", "1000"], "seconds"),
            (&["--app", " "], "empty"),
        ] {
            let answer = read(args).unwrap_err();
            assert!(answer.contains(why), "{args:?}: {answer}");
        }
    }
}
