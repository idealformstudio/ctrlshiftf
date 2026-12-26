//! Find in the file on screen (Ctrl+F): the text looked for, and the match
//! the cursor is on.

use regex::{Regex, RegexBuilder};

#[derive(Default)]
pub struct Find {
    pub text: String,
    /// The field has the keyboard; the matches are marked while it does.
    pub active: bool,
    /// The match the cursor is on: (line, byte in it).
    pub at: (usize, usize),
    /// Which match that is, and of how many: "3 of 12".
    pub count: (usize, usize),
}

impl Find {
    pub fn start(line: usize) -> Self {
        Find { active: true, at: (line, 0), ..Find::default() }
    }

    /// The text as typed; a capital in it makes the case matter.
    pub fn regex(&self) -> Option<Regex> {
        if !self.active || self.text.is_empty() {
            return None;
        }
        let any_case = !self.text.chars().any(char::is_uppercase);
        RegexBuilder::new(&regex::escape(&self.text)).case_insensitive(any_case).build().ok()
    }

    /// Move to a match in `lines`: the next with `by` 1, the one before
    /// with -1, round the ends; with 0 the first at or after where we are.
    pub fn go(&mut self, lines: &[String], by: isize) -> Option<(usize, usize)> {
        let all: Vec<(usize, usize)> = match self.regex() {
            Some(re) => {
                lines.iter().enumerate().flat_map(|(i, line)| re.find_iter(line).map(move |m| (i, m.start()))).collect()
            }
            None => vec![],
        };
        self.count = (0, all.len());
        if all.is_empty() {
            return None;
        }
        let here = all.partition_point(|&m| m < self.at);
        let on_one = all.get(here) == Some(&self.at);
        let i = match by {
            0 => here,
            1 => here + on_one as usize,
            _ => here + all.len() - 1,
        } % all.len();
        self.at = all[i];
        self.count.0 = i + 1;
        Some(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_matches_and_round_the_ends() {
        let lines = ["let a = Foo;", "foo(foo)", "bar"].map(String::from);
        let mut find = Find::start(1);
        assert_eq!(find.go(&lines, 0), None, "nothing typed yet");
        find.text = "foo".into();
        assert_eq!((find.go(&lines, 0), find.count), (Some((1, 0)), (2, 3)), "first from where we are");
        assert_eq!(find.go(&lines, 0), Some((1, 0)), "typing on stays on a match that still fits");
        assert_eq!(find.go(&lines, 1), Some((1, 4)));
        assert_eq!(find.go(&lines, 1), Some((0, 8)), "round to the top");
        assert_eq!(find.go(&lines, -1), Some((1, 4)), "and back round");
        find.text = "Foo".into();
        assert_eq!((find.go(&lines, 0), find.count), (Some((0, 8)), (1, 1)), "a capital: case matters");
    }
}
