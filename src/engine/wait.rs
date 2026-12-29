//! The steps --wait and --gone: what they look for, and what they say. The looks themselves are in steps.rs, for pages and for apps.

use crate::engine::run::{Stop, ACTIONS, LOADS};
use crate::engine::text::{awaited, found_for, number_text, quote};
use std::mem::replace;
use std::time::{Duration, Instant};

/// A wait ends early when nothing has changed for so many seconds.
pub const STILL: f64 = 12.0;
/// Seconds that a click waits for a control with the name before it takes a text or an image that has it.
pub const ANYTHING: f64 = 1.0;

pub fn seconds(n: f64) -> Duration {
    Duration::from_secs_f64(n)
}

/// What the window showed before the last action of the texts that stop the next --wait: only a new one stops it.
#[derive(Default)]
pub struct Old {
    texts: Vec<String>,
    names: Option<Vec<String>>,
}

impl Old {
    /// The texts after a ! in the waits that follow an action.
    pub fn of(next: &[(&'static str, Vec<String>)]) -> Old {
        let waits = next
            .iter()
            .take_while(|(step, _)| !ACTIONS.contains(step) && !LOADS.contains(step))
            .filter(|(step, _)| matches!(*step, "wait" | "gone"));
        let texts = waits
            .flat_map(|(_, v)| v[0].split('|'))
            .filter_map(|t| Some(t.trim().strip_prefix('!')?.trim_start_matches('!').trim().to_string()));
        Old { texts: texts.filter(|t| !t.is_empty()).collect(), names: None }
    }

    /// The texts to look for before the action, only once for each action.
    pub fn wanted(&mut self) -> Option<Vec<String>> {
        Some(std::mem::take(&mut self.texts)).filter(|texts| !texts.is_empty())
    }

    /// Keeps what was there. None: nobody could look, and then every text counts as new.
    pub fn keep(&mut self, names: Option<Vec<String>>) {
        self.names = names;
    }

    /// Whether the window shows this name more often than before the action.
    fn is_new(&self, name: &str, now: &[String]) -> bool {
        let count = |names: &[String]| names.iter().filter(|n| *n == name).count();
        self.names.as_ref().is_none_or(|old| count(now) > count(old))
    }

    /// The first of these texts that the window shows. One with a ! counts only when it is new.
    fn seen<'t, 'n>(&self, wanted: &[&'t str], now: &'n [String]) -> Option<(&'t str, &'n str)> {
        wanted.iter().find_map(|text| {
            let name = now
                .iter()
                .find(|name| awaited(text.trim_start_matches('!'), name) && (!text.starts_with('!') || self.is_new(name, now)))?;
            Some((*text, name.as_str()))
        })
    }

    /// Says for a wait that ends without a result which of its texts with a ! is old.
    fn tell(&self, wanted: &[&str], now: &[String]) -> String {
        let old = now.iter().find(|name| wanted.iter().any(|text| text.starts_with('!') && awaited(text.trim_start_matches('!'), name)));
        old.map(|name| format!(". The text {} was there already before the step, so it did not stop the wait", quote(name, 90)))
            .unwrap_or_default()
    }
}

/// The texts of a --wait or a --gone, and what it has seen until now.
pub struct Wait<'t> {
    texts: &'t str,
    /// The texts that end it when they come.
    come: Vec<&'t str>,
    /// Those that end it when all of them are gone.
    go: Vec<&'t str>,
    limit: f64,
    pub start: Instant,
    /// The last name with a text that is to go.
    left: Option<String>,
    away: bool,
}

impl<'t> Wait<'t> {
    pub fn new(texts: &'t str, limit: f64, gone: bool) -> Wait<'t> {
        let all = texts.split('|').map(str::trim).filter(|t| !t.trim_matches([' ', '!']).is_empty());
        let (go, come) = all.partition(|t| gone && !t.starts_with('!'));
        Wait { texts, come, go, limit, start: Instant::now(), left: None, away: false }
    }

    pub fn words(&self) -> Vec<&'t str> {
        self.come.iter().chain(&self.go).map(|t| t.trim_start_matches('!').trim()).collect()
    }

    pub fn is_over(&self) -> bool {
        self.start.elapsed().as_secs_f64() > self.limit
    }

    /// Whether it may end before its time.
    pub fn is_short(&self) -> bool {
        self.limit <= 60.0
    }

    /// The end of the wait when the window shows these names, None when it goes on. `whole`: they are all that it shows. Else a part of it gave no
    /// answer, and a text that is to go can be there.
    pub fn end(&mut self, old: &Old, names: &[String], whole: bool) -> Option<Result<String, Stop>> {
        let after = |name: &str| format!("{} after {:.1} s", quote(name, 300), self.start.elapsed().as_secs_f64());
        if let Some((text, name)) = old.seen(&self.come, names) {
            let line = after(name) + &found_for(text, name);
            return Some(if text.starts_with('!') {
                Err(Stop::Fail(format!("STOPPED: the window shows {line}")))
            } else {
                Ok(format!("seen {line}"))
            });
        }
        let left = names.iter().find(|name| self.go.iter().any(|text| awaited(text, name)));
        if left.is_some() || !whole || self.go.is_empty() {
            (self.left, self.away) = (left.cloned().or(self.left.take()), false);
            return None;
        }
        Some(Ok(match &self.left {
            Some(name) => format!("gone {}", after(name)),
            None => format!("{} is not there, and this step has not seen it", quote(&self.go.join("|"), 300)),
        }))
    }

    /// Whether the end needs a second look: the page can show a text a moment after the click, and one on its way to the next page shows none.
    pub fn looks_again(&mut self) -> bool {
        !self.go.is_empty() && !replace(&mut self.away, true)
    }

    pub fn failed(&self, old: &Old, names: &[String]) -> Stop {
        let (miss, how) = match &self.left {
            Some(name) => (format!("{} is still there", quote(name, 300)), "after"),
            None if !self.go.is_empty() => {
                (format!("the window did not tell whether {} is gone", quote(&self.go.join("|"), 300)), "within")
            }
            None => (format!("none of {}", quote(self.texts, 300)), "within"),
        };
        let old = old.tell(&self.come, names);
        Stop::NotYet(if self.is_over() {
            format!("FAILED: {miss} {how} {} s{old}", number_text(self.limit))
        } else {
            format!("FAILED: {miss}{old}, and the page has not changed for {STILL} s, so the wait ended early. If the site still works on something, give it 61 to 120 s; for something that takes minutes use --every")
        })
    }
}
