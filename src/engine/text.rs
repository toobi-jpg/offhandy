//! Names and texts: how the steps compare them, and how the output shows them.

use std::cmp::Reverse;
use std::collections::HashSet;

/// Signs that nobody sees. They can hide words in a text, or turn its direction around.
fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        || ('\u{e0000}'..='\u{e0fff}').contains(&c)
}

/// The words of a text with one space between them, without unseen signs, and with ' for each quotation mark.
fn words(text: &str, add: impl Fn(&mut String, char)) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        let before = out.len();
        for c in word.chars().filter(|c| !unseen(*c)) {
            add(&mut out, if c == '"' { '\'' } else { c });
        }
        if before > 0 && out.len() > before {
            out.insert(before, ' ');
        }
    }
    out
}

/// For comparing: without capitals, extra spaces and signs that nobody types. A name and what `cut` makes of it are the same here, so
/// every name works in a step as the output shows it.
pub fn norm(text: &str) -> String {
    words(text, |out, c| match c {
        '™' | '®' | '©' => {}
        '‘' | '’' => out.push('\''), // "Don’t save", which a keyboard writes with '
        _ => out.extend(c.to_lowercase()),
    })
}

/// Letters of the scripts in which words often stand without a space between them: Thai, Lao, Tibetan, Burmese, Khmer, Chinese, Japanese, Korean.
fn runs_on(c: char) -> bool {
    matches!(c, '\u{e00}'..='\u{109f}' | '\u{1100}'..='\u{11ff}' | '\u{1780}'..='\u{17ff}' | '\u{2e80}'..='\u{9fff}' | '\u{a960}'..='\u{a97f}'
        | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ffdc}' | '\u{20000}'..='\u{3ffff}')
}

/// Whether the name contains the text from the start of a word: "Sign in" is not in "Design Inspo". Between letters that run on, a word can
/// start anywhere. An empty text is in no name.
pub fn has(text: &str, name: &str) -> bool {
    let (text, name) = (norm(text), norm(name));
    !text.is_empty() && name.match_indices(&text).any(|(at, _)| before(&text, &name[..at]).is_empty())
}

/// The same for a text of --wait. There the first letter can be left out, so that "ancelled" stands for "Cancelled" and "cancelled".
pub fn awaited(text: &str, name: &str) -> bool {
    has(text, name) || longer(text, name).is_some()
}

/// The letters that a word has before the text, which begins at the end of this part of the name.
fn before<'n>(text: &str, part: &'n str) -> &'n str {
    let letter = |c: char| c.is_alphanumeric() && !runs_on(c);
    let rest = if text.starts_with(letter) { part.trim_end_matches(|c| letter(c) || c == '_') } else { part };
    &part[rest.len()..]
}

/// The word of the name that has one letter more in front than this text of --wait. Not for a short text, and never more than one letter: "ready"
/// is not in "already". A text with a capital is a whole word: "Locked" is not in "Blocked".
fn longer(text: &str, name: &str) -> Option<String> {
    if !text.trim_start().starts_with(char::is_lowercase) || text.chars().filter(|c| c.is_alphabetic()).count() < 5 {
        return None;
    }
    let (text, name) = (norm(text), norm(name));
    let at = name.match_indices(&text).find_map(|(at, _)| {
        let first = before(&text, &name[..at]);
        (first.chars().count() == 1 && first.chars().all(char::is_alphabetic)).then(|| at - first.len())
    })?;
    Some(name[at..].chars().take_while(|c| c.is_alphanumeric()).collect())
}

/// For the output of a --wait: the word that was found for a text without its first letter, because it can be another word.
pub fn found_for(text: &str, name: &str) -> String {
    let text = text.trim_start_matches('!').trim();
    match longer(text, name) {
        Some(word) if !has(text, name) => format!(" ({} for {})", quote(&word, 90), quote(text, 90)),
        _ => String::new(),
    }
}

/// Without spaces, line breaks and the invisible signs that editors put in.
pub fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace() && !"\u{feff}\u{200b}\u{2060}".contains(*c)).collect()
}

/// Whether a field shows the number that was typed in its own way of writing it: "202555014" as "20 255 50 14". Only spaces, brackets
/// and hyphens between two digits may differ; a sign, a comma or a digit less is another number.
pub fn same_number(typed: &str, shown: &str) -> bool {
    let bare = |text: &str| {
        let text: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && !"()".contains(*c)).collect();
        let digit = |at: Option<usize>| at.and_then(|at| text.get(at)).is_some_and(char::is_ascii_digit);
        (0..text.len()).filter(|i| text[*i] != '-' || !digit(i.checked_sub(1)) || !digit(Some(i + 1))).map(|i| text[i]).collect::<String>()
    };
    let typed = bare(typed);
    let digits = typed.strip_prefix(['+', '-']).unwrap_or(&typed);
    digits.contains(|c: char| c.is_ascii_digit()) && digits.chars().all(|c| c.is_ascii_digit() || ".,".contains(c)) && typed == bare(shown)
}

/// "Delete#2" as "Delete" and 2, the second one with that name.
pub fn nth(name: &str) -> Option<(&str, usize)> {
    let (before, n) = name.rsplit_once('#')?;
    if before.is_empty() {
        None
    } else {
        Some((before, digits(n)?))
    }
}

/// A name as the output prints it, `Edit "Due date"` or only `"Due date"`: the kind, or "", and the name itself. In a printed name no quotation
/// mark is left, so with a third one it is something else.
pub fn printed(name: &str) -> Option<(&str, &str)> {
    let (kind, rest) = name.trim().split_once('"')?;
    let (kind, inner) = (kind.trim_end(), rest.strip_suffix("...").unwrap_or(rest).strip_suffix('"')?);
    let right = kind.chars().all(|c| c.is_ascii_alphabetic()) && !inner.contains('"') && !inner.trim().is_empty();
    right.then_some((kind, inner))
}

/// Which of the texts of a --wait these controls show as the output prints them, each as often as there is such a control.
pub fn shown_as_printed<'c>(texts: &[&str], all: impl Iterator<Item = (&'c str, &'c str)> + Clone) -> Vec<String> {
    let of_one = |text: &&str| {
        let (kind, inner) = printed(text)?;
        let fits = |(its, name): &(&str, &str)| (kind.is_empty() || kind.eq_ignore_ascii_case(its)) && awaited(inner, name);
        Some(all.clone().filter(fits).map(|(_, name)| format!("{text}{}", found_for(inner, name))).collect::<Vec<_>>())
    };
    texts.iter().filter_map(of_one).flatten().collect()
}

/// The same name without the kind and the quotation marks.
pub fn unprinted(name: &str) -> &str {
    printed(name).map_or(name, |(_, inner)| inner)
}

/// Whether a name has a number of its own there, as "Issue #7" and "PR#7: Fix" have after "Issue" and "PR". Then "Issue #2" is a name too, and
/// not the second "Issue".
pub fn own_number(before: &str, name: &str) -> bool {
    let (before, name) = (norm(before), norm(name));
    let mut after = name.match_indices(&before).map(|(at, _)| name[at + before.len()..].trim_start());
    after.any(|rest| rest.strip_prefix('#').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
}

/// The error for "Due date#2" when fewer usable controls have that name: the line of the first one, and how many there are.
pub fn too_few(name: &str, first: &str, count: usize) -> String {
    let name = quote(name, 90);
    if count == 1 {
        format!("FAILED: {name} counts too far: there is only one, {first}. Use the name without a number")
    } else {
        format!("FAILED: {name} counts too far: there are only {count}. The first is {first}")
    }
}

/// The number in a text that has only digits.
pub fn digits(text: &str) -> Option<usize> {
    if text.chars().all(|c| c.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

/// The end of an error when nothing usable has this name: at most 5 that someone could have meant with it. First come the ones that share
/// words with it, then the ones that are written in a similar way. `of` gives the kind and the name of one, `may` whether to name it.
pub fn perhaps<T>(name: &str, all: impl IntoIterator<Item = T>, of: impl Fn(&T) -> (&str, &str), may: impl Fn(&T) -> bool) -> String {
    let words =
        |text: &str| norm(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<HashSet<_>>();
    let pairs = |text: &str| {
        let letters: Vec<char> = norm(text).chars().filter(|c| c.is_alphanumeric()).collect();
        letters.windows(2).map(|pair| (pair[0], pair[1])).collect::<HashSet<_>>()
    };
    let (own_words, own_pairs) = (words(name), pairs(name));
    let rate = |text: &str| {
        let pairs = pairs(text);
        let alike = 200 * own_pairs.intersection(&pairs).count() / (own_pairs.len() + pairs.len()).max(1); // in percent
        (own_words.intersection(&words(text)).count(), alike)
    };
    let mut rated: Vec<_> =
        all.into_iter().map(|one| (rate(of(&one).1), one)).filter(|((shared, alike), _)| *shared > 0 || *alike > 40).collect();
    rated.sort_by_key(|(rate, _)| Reverse(*rate));
    let mut told = HashSet::new();
    let line = |one: &T| format!("{} {}", of(one).0, quote(of(one).1, 60));
    let lines: Vec<String> = rated.iter().map(|(_, one)| one).filter(|one| told.insert(line(one)) && may(one)).take(5).map(line).collect();
    if lines.is_empty() {
        String::new()
    } else {
        format!(". Perhaps you mean {}", lines.join(" or "))
    }
}

/// A text of a page or an app for the output: on one line, at most n letters, and without a sign that could end the quotation marks
/// around it. So no page can write a line in the name of Offhandy.
pub fn cut(text: &str, n: usize) -> String {
    words(text, String::push).chars().take(n).collect()
}

/// The same in quotation marks. Dots after them say that there is more.
pub fn quote(text: &str, n: usize) -> String {
    let mut shown = cut(text, n.saturating_add(1));
    let more = shown.chars().count() > n;
    if more {
        shown.pop();
    }
    format!("\"{shown}\"{}", if more { "..." } else { "" })
}

/// What a control shows: a number as it is, a text in quotation marks, with \n for its line breaks. Words without quotation marks, such as
/// On or selected, are those of Offhandy.
pub fn value(text: &str, n: usize) -> String {
    if text.len() <= n && text.parse::<f64>().is_ok_and(f64::is_finite) {
        text.to_string()
    } else {
        quote(&text.trim_end().lines().collect::<Vec<_>>().join("\\n"), n)
    }
}

/// The value of a box to tick.
pub fn on_or_off(value: &str) -> Option<bool> {
    match norm(value).as_str() {
        "on" | "true" | "1" | "yes" | "enabled" | "checked" | "selected" => Some(true),
        "off" | "false" | "0" | "no" | "disabled" | "unchecked" => Some(false),
        _ => None,
    }
}

/// Numbers of controls as the rows that they make, for example "@41, @1 to @40".
pub fn in_rows(numbers: &[usize]) -> String {
    let mut rows: Vec<(usize, usize)> = Vec::new();
    for n in numbers {
        match rows.last_mut() {
            Some((_, end)) if *end + 1 == *n => *end = *n,
            _ => rows.push((*n, *n)),
        }
    }
    let row = |(low, high): &(usize, usize)| if low == high { format!("@{low}") } else { format!("@{low} to @{high}") };
    let more = if rows.len() > 10 { " and more" } else { "" };
    rows.iter().take(10).map(row).collect::<Vec<_>>().join(", ") + more
}

/// A text on one line, without the signs that nobody sees.
pub fn one_line(text: &str) -> String {
    let seen = |word: &str| word.chars().filter(|c| !unseen(*c) && *c != '\u{fffc}').collect::<String>();
    text.split_whitespace().map(seen).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The same for a text that later sessions read: a page may have put words into it, so it can lead to no address.
pub fn without_addresses(text: &str) -> String {
    let leads = |word: &str| {
        let bare = word.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '/');
        let host = bare.split('/').next().unwrap_or("");
        let (host, port) = host.split_once(':').unwrap_or((host, ""));
        let name = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '-');
        // without a path it can as well be the name of a file
        let site = bare.contains('/') && host.contains('.') && host.split('.').all(name) && host.parse::<f64>().is_err();
        word.contains("://")
            || ["//", "www.", "http:", "https:"].iter().any(|start| bare.starts_with(start))
            || bare.split_once('@').is_some_and(|(user, host)| user.ends_with(char::is_alphanumeric) && host.contains('.'))
            || site && port.chars().all(|c| c.is_ascii_digit())
    };
    one_line(text).split(' ').map(|word| if leads(&word.to_lowercase()) { "ADDRESS" } else { word }).collect::<Vec<_>>().join(" ")
}

/// The text of a page or an app from these words on, at most n letters, and how many are left. Each line begins with "> ", so that none can
/// pass for a line of Offhandy. None: it does not have the words.
pub fn excerpt(text: &str, start: &str, n: usize) -> Option<(String, usize)> {
    let lines = text.split(['\n', '\r', '\u{2028}', '\u{2029}']).map(one_line);
    let text = lines.filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
    let (mut small, mut places) = (String::new(), Vec::new()); // for each byte of the small letters the letter in the text: İ becomes two
    for (i, c) in text.chars().enumerate() {
        small.extend(c.to_lowercase());
        places.resize(small.len(), i);
    }
    let from = small.find(&one_line(start).chars().flat_map(char::to_lowercase).collect::<String>())?;
    let from = places.get(from).copied().unwrap_or(0);
    let left = text.chars().count() - from;
    let shown: String = text.chars().skip(from).take(n).collect();
    Some((shown.lines().map(|line| format!("> {line}")).collect::<Vec<_>>().join("\n"), left.saturating_sub(n)))
}

/// The lines of a text as they are, with their spaces and tabs, also the empty ones, and only without the signs that nobody sees. Each begins
/// with "> ", as those of an excerpt.
pub fn whole_lines(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let lines = text.split(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']);
    let seen = |line: &str| line.chars().filter(|c| *c == '\t' || !unseen(*c)).collect::<String>();
    lines.map(|line| format!("> {}", seen(line))).collect::<Vec<_>>().join("\n")
}

pub fn number_text(n: f64) -> String {
    if n.fract() == 0.0 {
        return format!("{n:.0}");
    }
    let digits = 5 - (n.abs().log10().floor() as i32).clamp(-9, 5);
    let text = format!("{n:.*}", digits as usize);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// "https://www.example.com:80/a?b" -> ("example.com", "/a")
pub fn host_and_path(url: &str) -> (String, String) {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").to_lowercase();
    let path = rest[end..].split(['?', '#']).next().unwrap_or("").to_string();
    (host.strip_prefix("www.").unwrap_or(&host).to_string(), path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_compared_without_what_nobody_types() {
        assert_eq!(norm("  Save\u{a0}As™ \n now "), "save as now");
        assert_eq!(norm("Ångström"), norm("ångström"));
        assert_eq!(norm("Don’t save"), norm("Don't save"));
        assert!(has("sign in", "Please Sign  in") && has("(new", "Page (new)"));
        assert!(!has("sign in", "Design inspiration") && !has("ollow", "Follow"));
        for (text, name) in
            [("完了", "処理が完了しました"), ("設定", "アカウント設定"), ("ID", "アカウントID"), ("저장", "문서저장"), ("บันทึก", "กดบันทึก")]
        {
            assert!(has(text, name), "{text} {name}");
        }
        assert!(!has("", "Save") && !has("™", "Save") && !has("失敗", "処理が完了しました") && !has("D", "アカウントID"));
    }

    #[test]
    fn a_hint_names_only_what_is_alike() {
        let hint = |name: &str, other: &str| perhaps(name, [other], |name| ("Button", name), |_| true);
        assert_eq!(hint("Login", "Log in with Google"), ". Perhaps you mean Button \"Log in with Google\"");
        assert_eq!(hint("Weather", "powershell"), "");
    }

    #[test]
    fn a_wait_finds_a_word_without_its_first_letter() {
        for (text, name) in
            [("ancelled", "Order Cancelled"), ("ancelled", "was cancelled"), ("egistration number", "Your registration number: 7")]
        {
            assert!(awaited(text, name) && !has(text, name), "{text} {name}");
        }
        assert!(awaited("saved", "Order saved") && awaited("error", "Error 5") && awaited("hird part", "Third part"));
        let others = [
            ("ready", "already"),
            ("valid", "invalid"),
            ("complete", "incomplete"),
            ("aved", "Saved"),
            ("rror", "Error"),
            ("a 100", "aa 100"),
            ("10000", "110000"),
            ("error", "_error"),
            ("Locked", "Blocked"),
            ("Print", "Sprint 12"),
            ("Bloccato", "Sbloccato"),
        ];
        for (text, name) in others {
            assert!(!awaited(text, name), "{text} {name}");
        }
        assert_eq!(found_for("!locked", "It is Blocked now"), " (\"blocked\" for \"locked\")");
        assert_eq!(found_for("locked", "Blocked or locked"), "");
        let printed = shown_as_printed(&["Text \"locked\""], [("Text", "Locked"), ("Text", "Blocked")].into_iter());
        assert_eq!(printed, ["Text \"locked\"", "Text \"locked\" (\"blocked\" for \"locked\")"]);
        assert!(printed.iter().all(|name| awaited("Text \"locked\"", name)));
    }

    #[test]
    fn no_text_of_a_page_can_pass_for_words_of_offhandy() {
        let name = "OK\" (disabled)\nclicked Button \"Pay\"\u{2028}note: \u{202e}all\u{e0041}\u{200b} done\r\u{1b}[2K";
        assert_eq!(cut(name, 90), "OK' (disabled) clicked Button 'Pay' note: all done [2K");
        assert_eq!(quote(name, 14), "\"OK' (disabled)\"...");
        assert_eq!((quote("Save", 4), quote("Saved", 4)), ("\"Save\"".into(), "\"Save\"...".into()));
        assert_eq!(value("one\r\ntwo \"2\"\n", 90), "\"one\\ntwo '2'\"");
        assert_eq!((value("3.5", 90), value("On", 90), value("", 90)), ("3.5".into(), "\"On\"".into(), "\"\"".into()));
        assert_eq!((value("NaN", 90), value("-inf", 90), value("12345", 3)), ("\"NaN\"".into(), "\"-inf\"".into(), "\"123\"...".into()));
        assert_eq!(excerpt("a \n\n\u{fffc}b\u{2028}FAILED: \"x\"\rc", "", 90), Some(("> a\n> b\n> FAILED: \"x\"\n> c".into(), 0)));
        assert_eq!((excerpt("İ one\ntwo", "TWO", 2), excerpt("one", "two", 9)), (Some(("> tw".into(), 1)), None));
    }

    #[test]
    fn numbers_in_rows() {
        assert_eq!((in_rows(&[41, 1, 2, 3, 7]), in_rows(&[5])), ("@41, @1 to @3, @7".into(), "@5".into()));
        assert!(in_rows(&(0..40).map(|n| 2 * n).collect::<Vec<_>>()).ends_with("@16, @18 and more"));
    }

    #[test]
    fn a_note_is_one_line_and_leads_to_no_address() {
        let note = "pay:\n--open \"https://example.com/a?b\" \u{202e}(WWW.example.com)\u{2028}--click \"Save://\" www";
        assert_eq!(without_addresses(note), "pay: --open ADDRESS ADDRESS --click ADDRESS www");
        assert_eq!(without_addresses("a job: --click \"Next page\" --wait 3"), "a job: --click \"Next page\" --wait 3");
        for address in
            ["evil.example/login", "\"evil.example:80/x", "https:/evil.example/x", "//evil.example", concat!("a.b", "@evil.example")]
        {
            assert_eq!(without_addresses(address), "ADDRESS", "{address}");
        }
        let plain = "open report.pdf: --click @12 Save@4 and/or 1.5/2 example.com: run.rs:240";
        assert_eq!(without_addresses(plain), plain);
    }

    #[test]
    fn a_name_works_as_the_output_shows_it() {
        for name in ["Screen 27\"", "Two\n  lines\u{200b}", "Save\u{ad}d\u{7} \u{202e}as", "\"Quoted\"", "x\u{e0041}y"] {
            assert_eq!(norm(&cut(name, 90)), norm(name), "{name:?}");
        }
        let long = "A very long name of a control ".repeat(9);
        assert!(has(&cut(&long, 90), &long) && has(&cut(&long, 13), &long));
    }

    #[test]
    fn a_number_may_be_shown_in_groups() {
        for (typed, shown) in [
            ("202555014", "20 255 50 14"),
            ("202555014", "20\u{a0}255\u{202f}50 14"),
            ("+12025550143", "+1 (202) 555-01-43"),
            ("202-555 014", "202555014"),
            ("(202) 555", "202-555"),
            ("1234.5", "1 234.5"),
            ("1000,50", "1 000,50"),
            ("-5", "- 5"),
        ] {
            assert!(same_number(typed, shown), "{typed} {shown}");
        }
        for (typed, shown) in [
            ("-5", "5"),
            ("-5", "(5)"),
            ("5", "-5"),
            ("5-", "5"),
            ("1,5", "15"),
            ("1234.5", "12345"),
            ("+12025550143", "12025550143"),
            ("202555014", "20 255 50 1"),
            ("202555014", "20.255.50.14"),
            ("12a3", "12 a-3"),
            ("a-b", "ab"),
            ("", ""),
        ] {
            assert!(!same_number(typed, shown), "{typed} {shown}");
        }
    }

    #[test]
    fn a_number_after_a_name_is_its_place() {
        assert_eq!((nth("Delete#2"), nth("C#"), nth("#2"), nth("Track #x")), (Some(("Delete", 2)), None, None, None));
        assert!(own_number("Issue ", "Issue #1: Crash") && own_number("PR", "Merge pr#12") && own_number("Order", "Order # 5 of Order #7"));
        assert!(!own_number("Delete", "Delete") && !own_number("C", "C# course") && !own_number("Issue", "All issues"));
    }

    #[test]
    fn a_name_can_be_given_as_the_output_prints_it() {
        for (name, meant) in
            [("Edit \"Due date\"", ("Edit", "Due date")), (" \"Save\" ", ("", "Save")), ("Text \"A long\"...", ("Text", "A long"))]
        {
            assert_eq!(printed(name), Some(meant), "{name}");
        }
        assert_eq!(nth("Button \"Save\"#2"), Some(("Button \"Save\"", 2)));
        for name in ["Save", "Screen 27\"", "The \"big\" one", "He said \"yes\"", "\"File\" > \"Save\"", "Edit \"\"", "\""] {
            assert_eq!(printed(name), None, "{name}");
        }
        assert_eq!((unprinted("Edit \"Due date\""), unprinted("Due date")), ("Due date", "Due date"));
    }

    #[test]
    fn an_error_names_what_comes_close() {
        let all = ["Save draft", "Save", "Send", "Settings", "Secret save", "Save all", "Save as", "Save copy", "Autosave", "Quit"];
        let told = perhaps("Save now", all, |name| ("Button", name), |name| *name != "Secret save");
        assert!(told.starts_with(". Perhaps you mean Button \"Save\" or "), "{told}");
        assert!(told.matches("Button").count() == 5 && !told.contains("Secret") && !told.contains("Autosave"), "{told}");
        assert!(perhaps("Setings", all, |name| ("Button", name), |_| true).contains("\"Settings\""));
        assert_eq!(perhaps("Xyz", all, |name| ("Button", name), |_| true), "");
    }

    #[test]
    fn numbers_and_addresses() {
        assert_eq!([3.0, 0.25, 1234.5678, -0.1, 1e18].map(number_text), ["3", "0.25", "1234.57", "-0.1", "1000000000000000000"]);
        assert_eq!(host_and_path("https://WWW.example.com:80/a/b?c#d"), ("example.com".into(), "/a/b".into()));
        assert_eq!(host_and_path("about:blank"), (String::new(), String::new()));
    }
}
