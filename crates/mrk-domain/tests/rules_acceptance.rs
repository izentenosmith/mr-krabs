//! Acceptance tests of the rules slice (REQ-509) that need no database, from
//! `.workflow/brief.md`. Criteria are named by number.

use mrk_domain::recurring::Date;
use mrk_domain::rules::{
    Condition, Movement, PatternError, Rule, RuleCategory, RuleSet, RuleStatus, TextOp,
    check_pattern, proposal_text,
};
use mrk_money::{Currency, Money};
use proptest::prelude::*;

fn date(s: &str) -> Date {
    s.parse().unwrap()
}

fn clp(minor: i64) -> Money {
    Money::new(minor, Currency::CLP.code)
}

fn paid<'a>(description: &'a str, minor: i64) -> Movement<'a> {
    Movement {
        description,
        amount: clp(minor),
        account_id: "checking",
        date: date("2026-12-10"),
    }
}

fn text(op: TextOp, text: &str) -> Condition {
    Condition::Text {
        op,
        text: text.into(),
    }
}

/// An active rule that gives the expense category `category`.
fn rule(id: &str, conditions: Vec<Condition>, category: &str) -> Rule {
    Rule {
        id: id.into(),
        is_active: true,
        conditions,
        category: Some(RuleCategory {
            id: category.into(),
            is_income: false,
        }),
        memo: None,
        status: None,
    }
}

fn holds(condition: Condition, movement: &Movement<'_>) -> bool {
    RuleSet::new(vec![rule("r", vec![condition], "health")])
        .decide(movement)
        .category
        .is_some()
}

#[test]
fn c03_the_first_match_decides_each_value_on_its_own() {
    let farmacia = || vec![text(TextOp::Contains, "farmacia")];
    let first = rule("first", farmacia(), "health");
    let mut second = rule("second", farmacia(), "other");
    second.memo = Some("receta".into());
    let mut third = rule("third", farmacia(), "third");
    third.memo = Some("otra".into());
    third.status = Some(RuleStatus::Pending);
    let mut off = rule("off", farmacia(), "off");
    off.is_active = false;

    let rules = RuleSet::new(vec![off, first, second, third]);
    let d = rules.decide(&paid("FARMACIA SUR 0123", -5_000));
    let category = d.category.map(|c| (c.rule_id, c.value));
    let memo = d.memo.map(|c| (c.rule_id, c.value));
    let status = d.status.map(|c| (c.rule_id, c.value));
    assert_eq!(category, Some(("first", "health")));
    assert_eq!(memo, Some(("second", "receta")));
    assert_eq!(status, Some(("third", RuleStatus::Pending)));

    let none = rules.decide(&paid("PANADERIA", -5_000));
    assert!(none.category.is_none() && none.memo.is_none() && none.status.is_none());
}

#[test]
fn c04_text_ignores_case_and_accents_except_in_an_expression() {
    let m = paid("Panadería  SAN JOSÉ 22", -1_000);
    for (op, value, expected) in [
        (TextOp::Contains, "san jose", true),
        (TextOp::Contains, "san pedro", false),
        (TextOp::StartsWith, "PANADERIA san", true),
        (TextOp::StartsWith, "san jose", false),
        (TextOp::Is, "panaderia san josé 22", true),
        (TextOp::Is, "panaderia san jose", false),
        (TextOp::Matches, r"JOSÉ \d+$", true),
        (TextOp::Matches, r"josé \d+$", false),
        (TextOp::Matches, r"JOSE \d+$", false),
        (TextOp::Matches, r"(?i)josé \d+$", true),
    ] {
        assert_eq!(holds(text(op, value), &m), expected, "{op:?} {value}");
    }
    let one_of =
        |values: &[&str]| Condition::TextOneOf(values.iter().map(|v| (*v).to_owned()).collect());
    assert!(holds(one_of(&["otra", "panaderia san jose 22"]), &m));
    assert!(!holds(one_of(&["otra", "panaderia"]), &m));

    // DEC-532: ñ is n in a description, on either side, but not in an expression.
    for (rule, description) in [
        ("compañía", "COMPANIA DE SEGUROS"),
        ("compania", "COMPAÑÍA DE SEGUROS"),
        ("compania", "COMPAN\u{303}IA DE SEGUROS"),
    ] {
        let m = paid(description, -1);
        for op in [TextOp::Contains, TextOp::StartsWith] {
            assert!(holds(text(op, rule), &m), "{op:?} {rule} {description}");
        }
        let whole = format!("{rule} de seguros");
        assert!(holds(text(TextOp::Is, &whole), &m), "{whole}");
        assert!(holds(one_of(&["otra", &whole]), &m), "{whole}");
    }
    let m = paid("COMPANIA", -1);
    assert!(!holds(text(TextOp::Matches, "COMPAÑIA"), &m));
}

#[test]
fn c05_every_condition_must_hold_and_ranges_include_both_ends() {
    let amount = |from, to| Condition::Amount {
        from: clp(from),
        to: clp(to),
    };
    for (minor, expected) in [
        (-4_999, false),
        (-5_000, true),
        (-20_000, true),
        (-20_001, false),
        (5_000, true),
    ] {
        let m = paid("X", minor);
        assert_eq!(holds(amount(5_000, 20_000), &m), expected, "{minor}");
    }
    let dollars = Movement {
        amount: Money::new(-10_000, Currency::USD.code),
        ..paid("X", 0)
    };
    assert!(!holds(amount(5_000, 20_000), &dollars));

    let days = || Condition::Date {
        from: date("2026-12-01"),
        to: date("2026-12-10"),
    };
    for (day, expected) in [
        ("2026-11-30", false),
        ("2026-12-01", true),
        ("2026-12-10", true),
        ("2026-12-11", false),
    ] {
        let m = Movement {
            date: date(day),
            ..paid("X", -1)
        };
        assert_eq!(holds(days(), &m), expected, "{day}");
    }

    let accounts = Condition::AccountOneOf(vec!["card".into(), "checking".into()]);
    assert!(holds(accounts, &paid("X", -1)));
    let accounts = Condition::AccountOneOf(vec!["card".into()]);
    assert!(!holds(accounts, &paid("X", -1)));

    let both = |last: Condition| {
        let r = rule("r", vec![text(TextOp::Is, "x"), days(), last], "health");
        RuleSet::new(vec![r])
            .decide(&paid("X", -5_000))
            .category
            .is_some()
    };
    assert!(both(amount(5_000, 5_000)));
    assert!(!both(amount(5_001, 6_000)));
    // Nothing to compare is not "everything matches".
    let empty = RuleSet::new(vec![rule("r", vec![], "health")]);
    assert!(empty.decide(&paid("X", -1)).category.is_none());
}

#[test]
fn c06_an_income_category_does_not_match_money_going_out() {
    let mut salary = rule("r", vec![text(TextOp::Contains, "pago")], "salary");
    salary.category = Some(RuleCategory {
        id: "salary".into(),
        is_income: true,
    });
    salary.memo = Some("sueldo".into());
    salary.status = Some(RuleStatus::Cleared);
    let rules = RuleSet::new(vec![salary]);
    let out = rules.decide(&paid("PAGO", -1_000));
    assert!(out.category.is_none() && out.memo.is_none() && out.status.is_none());
    let coming_in = rules.decide(&paid("PAGO", 1_000));
    assert!(coming_in.category.is_some_and(|c| c.value == "salary"));
    assert!(coming_in.memo.is_some() && coming_in.status.is_some());

    // An expense category fits money coming in: a refund.
    let expense = text(TextOp::Contains, "farmacia");
    assert!(holds(expense, &paid("DEVOLUCION FARMACIA", 1_000)));
}

#[test]
fn c17_the_proposed_text_has_no_numbers_and_finds_its_own_description() {
    for (description, expected) in [
        ("FARMACIA SUR 0123", "FARMACIA SUR"),
        ("COMPRA 1234 FARMACIA SUR 12/10/2026", "FARMACIA SUR"),
        ("  Panadería   San José - 22", "Panadería   San José"),
        ("LUZ", "LUZ"),
        ("AB12 X9", "AB12 X9"),
    ] {
        assert_eq!(proposal_text(description), expected);
    }
}

#[test]
fn c40_an_expression_that_is_invalid_long_or_too_large_is_refused() {
    assert_eq!(check_pattern(r"^FARMACIA \w+ \d{4}$"), Ok(()));
    assert_eq!(check_pattern("(secreto"), Err(PatternError::Invalid));
    assert_eq!(check_pattern(&"a".repeat(200)), Ok(()));
    assert_eq!(check_pattern(&"a".repeat(201)), Err(PatternError::TooLong));
    assert_eq!(
        check_pattern(r"((\w{50}){50}){50}"),
        Err(PatternError::TooLarge)
    );
    let shown = PatternError::Invalid.to_string();
    assert!(!shown.contains("secreto"));
    // One that got in some other way matches nothing and breaks nothing.
    assert!(!holds(
        text(TextOp::Matches, "(secreto"),
        &paid("(secreto", -1)
    ));
}

proptest! {
    #[test]
    fn c17_a_contains_rule_with_the_proposed_text_always_matches(
        description in "[A-Za-zÁáÑñ0-9 .,/*\u{301}\u{303}-]{1,60}"
    ) {
        prop_assume!(description.chars().any(char::is_alphanumeric));
        let proposed = proposal_text(&description);
        prop_assert!(!proposed.is_empty());
        prop_assert!(holds(text(TextOp::Contains, &proposed), &paid(&description, -1)));
    }

    #[test]
    fn c05_an_amount_range_never_looks_at_the_sign(minor in 0i64..100_000, from in 0i64..100_000, width in 0i64..50_000) {
        let range = || Condition::Amount { from: clp(from), to: clp(from + width) };
        let expected = (from..=from + width).contains(&minor);
        prop_assert_eq!(holds(range(), &paid("X", minor)), expected);
        prop_assert_eq!(holds(range(), &paid("X", -minor)), expected);
    }
}

#[test]
fn c17_the_proposed_text_leaves_out_months_and_lone_letters() {
    for (description, proposed) in [
        ("ENEL 12 DICIEMBRE 2026", "ENEL"),
        ("PAC ENEL DICIEMBRE 2026", "PAC ENEL"),
        ("ENEL 12 DE DIC", "ENEL"),
        ("ENEL 12 DE MAYO DE 2026", "ENEL"),
        ("CUOTA 5 de Mayo", "CUOTA"),
        ("ARRIENDO MAYO DEL 2026", "ARRIENDO"),
        ("ENEL 12 DIC", "ENEL"),
        ("GYM DEC 2026", "GYM"),
        // Neither more spaces nor a lone dash come between.
        ("GYM 12  DICIEMBRE", "GYM"),
        ("ENEL DICIEMBRE   2026", "ENEL"),
        ("ENEL 12 - DICIEMBRE - 2026", "ENEL"),
        ("ENEL  DICIEMBRE 12/2026", "ENEL"),
        // A month is one only beside a day or a year: it can be a name, or an ordinary word.
        ("TRANSFERENCIA 12345678 JULIO PEREZ", "JULIO PEREZ"),
        ("COMPRA 1234 ABRIL MODA", "ABRIL MODA"),
        ("TRANSFERENCIA 12345678-9 JULIO", "JULIO"),
        ("TRANSFERENCIA A JULIO PEREZ", "TRANSFERENCIA A JULIO PEREZ"),
        ("PANADERIA ABRIL", "PANADERIA ABRIL"),
        ("Pago tarjeta, septiembre", "Pago tarjeta, septiembre"),
        // The longest by its characters, not by its bytes.
        ("ÑUÑOA 12 MERCADO", "MERCADO"),
        ("RESTAURANTE EL MAR", "RESTAURANTE EL MAR"),
        ("FERIA DE MAYO", "FERIA DE MAYO"),
        // The cut takes the tilde with it, and still finds the description (DEC-532).
        ("MACHIN\u{303} 12", "MACHIN"),
        // Nothing left is long enough to tell a movement from the others.
        ("T 4412 889", "T 4412 889"),
        ("DE 12 MAYO", "DE 12 MAYO"),
        ("DICIEMBRE", "DICIEMBRE"),
    ] {
        assert_eq!(proposal_text(description), proposed, "{description}");
    }
}

/// N-536: "COMPRA" alone would make a rule for every purchase.
#[test]
fn c17_the_proposed_text_is_never_only_words_of_the_bank() {
    for (description, proposed) in [
        ("COMPRA 1234 LIDER", "LIDER"),
        ("TRANSFERENCIA 12345678 JUAN PEREZ", "JUAN PEREZ"),
        ("Débito automático 123 VTR", "VTR"),
        ("PAGO CON TARJETA 1234 ENEL", "ENEL"),
        ("CARD PURCHASE 1234 IKEA", "IKEA"),
        ("COMPRA INTERNACIONAL 4412 NETFLIX", "NETFLIX"),
        ("TRASPASO A CUENTA CORRIENTE 1234 JUAN PEREZ", "JUAN PEREZ"),
        ("COMPRA/DÉBITO 1234 LIDER", "LIDER"),
        ("PAGO-TARJETA 1234 ENEL", "ENEL"),
        ("ABONO C.M.R. 1234 SUR", "ABONO C.M.R"),
        // Beside another word they stay.
        ("COMPRA LIDER 1234", "COMPRA LIDER"),
        ("COMPRAVENTA 1234 SUR", "COMPRAVENTA"),
        // Nothing else is left.
        ("COMPRA 7ELEVEN", "COMPRA 7ELEVEN"),
        ("TRANSFERENCIA A 12345678", "TRANSFERENCIA A 12345678"),
    ] {
        assert_eq!(proposal_text(description), proposed, "{description}");
    }
}

#[test]
fn c10_a_text_with_nothing_to_compare_matches_nothing() {
    for op in [TextOp::Contains, TextOp::StartsWith, TextOp::Is] {
        assert!(!holds(text(op, "\u{301}"), &paid("FARMACIA SUR", -1)));
    }
}
