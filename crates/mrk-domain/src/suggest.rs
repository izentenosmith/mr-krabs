//! The category past transactions suggest for a new one (FR-TX-12, DEC-529). Nothing is stored:
//! it is worked out again each time, so a correction counts at once.
//!
//! No type here has a `Debug`: they hold descriptions (DEC-504).

use std::collections::HashMap;

use crate::words::{description_key, words};

/// How many transactions a word must have been in to count.
const WORD_MIN: usize = 5;
/// The share of them, in percent, that must be in one category.
const WORD_PERCENT: usize = 90;
/// The share of a description's words, in percent, that must stand for the category (DEC-532):
/// one common word says little about a new shop.
const KNOWN_PERCENT: usize = 50;

/// What makes two descriptions the same text: their words without those that have a number, so
/// numbers, case, accents (ñ included) and the order of the words don't matter. Empty when none is left.
pub fn text_key(description: &str) -> String {
    let mut words = words(&description_key(description));
    words.retain(|w| !w.contains(char::is_numeric));
    words.join(" ")
}

/// A description as an ignored suggestion shows it: without its numbers, but with every word
/// its key compares.
pub fn text_without_numbers(description: &str) -> String {
    let is_shown = |w: &&str| !w.contains(char::is_numeric) || !text_key(w).is_empty();
    let words: Vec<&str> = description.split_whitespace().filter(is_shown).collect();
    words.join(" ")
}

/// A past transaction.
#[derive(Clone, Copy)]
pub struct Past<'a> {
    pub description: &'a str,
    pub category_id: &'a str,
    pub is_money_in: bool,
    /// Its account is shared in full with the household.
    pub is_fully_shared: bool,
}

/// What past transactions teach. Money in and money out learn apart, and so does what the
/// household may see: a fully shared account learns from fully shared ones only.
#[derive(Default)]
pub struct Learned {
    everything: [Lessons; 2],
    fully_shared: [Lessons; 2],
}

#[derive(Default)]
struct Lessons {
    /// The categories of the last one and the one before it, by text.
    texts: HashMap<String, (String, Option<String>)>,
    /// How many transactions had each word, by category.
    words: HashMap<String, HashMap<String, usize>>,
}

impl Learned {
    /// From the past transactions, the last one first.
    pub fn new<'a>(newest_first: impl IntoIterator<Item = Past<'a>>) -> Self {
        let mut learned = Self::default();
        for past in newest_first {
            let key = text_key(past.description);
            if key.is_empty() {
                continue;
            }
            let side = usize::from(past.is_money_in);
            learned.everything[side].add(&key, past.category_id);
            if past.is_fully_shared {
                learned.fully_shared[side].add(&key, past.category_id);
            }
        }
        learned
    }

    /// The category for a new transaction on an account that is, or isn't, fully shared.
    pub fn suggest(
        &self,
        description: &str,
        is_money_in: bool,
        is_fully_shared: bool,
    ) -> Option<&str> {
        let lessons = if is_fully_shared {
            &self.fully_shared
        } else {
            &self.everything
        };
        lessons[usize::from(is_money_in)].suggest(&text_key(description))
    }
}

impl Lessons {
    fn add(&mut self, key: &str, category_id: &str) {
        self.texts
            .entry(key.to_owned())
            .and_modify(|(_, before)| {
                before.get_or_insert_with(|| category_id.to_owned());
            })
            .or_insert_with(|| (category_id.to_owned(), None));
        for word in key.split(' ') {
            *self
                .words
                .entry(word.to_owned())
                .or_default()
                .entry(category_id.to_owned())
                .or_default() += 1;
        }
    }

    /// The last two with the same text decide; with fewer than two, its words.
    fn suggest(&self, key: &str) -> Option<&str> {
        if let Some((last, Some(before))) = self.texts.get(key) {
            return (last == before).then_some(last);
        }
        let words = key.split(' ').count();
        let known: Vec<&str> = key.split(' ').filter_map(|w| self.category_of(w)).collect();
        let first = *known.first()?;
        let is_enough = known.len() * 100 >= words * KNOWN_PERCENT;
        (is_enough && known.iter().all(|c| *c == first)).then_some(first)
    }

    /// The category a word stands for; `None` when it says too little to count.
    fn category_of(&self, word: &str) -> Option<&str> {
        let categories = self.words.get(word)?;
        let total: usize = categories.values().sum();
        categories
            .iter()
            .find(|(_, n)| total >= WORD_MIN && **n * 100 >= total * WORD_PERCENT)
            .map(|(category, _)| category.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_ignores_numbers_case_accents_and_order() {
        assert_eq!(text_key("FARMACIA Súr 0123 T7X"), "farmacia sur");
        assert_eq!(text_key("sur, farmacia"), "farmacia sur");
        assert_eq!(text_key("12 T7X a"), "");
    }

    #[test]
    fn the_shown_text_has_every_word_the_key_compares() {
        assert_eq!(
            text_without_numbers(" ARRIENDO  Marzo 12/03 depto T7X 9-SUR"),
            "ARRIENDO Marzo depto 9-SUR"
        );
    }

    /// Many files write N for Ñ (DEC-532).
    #[test]
    fn the_key_takes_enye_as_n_however_it_is_written() {
        for text in ["COMPAÑIA ÑANDU", "COMPAN\u{303}IA NANDU", "nandu compañía"] {
            assert_eq!(text_key(text), "compania nandu", "{text}");
        }
    }

    /// DEC-532: at least half of the words must stand for the category.
    #[test]
    fn one_common_word_is_not_enough_for_a_long_text() {
        let texts: Vec<String> = ('a'..='f')
            .map(|c| format!("COMPRA LIDER local{c}"))
            .collect();
        let learned = Learned::new(texts.iter().map(|description| Past {
            description,
            category_id: "food",
            is_money_in: false,
            is_fully_shared: true,
        }));
        for (text, expected) in [
            ("COMPRA FARMACIA NUEVA", None),
            ("LIDER PROVIDENCIA", Some("food")),
            ("LIDER PROVIDENCIA NUEVO", None),
            ("COMPRA LIDER PROVIDENCIA", Some("food")),
            ("COMPRA LIDER PROVIDENCIA NUEVO", Some("food")),
            ("COMPRA LIDER PROVIDENCIA NUEVO LOCAL", None),
            // Numbers and words of one or two letters are not compared, so they don't count.
            ("LIDER PROVIDENCIA 123 DE LA", Some("food")),
        ] {
            assert_eq!(learned.suggest(text, false, true), expected, "{text}");
        }
    }

    #[test]
    fn texts_without_words_teach_nothing_and_get_nothing() {
        let past = Past {
            description: "123",
            category_id: "c",
            is_money_in: false,
            is_fully_shared: true,
        };
        let learned = Learned::new([past; 9]);
        assert_eq!(learned.suggest("456", false, true), None);
    }
}
