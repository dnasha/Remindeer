mod common;
use common::*;
use remindeer_core::{model::{Kind::*, When}, parse::*, time};

#[test]
fn spec_examples() {
    let cx = cx(at(0, 13, 0));
    let p = parse("dentist at tue 2pm", &cx);
    assert_eq!((p.title.as_str(), p.timing), ("dentist", Some(Timing { kind: At, when: When::Exact(at(1, 14, 0)) })));

    let p = parse("email sam now easy", &cx);
    assert_eq!((p.title.as_str(), p.difficulty), ("email sam", Some(2)));
    assert!(matches!(p.timing.unwrap().when, When::Now(_)));

    let p = parse("taxes this week hard dread !", &cx);
    assert_eq!((p.title.as_str(), p.difficulty, p.motivation, p.must), ("taxes", Some(4), Some(1), true));
    assert_eq!(p.timing.unwrap().when, When::Week(at(6, 22, 0)));

    let p = parse("call dentist tomorrow 2pm !! because my tooth hurts", &cx);
    assert_eq!((p.title.as_str(), p.why.as_str(), p.must), ("call dentist", "my tooth hurts", true));
    assert_eq!(p.timing.unwrap().when, When::Exact(at(1, 14, 0)));
}

#[test]
fn times_and_kinds() {
    let cx = cx(at(0, 13, 0));
    let exact = |d, h, m| When::Exact(at(d, h, m));
    let date = |d| When::Date(at(d, 22, 0));
    for (text, kind, when) in [
        ("5pm", At, exact(0, 17, 0)),
        ("by 5pm", By, exact(0, 17, 0)),
        ("due at 5", By, exact(0, 17, 0)),
        ("at 3", At, exact(0, 15, 0)),
        ("at 9", At, exact(0, 21, 0)),
        ("9am", At, exact(1, 9, 0)),
        ("14:30", At, exact(0, 14, 30)),
        ("2:30 pm", At, exact(0, 14, 30)),
        ("noon", At, exact(1, 12, 0)),
        ("by fri 5pm", By, exact(4, 17, 0)),
        ("fri by 5", By, exact(4, 17, 0)),
        ("3pm on friday", At, exact(4, 15, 0)),
        ("mon 9am", At, exact(7, 9, 0)),
        ("today at 4", At, exact(0, 16, 0)),
        ("dec 24 2pm", At, exact(10, 14, 0)),
        ("in 20 min", At, exact(0, 13, 20)),
        ("in an hour", At, exact(0, 14, 0)),
        ("in 1h30m", At, exact(0, 14, 30)),
        ("in 3 days", By, date(3)),
        ("friday", By, date(4)),
        ("sat", By, date(5)),
        ("next tue", By, date(8)),
        ("12/24", By, date(10)),
        ("2026-12-24", By, date(10)),
        ("24th dec", By, date(10)),
        ("today", By, When::Today(at(0, 22, 0))),
        ("tomorrow", By, When::Tomorrow(at(1, 22, 0))),
        ("next week", By, When::Week(at(13, 22, 0))),
        ("soon", By, When::Soon),
        ("someday", By, When::Someday),
    ] {
        assert_eq!(parse_when(text, &cx), Some(Timing { kind, when }), "{text}");
    }
}

#[test]
fn day_first_locales() {
    let mut cx = cx(at(0, 13, 0));
    cx.locale.day_first = true;
    assert_eq!(parse_when("24/12", &cx).unwrap().when, When::Date(at(10, 22, 0)));
}

#[test]
fn ordinary_titles_are_left_alone() {
    let cx = cx(at(0, 13, 0));
    for title in [
        "fix easy bake oven", "read the now playing article", "email the march report",
        "sit in the sun", "watch the today show", "buy 2 lamps", "step by step guide",
        "sign in to the portal", "plan 24/7 support", "read pages 1-2", "look at home loans",
        "split the bill 50/50", "wish Sam happy birthday!", "soon to be released film review",
        "organize hard drives", "café booking für zwei", "🦌 feed",
    ] {
        let p = parse(title, &cx);
        assert_eq!(p, Parsed { title: title.into(), ..Default::default() }, "{title}");
    }
}

#[test]
fn unmistakable_times_are_found_mid_sentence() {
    let cx = cx(at(0, 13, 0));
    for (line, title, when) in [
        ("call mom at 3pm about the party", "call mom about the party", at(0, 15, 0)),
        ("3pm meeting with Bob", "meeting with Bob", at(0, 15, 0)),
        ("meet Ana tomorrow at 10 for coffee", "meet Ana for coffee", at(1, 10, 0)),
        ("check oven in 20 minutes please", "check oven please", at(0, 13, 20)),
        ("tomorrow call mom", "call mom", at(1, 22, 0)),
    ] {
        let p = parse(line, &cx);
        assert_eq!((p.title.as_str(), p.timing.and_then(|t| t.when.due())), (title, Some(when)), "{line}");
    }
}

#[test]
fn quotes_keep_a_title_literal() {
    let p = parse("\"watch Tomorrow Never Dies\" 2h", &cx(at(0, 13, 0)));
    assert_eq!((p.title.as_str(), p.minutes, p.timing), ("watch Tomorrow Never Dies", Some(120), None));
}

#[test]
fn durations_and_clocks() {
    for (text, minutes) in [("20m", 20), ("2h", 120), ("1.5h", 90), ("1h30", 90), ("45 mins", 45), ("~10min", 10)] {
        assert_eq!(parse_duration(text), Some(minutes), "{text}");
    }
    for text in ["", "h", "0m", "5k", "-3m", "999999h"] {
        assert_eq!(parse_duration(text), None, "{text}");
    }
    assert_eq!(parse_clock("10pm"), Some(22 * 60));
    assert_eq!(parse_clock("9"), Some(9 * 60));
    assert_eq!(parse_clock("25:00"), None);
}

#[test]
fn fuzzy_windows_roll_over() {
    let when = |text, now| parse_when(text, &cx(now)).unwrap().when;
    assert_eq!(when("today", at(0, 23, 0)), When::Today(at(1, 22, 0)));
    assert_eq!(when("this week", at(6, 23, 0)), When::Week(at(13, 22, 0)));
    assert_eq!(when("this week", at(6, 10, 0)), When::Week(at(6, 22, 0)));
}

#[test]
fn night_owl_hours() {
    let hours = time::Hours { start: 9 * 60, end: 2 * 60 };
    let mut cx = cx(at(1, 1, 0));
    cx.hours = hours;
    assert!(hours.contains(cx.now) && !hours.contains(at(1, 3, 0)));
    assert_eq!(parse_when("today", &cx).unwrap().when, When::Today(at(1, 2, 0)));
}

#[test]
fn random_input_never_panics_or_loses_the_title() {
    let atoms = [
        "at", "by", "due", "on", "in", "next", "this", "week", "3", "31", "pm", "2pm", "13pm", "::", "12:60",
        "99999999999999999999", "2/30", "feb", "é", "🦌", "!", "\"", "because", "for", "1h", "h", "~", "-",
        "sun", "0", "2200", "today", "a", "hour", "days", "999", "١٢", "/", "1.2.3h", "１２pm", "1h99999",
    ];
    let mut rng = Rng(7);
    let cx = cx(at(0, 13, 0));
    for _ in 0..300_000 {
        let mut line = String::new();
        for _ in 0..=rng.below(9) {
            line += atoms[rng.below(atoms.len())];
            if rng.below(6) > 0 {
                line.push(' ');
            }
        }
        let p = parse(&line, &cx);
        assert!(line.trim().is_empty() || !p.title.is_empty(), "lost title: {line:?}");
        let _ = (parse_when(&line, &cx), parse_duration(&line), parse_clock(&line));
    }
}

#[test]
fn civil_dates_round_trip() {
    for day in -1000..90_000 {
        let (y, m, d) = time::civil_from_days(day);
        assert_eq!(time::days_from_civil(y, m, d), day);
    }
    assert_eq!(time::weekday(time::day_of(at(0, 0, 0))), 0);
}

#[test]
fn active_seconds_match_brute_force() {
    let mut rng = Rng(3);
    for (start, end) in [(540, 1320), (540, 120), (0, 1440), (600, 600)] {
        let hours = time::Hours { start, end };
        for _ in 0..500 {
            let from = at(0, 0, 0) + rng.below(3000) as i64 * 60;
            let to = from + rng.below(3000) as i64 * 60;
            let slow = (from..to).step_by(60).filter(|t| hours.contains(*t)).count() as i64 * 60;
            assert_eq!(hours.between(from, to), slow);
        }
    }
}

#[test]
fn a_day_and_a_time_found_apart_are_joined() {
    let cx = cx(at(0, 10, 0));
    for (line, when) in [
        ("tomorrow call mom at 3pm", at(1, 15, 0)),
        ("dinner tomorrow with Sam at 7pm", at(1, 19, 0)),
        ("friday dentist at 2pm", at(4, 14, 0)),
        ("tomorrow meet Ana at 10am for coffee", at(1, 10, 0)),
        ("today meet Bob at 3pm in cafe", at(0, 15, 0)),
    ] {
        assert_eq!(parse(line, &cx).timing.map(|t| t.when), Some(When::Exact(when)), "{line}");
    }
}

#[test]
fn by_beats_a_later_at() {
    let cx = cx(at(0, 10, 0));
    for line in ["report due friday at 5pm", "report by tomorrow at 9am"] {
        assert_eq!(parse(line, &cx).timing.map(|t| t.kind), Some(By), "{line}");
    }
}

#[test]
fn quotes_and_reasons_keep_what_follows_them() {
    let cx = cx(at(0, 10, 0));
    assert!(parse("\"War and Peace\" chapter 3 tomorrow", &cx).title.contains("chapter 3"));
    let p = parse("call dentist because tooth hurts tomorrow 2pm", &cx);
    assert_eq!(p.timing.map(|t| t.when), Some(When::Exact(at(1, 14, 0))));
    assert_eq!(p.why, "tooth hurts");
}

#[test]
fn clocks_mean_what_people_mean() {
    let when = |text, now| parse_when(text, &cx(now)).map(|t| t.when);
    assert_eq!(when("tonight at 9", at(0, 7, 0)), Some(When::Exact(at(0, 21, 0))));
    assert_eq!(when("by friday midnight", at(0, 10, 0)), Some(When::Exact(at(5, 0, 0))));
    let late_friday = at(4, 23, 0);
    assert!(when("friday", late_friday).and_then(When::due).unwrap() > late_friday);

    let mut h24 = cx(at(0, 0, 5));
    h24.locale.h24 = true;
    assert_eq!(parse_when("7:30", &h24).map(|t| t.when), Some(When::Exact(at(0, 7, 30))));

    assert_eq!(parse_closing("5", 9 * 60), Some(17 * 60));
    assert_eq!(parse_closing("2am", 9 * 60), Some(2 * 60));
}

#[test]
fn dotted_and_dashed_dates() {
    let mut cx = cx(at(0, 10, 0));
    cx.locale.day_first = true;
    for text in ["24.12.2026", "24-12-2026"] {
        assert_eq!(parse_when(text, &cx).map(|t| t.when), Some(When::Date(at(10, 22, 0))), "{text}");
    }
}

#[test]
fn titles_that_look_like_shortcuts() {
    let mut cx = cx(at(0, 10, 0));
    for title in [
        "buy vitamin D3", "upgrade to MacBook M4", "test drive BMW M3", "work hard", "study hard", "watch Die Hard",
        "take it easy", "read Power of Now", "watch Apocalypse Now", "study John 3:16", "set ratio to 16:10",
        "increase budget by 10", "divide by 2", "run 100m", "swim 400m", "buy ethernet cable 10m", "run 5k in 30 min",
        "learn Python in a week", "pick up milk 1/2", "go to 7/11", "watch Freaky Friday", "read about Black Friday",
        "watch High Noon", "shop for Monday", "standup every monday 9am", "plan trip whenever", "buy tomorrow's lunch",
        "turn oven on 5", "move meeting from 2pm to 3pm",
    ] {
        assert_eq!(parse(title, &cx).title, title);
    }
    cx.locale.day_first = true;
    assert_eq!(parse("plan support 24/7", &cx).title, "plan support 24/7");
}

#[test]
fn repeats_are_flagged_rather_than_guessed() {
    let p = parse("standup every monday 9am", &cx(at(0, 10, 0)));
    assert!(p.repeats && p.timing.is_none());
}
