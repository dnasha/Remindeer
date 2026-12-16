//! Lines about time, shown in turn.
//!
//! All are public domain, and each was checked word for word against the edition named here:
//! - Seneca, "On the Shortness of Life", tr. Aubrey Stewart (Standard Ebooks)
//! - Marcus Aurelius, "Meditations", tr. George Long (classics.mit.edu)
//! - Thoreau, "Walden" (Project Gutenberg 205)
//! - Bennett, "How to Live on 24 Hours a Day" (Project Gutenberg 2274)
//! - Franklin, "The Way to Wealth" (Project Gutenberg 43855)
//! - Darwin, "Life and Letters", vol. 1 (Project Gutenberg 2087)
//! - Young, "Night Thoughts" (Project Gutenberg 33156)
//! - William James, "Letters", vol. 1 (Project Gutenberg 40307)
//! - Emerson, "Society and Solitude" (Project Gutenberg 69258)
//!
//! Many are excerpts from longer sentences, so first letters and end punctuation are adjusted.
//! Don't add one from a quotations site: many of the famous lines about time are misattributed.

#[derive(Debug, PartialEq, Eq)]
pub struct Quote {
    pub text: &'static str,
    pub author: &'static str,
    pub work: &'static str,
}

impl Quote {
    pub fn credit(&self) -> String {
        format!("{}, {}", self.author, self.work)
    }
}

macro_rules! source {
    ($name:ident, $author:literal, $work:literal) => {
        const fn $name(text: &'static str) -> Quote {
            Quote { text, author: $author, work: $work }
        }
    };
}

source!(seneca, "Seneca", "On the Shortness of Life");
source!(marcus, "Marcus Aurelius", "Meditations");
source!(thoreau, "Henry David Thoreau", "Walden");
source!(bennett, "Arnold Bennett", "How to Live on 24 Hours a Day");
source!(franklin, "Benjamin Franklin", "The Way to Wealth");
source!(darwin, "Charles Darwin", "Letters");
source!(young, "Edward Young", "Night Thoughts");
source!(james, "William James", "Letters");
source!(emerson, "Ralph Waldo Emerson", "Works and Days");

/// No author twice in a row.
pub const QUOTES: &[Quote] = &[
    seneca("We do not receive a short life, but we make it a short one, and we are not poor in days, but wasteful of them."),
    darwin("A man who dares to waste one hour of time has not discovered the value of life."),
    marcus("Do not act as if thou wert going to live ten thousand years. Death hangs over thee."),
    thoreau("As if you could kill time without injuring eternity."),
    bennett("We never shall have any more time. We have, and we have always had, all the time there is."),
    seneca("Postponement is the greatest waste of life."),
    young("Procrastination is the thief of time."),
    james("Nothing so fatiguing as the eternal hanging on of an uncompleted task."),
    franklin("Dost thou love life? Then do not squander time, for that is the stuff life is made of."),
    emerson("Write it on your heart that every day is the best day in the year."),
    marcus("Remember how long thou hast been putting off these things."),
    seneca("You fear everything, like mortals as you are, and yet you desire everything as if you were immortals."),
    thoreau("The cost of a thing is the amount of what I will call life which is required to be exchanged for it."),
    young("We take no note of time but from its loss."),
    franklin("Lost time is never found again; and what we call time enough, always proves little enough."),
    marcus("It will go and thou wilt go, and it will never return."),
    seneca("Such a man has not lived long, but has only been long alive."),
    bennett("The chief beauty about the constant supply of time is that you cannot waste it in advance."),
    thoreau("…and not, when I came to die, discover that I had not lived."),
    young("Resolves; and re-resolves; then dies the same."),
    seneca("You never notice how much of your time has already gone by."),
    emerson("One of the illusions is that the present hour is not the critical, decisive hour."),
    marcus("Or have I been made for this, to lie in the bed-clothes and keep myself warm?"),
    franklin("One to-day is worth two to-morrows."),
    seneca("There is no such obstacle to true living as waiting."),
    thoreau("To affect the quality of the day, that is the highest of arts."),
    marcus("Since it is possible that thou mayest depart from life this very moment, regulate every act and thought accordingly."),
    young("Be wise to-day; ’tis madness to defer."),
    seneca("It will give you no warning of how fast it flies: it will move silently on."),
    franklin("There will be sleeping enough in the grave."),
    thoreau("Why should we live with such hurry and waste of life?"),
    young("All men think all men mortal, but themselves."),
    marcus("Dost thou exist then to take thy pleasure, and not at all for action or exertion?"),
    seneca("That day which you devote to some man or to some thing is perhaps your last."),
    thoreau("Only that day dawns to which we are awake."),
];

/// Each is seen once before any comes round again.
pub fn nth(counter: u32) -> &'static Quote {
    &QUOTES[counter as usize % QUOTES.len()]
}

/// One for the whole day, for windows that stay open.
pub fn of_day(day: i64) -> &'static Quote {
    &QUOTES[day.rem_euclid(QUOTES.len() as i64) as usize]
}
