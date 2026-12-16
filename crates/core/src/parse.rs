//! Turns "taxes this week hard dread !" into task fields.
//!
//! Shortcuts are read from the end of the line, so ordinary words inside a title are left alone.
//! Unmistakable times ("at 3pm", "tomorrow", "in 2h") are also found mid-sentence, and a day and a
//! time that are apart are joined up ("tomorrow call mom at 3pm").
//!
//! When a phrase could easily be part of a title ("Die Hard", "John 3:16", "divide by 2") it stays
//! in the title: the preview makes a missed shortcut obvious, but a mangled title is easy to miss.

use crate::model::{Kind, When};
use crate::time::{self, Hours, Locale, Stamp, DAY, HOUR, MIN, MONTHS, WEEKDAYS};

const MAX_PHRASE: usize = 7;

/// Words that mean nothing alone at the end of a title ("work hard", "take it easy"). They count
/// next to another shortcut, or with a `~` in front.
const SOFT: [&str; 6] = ["easy", "hard", "medium", "keen", "willing", "excited"];
/// Capitalized, these are part of a name ("Power of Now").
const LOWERCASE_ONLY: [&str; 9] = ["now", "soon", "someday", "easy", "hard", "medium", "keen", "willing", "excited"];
/// "from 2pm to 3pm", "ratio to 16:10".
const RANGE_WORDS: [&str; 10] = ["from", "to", "till", "and", "or", "between", "than", "ratio", "score", "-"];
/// "Black Friday", "High Noon", "shop for Monday".
const NAME_WORDS: [&str; 14] = [
    "black", "good", "freaky", "cyber", "super", "ash", "palm", "fat", "bloody", "high", "easter", "for", "of", "about",
];
/// "divide by 2", "increase budget by 10".
const MATH_VERBS: [&str; 12] = [
    "increase", "decrease", "divide", "multiply", "raise", "reduce", "cut", "scale", "grow", "change", "lower", "improve",
];
/// "buy cable 10m", "swim 400m".
const METRE_VERBS: [&str; 10] = ["buy", "order", "get", "run", "swim", "sprint", "walk", "climb", "row", "measure"];
const REPEAT_UNITS: [&str; 11] =
    ["day", "week", "weekday", "weekend", "month", "year", "morning", "afternoon", "evening", "night", "hour"];

#[derive(Debug, Clone, Copy)]
pub struct Context {
    pub now: Stamp,
    pub hours: Hours,
    pub locale: Locale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub kind: Kind,
    pub when: When,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    pub title: String,
    pub timing: Option<Timing>,
    pub minutes: Option<u32>,
    pub difficulty: Option<u8>,
    pub motivation: Option<u8>,
    pub must: bool,
    pub why: String,
    /// "every monday": there are no recurring tasks, so nothing is guessed.
    pub repeats: bool,
}

#[derive(Debug, Clone, Copy)]
struct Day {
    day: i64,
    /// A bare weekday: "fri 2pm", said at 3pm on Friday, means next Friday.
    floating: bool,
    evening: bool,
}

#[derive(Debug, Clone, Copy)]
struct Clock {
    minutes: i64,
    /// No am/pm was given and the hour could mean either.
    ambiguous: bool,
    colon: bool,
}

/// A time phrase, with its parts so that a day and a clock found apart can be joined.
#[derive(Debug, Clone, Copy)]
struct Found {
    timing: Timing,
    kind: Option<Kind>,
    day: Option<Day>,
    clock: Option<Clock>,
}

impl Found {
    fn lacks_clock(&self) -> bool {
        self.day.is_some() && self.clock.is_none()
    }

    fn lacks_day(&self) -> bool {
        self.day.is_none() && self.clock.is_some()
    }

    fn join(self, other: Found, cx: &Context) -> Option<Timing> {
        let when = When::Exact(resolve(self.day.or(other.day), self.clock.or(other.clock)?, cx));
        Some(Timing { kind: self.kind.or(other.kind).unwrap_or(Kind::At), when })
    }
}

enum Take {
    /// `soft` signals don't count on their own.
    Yes { soft: bool },
    No,
    /// Looks like a shortcut but reads as title, so stop stripping here.
    Title,
}

#[derive(Default)]
struct Stripper {
    out: Parsed,
    found: Option<Found>,
    signals: usize,
    /// The lone soft word, and whether it came from the "because" part.
    soft: Option<(String, bool)>,
}

impl Stripper {
    fn strip(&mut self, words: &mut Vec<&str>, keep: usize, in_why: bool, cx: &Context) {
        'next: while words.len() > keep {
            // Longest phrase first, so "in 20 min" wins over "20 min".
            for start in words.len().saturating_sub(MAX_PHRASE).max(keep)..words.len() {
                match self.take(words, start, cx) {
                    Take::No => {}
                    Take::Title => break 'next,
                    Take::Yes { soft } => {
                        self.signals += 1;
                        if soft {
                            self.soft = Some((words[start].to_owned(), in_why));
                        }
                        words.truncate(start);
                        continue 'next;
                    }
                }
            }
            break;
        }
    }

    fn take(&mut self, words: &[&str], start: usize, cx: &Context) -> Take {
        let phrase = &words[start..];
        let lower = normalize(phrase);
        let w: Vec<&str> = lower.iter().map(String::as_str).collect();
        let out = &mut self.out;

        if out.timing.is_none()
            && let Some(found) = timing_phrase(&w, cx, false) {
                if reads_as_title(words, start, &w, &found) {
                    return Take::Title;
                }
                out.timing = Some(found.timing);
                self.found = Some(found);
                return Take::Yes { soft: false };
            }
        if out.minutes.is_none() {
            let amount = if let ["for", rest @ ..] = w.as_slice() { rest } else { w.as_slice() };
            if let Some(minutes) = duration(amount) {
                if reads_as_length(words[0], amount) {
                    return Take::Title;
                }
                out.minutes = Some(minutes);
                return Take::Yes { soft: false };
            }
        }

        let [word] = phrase else { return Take::No };
        if !out.must && word.chars().all(|c| c == '!') {
            out.must = true;
            return Take::Yes { soft: false };
        }
        let (word, marked) = word.strip_prefix('~').map_or((*word, false), |rest| (rest, true));
        let lower = word.to_ascii_lowercase();
        if !marked && LOWERCASE_ONLY.contains(&lower.as_str()) && word != lower {
            return Take::Title;
        }
        let soft = !marked && SOFT.contains(&lower.as_str());

        if out.difficulty.is_none() {
            out.difficulty = match lower.as_str() {
                "trivial" => Some(1),
                "easy" => Some(2),
                "medium" => Some(3),
                "hard" => Some(4),
                "brutal" => Some(5),
                _ => None,
            };
            if out.difficulty.is_some() {
                return Take::Yes { soft };
            }
        }
        if out.motivation.is_none() {
            out.motivation = match lower.as_str() {
                "dread" | "dreading" => Some(1),
                "meh" => Some(2),
                "willing" => Some(4),
                "keen" | "excited" => Some(5),
                _ => None,
            };
            if out.motivation.is_some() {
                return Take::Yes { soft };
            }
        }
        Take::No
    }
}

pub fn parse(input: &str, cx: &Context) -> Parsed {
    let input = input.trim();

    // "Quoted text" is always literal; shortcuts may follow it.
    let (literal, rest) = match input.strip_prefix('"').and_then(|s| s.split_once('"')) {
        Some((title, rest)) if !title.trim().is_empty() => (Some(title.trim()), rest),
        _ => (None, input),
    };
    let mut words: Vec<&str> = rest.split_whitespace().collect();

    if literal.is_none() && repeats(&words) {
        return Parsed { title: words.join(" "), repeats: true, ..Parsed::default() };
    }

    let keep = usize::from(literal.is_none());
    let mut stripper = Stripper::default();
    let because = words
        .iter()
        .position(|w| w.eq_ignore_ascii_case("because"))
        .filter(|i| *i >= keep && i + 1 < words.len());
    if let Some(i) = because {
        // Shortcuts after the reason still count: "... because it hurts tomorrow 2pm".
        stripper.strip(&mut words, i + 2, true, cx);
        stripper.out.why = words[i + 1..].join(" ");
        words.truncate(i);
    }
    stripper.strip(&mut words, keep, false, cx);

    let Stripper { mut out, found, signals, soft } = stripper;
    let mut lone_soft = None;
    if signals == 1
        && let Some((word, in_why)) = soft {
            out.difficulty = None;
            out.motivation = None;
            if in_why {
                out.why = format!("{} {word}", out.why);
            } else {
                lone_soft = Some(word);
            }
        }

    if literal.is_none() {
        let mut found = found;
        if found.is_none()
            && let Some((start, end, middle)) = find(&words, cx, unmistakable) {
                words.drain(start..end);
                out.timing = Some(middle.timing);
                found = Some(middle);
            }
        if let Some(first) = found {
            let other = if first.lacks_day() {
                find(&words, cx, |_, _, found| found.lacks_clock())
            } else if first.lacks_clock() {
                find(&words, cx, |_, w, found| found.lacks_day() && explicit_clock(w))
            } else {
                None
            };
            if let Some((start, end, other)) = other
                && let Some(timing) = first.join(other, cx) {
                    words.drain(start..end);
                    out.timing = Some(timing);
                }
        }
    }

    let title: Vec<&str> = literal.into_iter().chain(words).chain(lone_soft.as_deref()).collect();
    out.title = title.join(" ");
    out
}

/// The leftmost, longest acceptable time phrase, never the whole title.
fn find(words: &[&str], cx: &Context, wanted: impl Fn(usize, &[&str], &Found) -> bool) -> Option<(usize, usize, Found)> {
    let mut start = 0;
    while start < words.len() {
        let mut skip_to = start + 1;
        for end in (start + 1..=words.len().min(start + MAX_PHRASE)).rev() {
            if end - start == words.len() {
                continue;
            }
            let lower = normalize(&words[start..end]);
            let w: Vec<&str> = lower.iter().map(String::as_str).collect();
            let Some(found) = timing_phrase(&w, cx, false) else { continue };
            if reads_as_title(words, start, &w, &found) {
                skip_to = end;
                break;
            }
            if wanted(start, &w, &found) {
                return Some((start, end, found));
            }
        }
        start = skip_to;
    }
    None
}

fn unmistakable(start: usize, w: &[&str], _: &Found) -> bool {
    let named = w.iter().any(|t| matches!(*t, "tomorrow" | "tmr" | "tmrw"));
    let leading = start == 0 && matches!(w, ["today"] | ["tonight"]);
    explicit_clock(w) || named || leading || w[0] == "in"
}

fn explicit_clock(w: &[&str]) -> bool {
    w.iter().enumerate().any(|(i, t)| {
        let digit = t.starts_with(|c: char| c.is_ascii_digit());
        digit && (t.contains(':') || t.ends_with("am") || t.ends_with("pm") || matches!(w.get(i + 1), Some(&("am" | "pm"))))
    })
}

fn reads_as_title(words: &[&str], start: usize, w: &[&str], found: &Found) -> bool {
    let first = words[0].to_ascii_lowercase();
    let before = start.checked_sub(1).map(|i| words[i].to_ascii_lowercase()).unwrap_or_default();
    let head = w[0];
    let has_prep = matches!(head, "at" | "@" | "by" | "due" | "before" | "until" | "on");

    if let [word] = w {
        if LOWERCASE_ONLY.contains(word) && words[start].starts_with(|c: char| c.is_ascii_uppercase()) {
            return true;
        }
        if *word == "now" && matches!(before.as_str(), "of" | "for") {
            return true;
        }
    }
    if !has_prep {
        if found.clock.is_some() && RANGE_WORDS.contains(&before.as_str()) {
            return true;
        }
        let named = weekday_name(head, true).is_some() || head == "noon";
        if named && NAME_WORDS.contains(&before.as_str()) {
            return true;
        }
        // "John 3:16": people don't set alarms for sixteen past without saying "at".
        if found.day.is_none() && found.clock.is_some_and(|c| c.colon && c.ambiguous && c.minutes % 5 != 0) {
            return true;
        }
    }
    if let ["by", number] = w
        && number.parse::<u16>().is_ok() && MATH_VERBS.contains(&first.as_str()) {
            return true;
        }
    // "run 5k in 30 min"
    head == "in" && before.bytes().any(|b| b.is_ascii_digit())
}

/// "100m" is metres far more often than minutes.
fn reads_as_length(first_word: &str, amount: &[&str]) -> bool {
    let [word] = amount else { return false };
    let Some(number) = word.strip_suffix('m').and_then(|n| n.parse::<u32>().ok()) else { return false };
    number >= 100 || METRE_VERBS.contains(&first_word.to_ascii_lowercase().as_str())
}

fn repeats(words: &[&str]) -> bool {
    normalize(words).windows(2).any(|pair| {
        pair[0] == "every" && (REPEAT_UNITS.contains(&pair[1].as_str()) || weekday_name(&pair[1], true).is_some())
    })
}

fn normalize(words: &[&str]) -> Vec<String> {
    words
        .iter()
        .map(|w| w.trim_end_matches([',', '.', ';', '?', '!']).to_ascii_lowercase())
        .map(|w| if w.is_empty() { "-".to_owned() } else { w })
        .collect()
}

/// For fields where the whole text has to be a time, so nothing is ambiguous with a title.
pub fn parse_when(text: &str, cx: &Context) -> Option<Timing> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let lower = normalize(&words);
    let w: Vec<&str> = lower.iter().map(String::as_str).collect();
    timing_phrase(&w, cx, true).map(|found| found.timing)
}

pub fn parse_duration(text: &str) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    duration(&lower.split_whitespace().collect::<Vec<_>>())
}

/// A clock time as minutes after midnight, for settings.
pub fn parse_clock(text: &str) -> Option<i64> {
    bare_clock(text).map(|c| c.minutes % (24 * 60))
}

/// The end of the active hours: "9" to "5" means 5pm.
pub fn parse_closing(text: &str, start: i64) -> Option<i64> {
    let clock = bare_clock(text)?;
    let afternoon = clock.minutes + 12 * 60;
    let end = if clock.ambiguous && clock.minutes <= start && afternoon > start { afternoon } else { clock.minutes };
    Some(end % (24 * 60))
}

fn bare_clock(text: &str) -> Option<Clock> {
    let lower = text.trim().to_ascii_lowercase();
    clock(&lower.split_whitespace().collect::<Vec<_>>(), true)
}

/// `sure` means the text can't be a title, so looser forms are accepted.
fn timing_phrase(words: &[&str], cx: &Context, sure: bool) -> Option<Found> {
    let (prep, w) = match words {
        [p @ ("by" | "due" | "before" | "until"), rest @ ..] => {
            // "due at 5" and "due by 5" read the same as "due 5".
            let rest = match (*p, rest) {
                ("due", ["at" | "by" | "on", tail @ ..]) => tail,
                _ => rest,
            };
            (Some(Kind::By), rest)
        }
        ["at" | "@", rest @ ..] => (Some(Kind::At), rest),
        ["on", rest @ ..] => (None, rest),
        _ => (None, words),
    };
    if w.is_empty() {
        return None;
    }
    let has_prep = w.len() != words.len();
    // "turn oven on 5" is not five o'clock.
    let bare_number_ok = sure || (has_prep && words[0] != "on");
    let today = cx.hours.logical_day(cx.now);

    let plain = |kind, when| Some(Found { timing: Timing { kind, when }, kind: prep, day: None, clock: None });
    let on_day = |day: Day, when| {
        Some(Found { timing: Timing { kind: Kind::By, when }, kind: prep, day: Some(day), clock: None })
    };

    if prep != Some(Kind::At) {
        match w {
            ["now"] | ["right", "now"] | ["asap"] => return plain(Kind::By, When::Now(cx.now)),
            ["today" | "tonight"] | ["later", "today"] | ["eod"] | ["end", "of", "day"] => {
                let end = cx.hours.end_of(today);
                let end = if end > cx.now { end } else { cx.hours.end_of(today + 1) };
                let day = Day { day: today, floating: false, evening: w[0] == "tonight" };
                return on_day(day, When::Today(end));
            }
            ["tomorrow" | "tmr" | "tmrw"] => {
                let day = Day { day: today + 1, floating: false, evening: false };
                return on_day(day, When::Tomorrow(cx.hours.end_of(today + 1)));
            }
            ["this", "week"] | ["sometime", "this", "week"] | ["end", "of", "week"] | ["eow"] | ["this", "weekend"] => {
                let sunday = today + 6 - time::weekday(today);
                let end = cx.hours.end_of(sunday);
                let end = if end > cx.now { end } else { cx.hours.end_of(sunday + 7) };
                return plain(Kind::By, When::Week(end));
            }
            ["next", "week"] | ["sometime", "next", "week"] => {
                return plain(Kind::By, When::Week(cx.hours.end_of(today + 13 - time::weekday(today))));
            }
            ["soon"] if !has_prep => return plain(Kind::By, When::Soon),
            ["someday"] if !has_prep => return plain(Kind::By, When::Someday),
            ["whenever" | "eventually"] if !has_prep && sure => return plain(Kind::By, When::Someday),
            ["in", amount @ ..] if !has_prep => {
                let seconds = relative(amount, sure)?;
                let t = cx.now + seconds;
                // "in 3 days" is a date; "in 2 hours" is a moment.
                return if seconds >= DAY {
                    plain(Kind::By, When::Date(cx.hours.end_of(time::day_of(t))))
                } else {
                    plain(Kind::At, When::Exact(t - t.rem_euclid(MIN)))
                };
            }
            _ => {}
        }
    }

    if let Some(mut day) = date(w, has_prep || sure, cx) {
        if day.floating && cx.hours.end_of(day.day) <= cx.now {
            day.day += 7;
        }
        // An explicit past date is kept, so the preview can flag it.
        return on_day(day, When::Date(cx.hours.end_of(day.day)));
    }

    let exact = |day: Option<Day>, clock: Clock, linked: Option<Kind>| {
        // In "by friday at 5" the "by" decides.
        let kind = prep.or(linked);
        let timing = Timing { kind: kind.unwrap_or(Kind::At), when: When::Exact(resolve(day, clock, cx)) };
        Some(Found { timing, kind, day, clock: Some(clock) })
    };
    if let Some(c) = clock(w, bare_number_ok) {
        return exact(None, c, None);
    }
    for split in 1..w.len() {
        let (left, right) = w.split_at(split);

        // DATE [at|by] TIME
        let (linked, time_words) = match right {
            ["at" | "@", rest @ ..] => (Some(Kind::At), rest),
            ["by" | "before", rest @ ..] => (Some(Kind::By), rest),
            _ => (None, right),
        };
        if let (Some(day), Some(c)) = (date(left, true, cx), clock(time_words, linked.is_some())) {
            return exact(Some(day), c, linked);
        }

        // TIME [on] DATE
        let date_words = if let ["on", rest @ ..] = right { rest } else { right };
        if let (Some(c), Some(day)) = (clock(left, bare_number_ok), date(date_words, true, cx)) {
            return exact(Some(day), c, None);
        }
    }
    None
}

fn date(w: &[&str], confident: bool, cx: &Context) -> Option<Day> {
    let today = cx.hours.logical_day(cx.now);
    let fixed = |day| Some(Day { day, floating: false, evening: false });
    match w {
        ["today"] => fixed(today),
        ["tonight"] => Some(Day { day: today, floating: false, evening: true }),
        ["tomorrow" | "tmr" | "tmrw"] => fixed(today + 1),
        ["next", name] => fixed(today + 7 - time::weekday(today) + weekday_name(name, true)?),
        ["this", name] => fixed(today + (weekday_name(name, true)? - time::weekday(today)).rem_euclid(7)),
        [one] => match weekday_name(one, confident) {
            Some(target) => {
                let day = today + (target - time::weekday(today)).rem_euclid(7);
                Some(Day { day, floating: true, evening: false })
            }
            None => fixed(numeric_date(one, confident, cx)?),
        },
        [a, b] => {
            let (month, day) = month_name(a).zip(ordinal(b)).or_else(|| month_name(b).zip(ordinal(a)))?;
            fixed(upcoming(month, day, today)?)
        }
        [a, b, year] if year.len() == 4 => {
            let (month, day) = month_name(a).zip(ordinal(b)).or_else(|| month_name(b).zip(ordinal(a)))?;
            fixed(time::date(year.parse().ok()?, month, day)?)
        }
        _ => None,
    }
}

fn weekday_name(word: &str, confident: bool) -> Option<i64> {
    let index = WEEKDAYS.iter().position(|full| {
        word == *full
            || word == &full[..3]
            || matches!((word, *full), ("tues", "tuesday") | ("thur" | "thurs", "thursday"))
    })?;
    (confident || !matches!(word, "sat" | "sun")).then_some(index as i64)
}

fn month_name(word: &str) -> Option<i64> {
    let index = MONTHS
        .iter()
        .position(|full| word == *full || word == &full[..3] || (word == "sept" && *full == "september"))?;
    Some(index as i64 + 1)
}

fn ordinal(word: &str) -> Option<i64> {
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    matches!(&word[digits.len()..], "" | "st" | "nd" | "rd" | "th").then_some(())?;
    digits.parse().ok().filter(|day| (1..=31).contains(day))
}

fn upcoming(month: i64, day: i64, today: i64) -> Option<i64> {
    let year = time::civil_from_days(today).0;
    (year..year + 8).filter_map(|y| time::date(y, month, day)).find(|d| *d >= today)
}

fn numeric_date(word: &str, confident: bool, cx: &Context) -> Option<i64> {
    let sep = word.chars().find(|c| matches!(c, '/' | '-' | '.'))?;
    let parts: Vec<&str> = word.split(sep).collect();
    if parts.iter().any(|p| p.is_empty() || p.len() > 4 || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let n: Vec<i64> = parts.iter().filter_map(|p| p.parse().ok()).collect();
    match n.as_slice() {
        [y, m, d] if parts[0].len() == 4 => time::date(*y, *m, *d),
        [a, b, y] if sep == '/' || parts[2].len() == 4 => {
            let (month, day) = if cx.locale.day_first { (*b, *a) } else { (*a, *b) };
            time::date(if *y < 100 { 2000 + y } else { *y }, month, day)
        }
        // "1-2" and "1.5" aren't dates. Without "on" or "by", nor are "1/2", "7/11" or "24/7".
        [a, b] if sep == '/' => {
            let (month, day) = if cx.locale.day_first { (*b, *a) } else { (*a, *b) };
            (confident || (day > 12 && word != "24/7")).then_some(())?;
            upcoming(month, day, cx.hours.logical_day(cx.now))
        }
        _ => None,
    }
}

fn clock(w: &[&str], bare_ok: bool) -> Option<Clock> {
    let fixed = |minutes| Some(Clock { minutes, ambiguous: false, colon: false });
    let (body, suffix) = match w {
        ["noon"] => return fixed(12 * 60),
        // The end of the day named, not its start.
        ["midnight"] => return fixed(24 * 60),
        [number, s @ ("am" | "pm")] => (*number, Some(*s)),
        [one] => {
            if let Some(body) = one.strip_suffix("am") {
                (body, Some("am"))
            } else if let Some(body) = one.strip_suffix("pm") {
                (body, Some("pm"))
            } else {
                (*one, None)
            }
        }
        _ => return None,
    };
    let colon = body.contains(':');
    let (h, m) = body.split_once(':').unwrap_or((body, "00"));
    let digits = |s: &str| (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) || m.len() != 2 || (suffix.is_none() && !colon && !bare_ok) {
        return None;
    }
    let (hour, min): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    if min > 59 {
        return None;
    }
    match suffix {
        Some(s) if (1..=12).contains(&hour) => fixed((hour % 12 + if s == "pm" { 12 } else { 0 }) * 60 + min),
        None if hour < 24 => {
            Some(Clock { minutes: hour * 60 + min, ambiguous: (1..12).contains(&hour) && !h.starts_with('0'), colon })
        }
        _ => None,
    }
}

fn resolve(day: Option<Day>, clock: Clock, cx: &Context) -> Stamp {
    let ambiguous = clock.ambiguous && !(cx.locale.h24 && clock.colon);
    let mut minutes = clock.minutes;
    if clock.ambiguous && day.is_some_and(|d| d.evening) {
        // "tonight at 9" is 9pm, and "tonight at 1" is after midnight.
        minutes += if minutes < 5 * 60 { 24 * 60 } else { 12 * 60 };
    } else if ambiguous && minutes < 8 * 60 {
        minutes += 12 * 60; // "at 3" is 3pm.
    }
    match day {
        None => {
            let t = time::day_of(cx.now) * DAY + minutes * MIN;
            if t > cx.now {
                t
            } else if ambiguous && minutes < 12 * 60 && t + 12 * HOUR > cx.now {
                t + 12 * HOUR // "at 9", said at noon, is 9pm.
            } else {
                t + DAY
            }
        }
        Some(day) => {
            let t = day.day * DAY + minutes * MIN;
            if day.floating && t <= cx.now { t + 7 * DAY } else { t }
        }
    }
}

fn relative(w: &[&str], sure: bool) -> Option<i64> {
    let count = |n: &str, max: i64| n.parse::<i64>().ok().filter(|n| (1..=max).contains(n));
    match w {
        ["an" | "a", "hour"] => Some(HOUR),
        ["half", "an", "hour"] => Some(30 * MIN),
        // "learn Python in a week"
        ["a", "day"] if sure => Some(DAY),
        ["a", "week"] if sure => Some(7 * DAY),
        [n, "day" | "days"] => count(n, 999).map(|n| n * DAY),
        [n, "week" | "weeks"] => count(n, 99).map(|n| n * 7 * DAY),
        _ => duration(w).map(|minutes| i64::from(minutes) * MIN),
    }
}

fn duration(w: &[&str]) -> Option<u32> {
    let joined = match w {
        [one] => one.trim_start_matches('~').to_owned(),
        [n, unit @ ("m" | "min" | "mins" | "minute" | "minutes" | "h" | "hr" | "hrs" | "hour" | "hours")]
            if n.bytes().all(|b| b.is_ascii_digit() || b == b'.') =>
        {
            format!("{n}{unit}")
        }
        _ => return None,
    };
    let split = joined.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let amount: f64 = joined[..split].parse().ok()?;
    let unit = &joined[split..];
    let minutes = match unit {
        "m" | "min" | "mins" | "minute" | "minutes" => amount,
        "h" | "hr" | "hrs" | "hour" | "hours" => amount * 60.0,
        _ => {
            // 1h30 or 1h30m
            let tail = unit.strip_prefix('h')?;
            let tail = tail.strip_suffix('m').unwrap_or(tail);
            if !tail.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            amount * 60.0 + f64::from(tail.parse::<u16>().ok()?)
        }
    };
    (1.0..=6000.0).contains(&minutes).then(|| minutes.round() as u32)
}
