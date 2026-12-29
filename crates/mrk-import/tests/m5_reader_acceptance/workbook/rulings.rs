//! The five rules of DEC-582, on workbooks written here. Every name and amount is invented.

use super::headings::{
    IN, NONE, NOT, OUT, SAVED, as_answers, asking, asks, keys, known, labels, list, list_of,
    proposals, read, read_exactly, wanted,
};
use super::*;
use pretty_assertions::assert_eq;

/// A name with an amount of its own from January to `last`, and nothing after.
fn own(name: &'static str, month: usize, last: usize) -> Line<'static> {
    match month <= last {
        true => line(name, &[(4, "5")]),
        false => heading(name),
    }
}

/// F149: whatever it has itself.
#[test]
fn workbook_ac07_a_name_that_says_a_part_is_a_heading_whatever_it_has_itself() {
    for last in [5, 6, 11, 12] {
        let sheets = year(|month| {
            let gastos = own("GASTOS", month, last);
            vec![heading("INGRESOS"), pay(), gastos, light(), water()]
        });
        assert_eq!(keys(&sheets), ["ingresos", "gastos"], "{last}");
        let wanted = [
            known("Sueldo inventado", SheetPart::Income),
            asks("GASTOS", Some(SheetPart::Expense)),
            known("Luz inventada", SheetPart::Expense),
            known("Agua imaginaria", SheetPart::Expense),
        ];
        let given = [("gastos", OUT)];
        assert_eq!(labels(&read(&sheets, &given)), wanted, "{last}");
    }
    let with = |name| {
        let row = line(name, &[(4, "5")]);
        all_year(&[heading("INGRESOS"), pay(), row, light()])
    };
    for name in ["AHORRO", "Ahorro", "GASTOS FIJOS", "OTROS GASTOS"] {
        let sheets = with(name);
        assert_eq!(keys(&sheets).len(), 2, "{name}");
        // With amounts all year it may be a row: nobody says what is under it.
        assert_eq!(proposals(&sheets)[1].1, None, "{name}");
    }
    // These say no part, or are written as any row.
    for name in ["COMIDA", "PLANTA", "Gastos comunes", "TOTAL GASTOS"] {
        assert_eq!(keys(&with(name))[0], "ingresos", "{name}");
        assert!(!keys(&with(name)).contains(&name.to_lowercase()), "{name}");
    }
}

/// Without amounts under it, it is one more row.
#[test]
fn workbook_ac07_a_name_that_says_a_part_with_nothing_under_it_is_a_row() {
    let ahorro = || line("Ahorro", &[(4, "5")]);
    let gastos = [heading("GASTOS"), light(), ahorro()];
    let income = [heading("INGRESOS"), pay()];
    for lines in [
        [&income[..], &gastos].concat(),
        [&gastos[..], &income].concat(),
        [&gastos[..], &[heading("Total")], &income].concat(),
    ] {
        let sheets = all_year(&lines);
        assert_eq!(keys(&sheets).len(), 2);
        let labels = labels(&read(&sheets, &[]));
        let row = known("Ahorro", SheetPart::Expense);
        assert!(labels.contains(&row), "{labels:?}");
    }
    // One month with something under it is enough.
    let mut sheets = all_year(&[&income[..], &gastos].concat());
    sheets[7].lines.push(water());
    assert_eq!(keys(&sheets), ["ingresos", "gastos", "ahorro"]);
}

/// Each can be told that it is none, and both together (as F157).
#[test]
fn workbook_ac44_names_with_amounts_that_say_a_part_can_be_no_headings() {
    let row = |name| line(name, &[(4, "5")]);
    let lines = [
        heading("INGRESOS"),
        pay(),
        row("Sueldos"),
        row("Ahorro"),
        light(),
    ];
    let sheets = all_year(&lines);
    let bytes = bytes(&sheets);
    // Only the second has anything under it.
    assert_eq!(keys(&sheets), ["ingresos", "ahorro"]);
    let first = as_answers(&[("ahorro", NOT)]);
    let listed = list_of(&bytes, YEAR, &first).headings;
    let listed: Vec<_> = listed.into_iter().map(|h| h.key).collect();
    assert_eq!(listed, ["ingresos", "sueldos", "ahorro"]);
    let both = [("ingresos", IN), ("sueldos", NOT), ("ahorro", NOT)];
    let list = list_of(&bytes, YEAR, &as_answers(&both));
    assert!(list.headings.iter().any(|h| h.key == "ahorro"));
    let read = read_exactly(&bytes, YEAR, &as_answers(&both));
    let labels = labels(&read.expect("a workbook").0);
    let rows = ["Sueldo inventado", "Sueldos", "Ahorro", "Luz inventada"];
    assert_eq!(labels, rows.map(|name| known(name, SheetPart::Income)));
}

/// F161: an unknown word can turn round what the first one says.
#[test]
fn workbook_ac42_a_name_with_an_unknown_word_starts_empty() {
    let start = |name| proposals(&all_year(&[heading(name), light()]))[0].1;
    for name in [
        "SUELDOS NANA",
        "GASTOS REEMBOLSADOS",
        "IMPUESTOS DEVUELTOS",
        "AHORRO RETIRADO",
        "GASTOS PARCELA",
        "OTROS GASTOS PARCELA",
        "GASTOS DE LA PARCELA",
        "INGRESOS POR ARRIENDO",
    ] {
        assert_eq!(start(name), None, "{name}");
    }
    for (name, part) in [
        ("GASTOS FIJOS", OUT),
        ("OTROS GASTOS FIJOS", OUT),
        ("GASTOS DE LA CASA", OUT),
        ("INGRESOS 2026", IN),
        ("AHORROS", SAVED),
    ] {
        assert_eq!(start(name), Some(part), "{name}");
    }
    // It is still a heading, with a total or amounts of its own.
    for second in [
        typed("GASTOS PARCELA", "900"),
        line("GASTOS PARCELA", &[(4, "5")]),
    ] {
        let sheets = all_year(&[heading("INGRESOS"), pay(), second, light()]);
        let empty = wanted(&[("ingresos", Some(IN)), ("gastos parcela", None)]);
        assert_eq!(proposals(&sheets), empty);
    }
}

/// A heading that nobody is asked about, since it has no amounts, still gives its total a sign.
#[test]
fn workbook_ac13_an_unknown_word_in_a_heading_without_amounts_keeps_the_totals() {
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("AHORRO IMAGINARIO"),
        typed("Viaje inventado", "300"),
    ];
    let read = read(&all_year(&lines), &[]);
    assert_eq!(read.sheet_totals[3].map(|t| t.minor), Some(700));
}

/// F162: what a remark says can be the opposite.
#[test]
fn workbook_ac07_a_heading_is_shown_with_its_remark() {
    let seen = |names: [&'static str; 2]| {
        let sheets = year(|month| vec![heading(names[usize::from(month > 6)]), light()]);
        let headings = list(&sheets).headings;
        assert_eq!(headings.len(), 1, "{names:?}");
        (headings[0].name.clone().unwrap(), headings[0].proposed)
    };
    let shown = |name: &str, proposed| (name.to_owned(), proposed);
    let same = ["TARJETA (cargos)"; 2];
    assert_eq!(seen(same), shown("TARJETA (cargos)", Some(OUT)));
    for names in [
        ["TARJETA (cargos)", "TARJETA (abonos)"],
        ["TARJETA (cargos)", "TARJETA"],
        ["TARJETA", "TARJETA (abonos)"],
        ["TARJETA (cargos) (uno)", "TARJETA (cargos) (dos)"],
    ] {
        assert_eq!(seen(names), shown(names[0], None), "{names:?}");
    }
    // Case, accents and an amount are no other remark.
    for names in [
        ["TARJETA (Crédito)", "TARJETA (CREDITO)"],
        ["TARJETA $ 100", "TARJETA $ 200"],
        ["TARJETA (cargos) $ 100", "TARJETA (cargos)"],
    ] {
        assert_eq!(seen(names), shown(names[0], Some(OUT)), "{names:?}");
    }
    // Of the months with something under it.
    let mut sheets = all_year(&[heading("TARJETA (cargos)"), light()]);
    sheets[1].lines = vec![heading("TARJETA (abonos)"), line("Luz inventada", &[])];
    let headings = list(&sheets).headings;
    assert_eq!(headings[0].name.as_deref(), Some("TARJETA (cargos)"));
    assert_eq!(headings[0].proposed, Some(OUT));
}

/// A year with this in March and `others` in the other months.
fn in_march(march: &[Line<'static>], others: &[Line<'static>]) -> Vec<Sheet<'static>> {
    year(|month| if month == 3 { march } else { others }.to_vec())
}

/// F177: March has no line that says GASTOS.
#[test]
fn workbook_ac47_rows_ask_in_a_month_without_a_heading_that_the_others_have() {
    let gift = || line("Regalo inventado", &[(7, "60")]);
    let others = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let sheets = in_march(&[heading("INGRESOS"), pay(), gift()], &others);
    assert_eq!(asking(&sheets, &[]), ["Regalo inventado"]);

    // Under both all year, only in March it isn't known which.
    let both = [
        heading("INGRESOS"),
        pay(),
        water(),
        heading("GASTOS"),
        light(),
        water(),
    ];
    let march = [heading("INGRESOS"), pay(), water()];
    let labels = labels(&read(&in_march(&march, &both), &[]));
    let wanted = [
        known("Sueldo inventado", SheetPart::Income),
        asks("Agua imaginaria", Some(SheetPart::Income)),
        known("Luz inventada", SheetPart::Expense),
        known("Agua imaginaria", SheetPart::Expense),
    ];
    assert_eq!(labels, wanted);

    // With all its headings nothing asks, even what is only there.
    let march = [&both[..], &[gift()]].concat();
    assert!(asking(&in_march(&march, &both), &[]).is_empty());
}

/// Only for a heading that most of the others have.
#[test]
fn workbook_ac47_a_heading_that_few_months_have_is_missing_in_none() {
    let gift = || line("Regalo inventado", &[(7, "60")]);
    let asked = |with: usize, used: usize| {
        let sheets = year(|month| match month {
            1 => vec![heading("INGRESOS"), pay(), gift()],
            _ if month > used => vec![heading("INGRESOS"), line("Sueldo inventado", &[])],
            _ if month <= with + 1 => {
                vec![heading("INGRESOS"), pay(), heading("GASTOS"), light()]
            }
            _ => vec![heading("INGRESOS"), pay()],
        });
        !asking(&sheets, &[]).is_empty()
    };
    assert_eq!([asked(5, 12), asked(6, 12)], [false, true]);
    // Of the months in use.
    assert_eq!([asked(2, 5), asked(3, 5)], [false, true]);
}

/// Rows without a name, and those that no heading has, as the rest.
#[test]
fn workbook_ac47_any_row_of_that_month_can_ask() {
    let nameless = || line("", &[(7, "60")]);
    let others = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let sheets = in_march(&[heading("INGRESOS"), pay(), nameless()], &others);
    assert_eq!(asking(&sheets, &[]), ["INGRESOS"]);

    let gift = line("Regalo inventado", &[(7, "60")]);
    let march = [heading("INGRESOS"), pay(), heading("Total"), gift];
    let sheets = in_march(&march, &others);
    assert_eq!(asking(&sheets, &[(NONE, IN)]), ["Regalo inventado"]);
}
