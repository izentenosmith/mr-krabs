//! The computer's name, fit to be shown in one line.

/// The longest one, in characters.
const MOST: usize = 40;

/// A computer's name with no control, direction or invisible characters, in one line of 40
/// characters at most. What is said and what is heard are cleaned the same way.
#[derive(Clone, PartialEq, Eq)]
pub struct ReadableName(String);

impl ReadableName {
    /// `None` when nothing is left after the cleaning.
    pub fn new(text: &str) -> Option<Self> {
        let is_shown = |c: &char| c.is_whitespace() || !(c.is_control() || is_invisible(*c));
        let shown: String = text.chars().filter(is_shown).collect();
        let words: Vec<&str> = shown.split_whitespace().collect();
        let short: String = words.join(" ").chars().take(MOST).collect();
        let short = short.trim_end();
        (!short.is_empty()).then(|| Self(short.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What Unicode formats with (Cf) or draws as nothing (Default_Ignorable), and the blank Braille
/// pattern.
fn is_invisible(c: char) -> bool {
    matches!(u32::from(c),
        0xAD | 0x34F | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2
        | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F
        | 0x202A..=0x202E | 0x2060..=0x206F | 0x2800 | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF
        | 0xFFA0 | 0xFFF0..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn a_name_is_one_short_line_and_cleaning_it_again_changes_nothing(text in any::<String>()) {
            if let Some(name) = ReadableName::new(&text) {
                let shown = name.as_str();
                prop_assert!((1..=MOST).contains(&shown.chars().count()));
                prop_assert!(!shown.contains("  ") && shown.trim() == shown);
                let is_odd = |c: char| c.is_control() || is_invisible(c);
                prop_assert!(!shown.contains(is_odd));
                prop_assert!(ReadableName::new(shown).as_ref() == Some(&name));
            }
        }
    }

    #[test]
    fn letters_of_any_language_stay() {
        for name in ["MacBook Air de Ñandú", "Åsa’s Mac", "安娜的 Mac", "حاسوب"] {
            assert_eq!(ReadableName::new(name).unwrap().as_str(), name);
        }
    }
}
