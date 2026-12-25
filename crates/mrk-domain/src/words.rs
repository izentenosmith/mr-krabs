//! The words two descriptions are compared by.

use std::collections::BTreeSet;

use crate::category::normalize_name;

/// The different words of a text, sorted: at least three characters and one letter each.
pub fn words(text: &str) -> Vec<String> {
    let text = normalize_name(text);
    let words: BTreeSet<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && w.chars().any(char::is_alphabetic))
        .collect();
    words.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_sorted_once_each_without_case_accents_or_short_ones() {
        assert_eq!(
            words("Súper LÍDER, de la  super-lider 12345 T7X"),
            ["lider", "super", "t7x"]
        );
        assert!(words("a 12 345 —").is_empty());
    }
}
