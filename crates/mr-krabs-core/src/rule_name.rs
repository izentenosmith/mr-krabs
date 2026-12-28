//! The name of a rule saved without one, from its first condition (DEC-528), or from all its
//! "contiene" ones when that is what the first is (DEC-538). The texts are the
//! copy table's in `reglas.md`.

use mrk_domain::recurring::Date;

use crate::api::{Locale, RuleConditionDto, RuleTextOp};

const MONTHS_ES: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
];
const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// At most `max` characters, the last one "…" when it was cut.
pub(crate) fn rule_name(
    first: &RuleConditionDto,
    rest: &[RuleConditionDto],
    language: Locale,
    max: usize,
    account_name: impl Fn(&str) -> String,
) -> String {
    let es = language == Locale::EsCl;
    let quoted = |text: &str| {
        if es {
            format!("«{text}»")
        } else {
            format!("“{text}”")
        }
    };
    let name = match first {
        RuleConditionDto::Description { op, text } => {
            let more = rest.iter().filter_map(|c| match (op, c) {
                (
                    RuleTextOp::Contains,
                    RuleConditionDto::Description {
                        op: RuleTextOp::Contains,
                        text,
                    },
                ) => Some(quoted(text.trim())),
                _ => None,
            });
            let mut more: Vec<String> = more.collect();
            let last = more.pop();
            let mut texts = [vec![quoted(text.trim())], more].concat().join(", ");
            if let Some(last) = last {
                texts = format!("{texts} {} {last}", if es { "y" } else { "and" });
            }
            let op = match (op, es) {
                (RuleTextOp::Contains, true) => "Contiene",
                (RuleTextOp::Contains, false) => "Contains",
                (RuleTextOp::StartsWith, true) => "Empieza con",
                (RuleTextOp::StartsWith, false) => "Starts with",
                (RuleTextOp::Is, true) => "Es",
                (RuleTextOp::Is, false) => "Is",
                (RuleTextOp::Matches, true) => "Coincide con",
                (RuleTextOp::Matches, false) => "Matches",
            };
            format!("{op} {texts}")
        }
        RuleConditionDto::DescriptionOneOf { texts } => {
            let texts: Vec<String> = texts.iter().map(|t| quoted(t)).collect();
            let label = if es { "Es una de" } else { "Is one of" };
            format!("{label} {}", texts.join(", "))
        }
        RuleConditionDto::Amount { from, to } => {
            let label = if es { "Monto" } else { "Amount" };
            match (from == to, es) {
                (true, _) => format!("{label} {}", from.display),
                (false, true) => format!("{label} de {} a {}", from.display, to.display),
                (false, false) => format!("{label} from {} to {}", from.display, to.display),
            }
        }
        RuleConditionDto::Account { account_id } => {
            let label = if es { "Cuenta" } else { "Account" };
            format!("{label} {}", account_name(account_id))
        }
        RuleConditionDto::AccountOneOf { account_ids } => {
            let names: Vec<String> = account_ids.iter().map(|id| account_name(id)).collect();
            let label = if es {
                "Cuenta es una de"
            } else {
                "Account is one of"
            };
            format!("{label} {}", names.join(", "))
        }
        RuleConditionDto::Date { from, to } => {
            let label = if es { "Fecha" } else { "Date" };
            let (a, b) = (day(from, es), day(to, es));
            match (from == to, es) {
                (true, _) => format!("{label} {a}"),
                (false, true) => format!("{label} del {a} al {b}"),
                (false, false) => format!("{label} from {a} to {b}"),
            }
        }
    };
    if name.chars().count() <= max {
        return name;
    }
    name.chars().take(max - 1).chain(['…']).collect()
}

/// A short day with its year, as the app writes it: "12 nov 2026", "Nov 12, 2026".
fn day(text: &str, es: bool) -> String {
    let Ok(date) = text.parse::<Date>() else {
        return text.to_owned();
    };
    let months = if es { MONTHS_ES } else { MONTHS_EN };
    let month = usize::try_from(date.month())
        .ok()
        .and_then(|m| months.get(m.checked_sub(1)?))
        .copied()
        .unwrap_or_default();
    if es {
        format!("{} {month} {}", date.day(), date.year())
    } else {
        format!("{month} {}, {}", date.day(), date.year())
    }
}
