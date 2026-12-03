//! fzf-style matching, backed by `nucleo-matcher`.
//!
//! Supports space-separated terms, `'exact`, `^prefix`, `suffix$` and `!exclude`,
//! with smart case. Lists keep their own ordering; only the file picker ranks by score.

use std::cell::RefCell;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

pub struct Fuzzy(RefCell<Matcher>);

pub fn pattern(filter: &str) -> Pattern {
    Pattern::parse(filter, CaseMatching::Smart, Normalization::Smart)
}

impl Fuzzy {
    pub fn new() -> Self {
        Self(RefCell::new(Matcher::new(Config::DEFAULT.match_paths())))
    }

    /// How good the match is, or `None` if `text` doesn't match.
    pub fn score(&self, pattern: &Pattern, text: &str) -> Option<u32> {
        let mut chars = Vec::new();
        pattern.score(Utf32Str::new(text, &mut chars), &mut self.0.borrow_mut())
    }

    /// Sorted char positions to highlight, or `None` if `text` doesn't match.
    pub fn find(&self, pattern: &Pattern, text: &str) -> Option<Vec<usize>> {
        // Built by hand so that indices count chars rather than graphemes.
        let chars: Vec<char>;
        let haystack = if text.is_ascii() {
            Utf32Str::Ascii(text.as_bytes())
        } else {
            chars = text.chars().collect();
            Utf32Str::Unicode(&chars)
        };
        let mut indices = Vec::new();
        pattern.indices(haystack, &mut self.0.borrow_mut(), &mut indices)?;
        indices.sort_unstable();
        indices.dedup();
        Some(indices.into_iter().map(|i| i as usize).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(filter: &str, text: &str) -> Option<Vec<usize>> {
        Fuzzy::new().find(&pattern(filter), text)
    }

    #[test]
    fn matches_scattered_characters() {
        assert_eq!(find("rpj", "~/r/projj"), Some(vec![2, 4, 7]));
        assert_eq!(find("xyz", "~/r/projj"), None);
        assert_eq!(find("", "anything"), Some(vec![]));
    }

    #[test]
    fn needs_every_term_and_honours_fzf_syntax() {
        assert!(find("proj menyy", "~/r/projj").is_none());
        assert!(find("^~/r jj$", "~/r/projj").is_some());
        assert!(find("!projj", "~/r/projj").is_none());
        assert!(find("'rpj", "~/r/projj").is_none());
    }

    #[test]
    fn case_is_smart_and_indices_count_chars() {
        assert!(find("projj", "~/r/Projj").is_some());
        assert!(find("Projj", "~/r/projj").is_none());
        assert_eq!(find("x", "ää/x"), Some(vec![3]));
    }
}
