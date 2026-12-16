#![allow(dead_code)]
use remindeer_core::{actions::{self, Draft}, model::*, parse::{self, Context, Timing}, time};

/// Monday 14 Dec 2026.
pub fn at(day: i64, hour: i64, min: i64) -> i64 {
    time::at(2026, 12, 14, hour, min) + day * time::DAY
}

pub fn cx(now: i64) -> Context {
    Context { now, hours: time::Hours::default(), locale: time::Locale::default() }
}

/// Adds a task exactly as typing it would.
pub fn add(state: &mut State, line: &str, now: i64) -> u64 {
    let p = parse::parse(line, &cx(now));
    actions::add(
        state,
        Draft {
            title: p.title,
            timing: p.timing.unwrap_or(Timing { kind: Kind::By, when: When::Soon }),
            minutes: p.minutes,
            difficulty: p.difficulty.unwrap_or(3),
            motivation: p.motivation.unwrap_or(3),
            must: p.must,
            why: p.why,
        },
        now,
    )
}

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}
