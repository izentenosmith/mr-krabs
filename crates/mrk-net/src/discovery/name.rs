//! The computer's name, fit to be shown in one line.

/// The longest one, in characters.
const MOST: usize = 40;
/// Marks on one letter, such as accents. More would be drawn over the lines around.
const MOST_MARKS: usize = 4;

/// A computer's name with no control, direction or invisible characters, in one line of 40
/// characters at most, with no more than four marks on a letter. What is said and what is heard
/// are cleaned the same way.
#[derive(Clone, PartialEq, Eq)]
pub struct ReadableName(String);

impl ReadableName {
    /// `None` when nothing is left after the cleaning.
    pub fn new(text: &str) -> Option<Self> {
        let is_shown = |c: &char| c.is_whitespace() || !(c.is_control() || is_invisible(*c));
        let mut marks = MOST_MARKS; // On nothing, none fits.
        let has_room = |c: &char| {
            marks = match c {
                c if c.is_whitespace() => MOST_MARKS,
                c if is_mark(*c) => marks + 1,
                _ => 0,
            };
            marks <= MOST_MARKS
        };
        let shown: String = text.chars().filter(is_shown).filter(has_room).collect();
        let words: Vec<&str> = shown.split_whitespace().collect();
        let short: String = words.join(" ").chars().take(MOST).collect();
        let short = short.trim_end();
        (!short.is_empty()).then(|| Self(short.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether it is drawn on the character before it (Unicode's Grapheme_Extend). The standard library
/// tells only by escaping it, as it does with what can't be drawn; private characters, such as
/// Apple's logo, are neither.
fn is_mark(c: char) -> bool {
    let is_private = matches!(u32::from(c), 0xE000..=0xF8FF | 0xF0000..);
    !is_private && c.escape_debug().nth(1) == Some('u')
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
        fn a_name_is_one_short_line_and_cleaning_it_again_changes_nothing(
            text in prop_oneof![any::<String>(), "[ab \u{301}\u{20dd}\u{200b}\n]{0,60}"]
        ) {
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
        for name in [
            "MacBook Air de Ñandú",
            "\u{f8ff} Mac \"'\\",
            "Åsa’s Mac",
            "安娜的 Mac",
            "حاسوب",
        ] {
            assert_eq!(ReadableName::new(name).unwrap().as_str(), name);
        }
    }

    #[test]
    fn marks_do_not_pile_up_nor_stand_alone() {
        let named = |text: &str| ReadableName::new(text).map(|name| name.0);
        // A letter under 39 accents; signs that surround; and those of other scripts.
        for mark in ['\u{301}', '\u{20dd}', '\u{64b}', '\u{e49}'] {
            let marks = |n| mark.to_string().repeat(n);
            assert_eq!(
                named(&format!("a{}b", marks(39))),
                Some(format!("a{}b", marks(4)))
            );
            assert_eq!(named(&marks(5)), None);
            assert_eq!(
                named(&format!("{0}Mac {0} de {0}Ana", marks(2))).unwrap(),
                "Mac de Ana"
            );
        }
        // Four are enough for writing: a letter with its accents apart, Hebrew, Thai, Burmese.
        for name in [
            "Mac de N\u{303}andu\u{301}",
            "\u{5e9}\u{5c1}\u{5b8}\u{5bd}",
            "\u{e17}\u{e35}\u{e48}",
            "\u{100a}\u{103e}\u{102d}\u{102f}\u{1037}",
        ] {
            assert_eq!(named(name).unwrap(), name);
        }
    }
}
