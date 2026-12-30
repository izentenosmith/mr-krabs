//! The five rules of DEC-582, on workbooks written here. Every name and amount is invented.

use super::headings::{
    DEPENDS, Given, IN, NONE, NOT, OUT, SAVED, as_answers, asking, asks, keys, known, labels, list,
    list_of, proposals, read, read_exactly, wanted,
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
    let wanted = [
        known("Sueldo inventado", SheetPart::Income),
        known("Sueldos", SheetPart::Income),
        // It says the other direction (DEC-585).
        asks("Ahorro", Some(SheetPart::Income)),
        known("Luz inventada", SheetPart::Income),
    ];
    assert_eq!(labels, wanted);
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

/// Whether March's gift asks, in a year with these lines.
fn gift_asks(march: &[Line<'static>], others: &[Line<'static>], given: Given) {
    let labels = labels(&read(&in_march(march, others), given));
    let wanted = asks("Regalo inventado", Some(SheetPart::Income));
    assert!(labels.contains(&wanted), "{labels:?}");
}

fn gift() -> Line<'static> {
    line("Regalo inventado", &[(7, "60")])
}

/// F181: a line that only says a total again doesn't stand for the heading.
#[test]
fn workbook_ac47_a_summary_is_not_the_missing_heading() {
    let written = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let march = [heading("INGRESOS"), pay(), gift()];
    for summary in [
        vec![
            total("INGRESOS", "AG3*1", "1000"),
            total("GASTOS", "AG5*1", "20"),
            total("SALDO", "AG6-AG7", "980"),
        ],
        vec![typed("GASTOS", "20")],
    ] {
        let march = [&march[..], &summary].concat();
        let others = [&written[..], &summary].concat();
        gift_asks(&march, &others, &[("ingresos", IN), ("gastos", OUT)]);
    }
    // Without the heading it comes to nothing.
    let nothing = [&march[..], &[total("GASTOS", "AG9*1", "0")]].concat();
    gift_asks(&nothing, &written, &[("ingresos", IN), ("gastos", OUT)]);
    // Above the days it isn't one either.
    let above = |lines: &[Line<'static>]| {
        [&[heading("GASTOS"), days_line("", 31, false)][..], lines].concat()
    };
    let mut sheets = in_march(&above(&march), &above(&written));
    sheets[1..].iter_mut().for_each(|s| s.has_days = false);
    let asked = asking(&sheets, &[("gastos", OUT)]);
    assert_eq!(asked, ["Regalo inventado"]);
    // Its line with nothing under it does: that month had no expenses.
    let empty = [&march[..], &[heading("GASTOS")]].concat();
    assert!(asking(&in_march(&empty, &written), &[]).is_empty());
}

/// F182: a name that keeps its remarks is another one with others.
#[test]
fn workbook_ac47_a_name_with_other_remarks_is_in_no_other_month() {
    let to = |name| line(name, &[(8, "300")]);
    let others = [
        heading("INGRESOS"),
        pay(),
        to("Transferencia (uno)"),
        to("Transferencia (dos)"),
        heading("GASTOS"),
        light(),
    ];
    let march = [heading("INGRESOS"), pay(), to("Transferencia (tres)")];
    let sheets = in_march(&march, &others);
    assert_eq!(asking(&sheets, &[]), ["Transferencia (tres)"]);
    // One that loses them is the same name.
    let others = [
        heading("INGRESOS"),
        pay(),
        to("Transferencia (uno)"),
        heading("GASTOS"),
        light(),
    ];
    assert!(asking(&in_march(&march, &others), &[]).is_empty());
}

/// F183: a spare row says nothing of where the others' amounts are.
#[test]
fn workbook_ac47_a_spare_row_vouches_for_no_amount_without_a_name() {
    let nameless = |days: &[(u32, &'static str)]| line("", days);
    let march = [heading("INGRESOS"), pay(), nameless(&[(7, "60")])];
    let with = |spare| {
        let lines = [
            heading("INGRESOS"),
            pay(),
            spare,
            heading("GASTOS"),
            light(),
        ];
        asking(&in_march(&march, &lines), &[])
    };
    assert_eq!(with(nameless(&[])), ["INGRESOS"]);
    assert!(with(nameless(&[(9, "8")])).is_empty());
}

/// What the month's own lines and those of months without amounts say is no proof.
#[test]
fn workbook_ac47_only_the_months_in_use_say_where_a_name_is() {
    let unused = |month: usize, name: &'static str| {
        let row = |name| line(name, &[]);
        match month {
            1 => vec![heading("INGRESOS"), pay(), gift(), light()],
            2..=5 => vec![heading("INGRESOS"), pay(), heading("GASTOS"), water()],
            _ => vec![
                heading("INGRESOS"),
                row("Sueldo inventado"),
                row(name),
                heading("GASTOS"),
                row("Sueldo inventado"),
            ],
        }
    };
    let sheets = year(|month| unused(month, "Regalo inventado"));
    assert_eq!(asking(&sheets, &[]), ["Regalo inventado", "Luz inventada"]);

    // A heading without amounts all year is missing in no month, nor are the rows of none.
    let others = [
        heading("INGRESOS"),
        pay(),
        heading("AHORRO"),
        heading("Total"),
        light(),
    ];
    let march = [heading("INGRESOS"), pay(), gift()];
    assert!(asking(&in_march(&march, &others), &[(NONE, OUT)]).is_empty());

    // What already asked still does.
    let written = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let march = [heading("INGRESOS"), pay().without_total(), gift()];
    let asked = asking(&in_march(&march, &written), &[]);
    assert_eq!(asked, ["Sueldo inventado", "Regalo inventado"]);
}

/// F184: calculated on its days all year, it is still what the rest is under.
#[test]
fn workbook_ac07_a_name_with_calculated_amounts_that_says_a_part_is_a_heading() {
    for formula in ["Resumen!B3", "B3*0.1"] {
        let gastos = || heading("GASTOS").with(9, Cell::Of(formula, "5"));
        let sheets = all_year(&[heading("INGRESOS"), pay(), gastos(), light()]);
        let empty = wanted(&[("ingresos", Some(IN)), ("gastos", None)]);
        assert_eq!(proposals(&sheets), empty, "{formula}");
        let labels = labels(&read(&sheets, &[("gastos", OUT)]));
        assert!(labels.contains(&known("Luz inventada", SheetPart::Expense)));
        assert!(labels.contains(&asks("GASTOS", Some(SheetPart::Expense))));
        // With nothing but a balance after it, it is a row.
        let after = line("Saldo inventado", &[(4, "9")]);
        let sheets = all_year(&[heading("INGRESOS"), pay(), gastos(), after]);
        assert_eq!(keys(&sheets), ["ingresos"], "{formula}");
    }
    // Nor does it matter that it is only a total.
    for name in ["Gastos fijos", "INGRESOS Y GASTOS"] {
        let sheets = all_year(&[heading("AHORRO"), pay(), typed(name, "500"), light()]);
        assert_eq!(keys(&sheets), ["ahorro", &name.to_lowercase()]);
        assert_eq!(proposals(&sheets)[1].1, None, "{name}");
    }
    // Its first word says one, although the rest says another.
    let both = line("INGRESOS Y GASTOS", &[(4, "5")]);
    let sheets = all_year(&[heading("AHORRO"), pay(), both, light()]);
    assert_eq!(keys(&sheets), ["ahorro", "ingresos y gastos"]);
    // Followed by a row that nobody used, it is one more.
    let spare = line("Luz inventada", &[]);
    let sheets = all_year(&[
        heading("GASTOS"),
        water(),
        line("Ahorro", &[(4, "5")]),
        spare,
    ]);
    assert_eq!(keys(&sheets), ["gastos"]);
}

/// F185: what the user said of its amounts stays when its rows go to another.
#[test]
fn workbook_ac44_an_answered_heading_stays_when_another_takes_its_rows() {
    let lines = [
        heading("INGRESOS"),
        pay(),
        line("AHORRO", &[(4, "5")]),
        heading("Varios"),
        light(),
    ];
    let bytes = bytes(&all_year(&lines));
    let mut answers = as_answers(&[("ahorro", SAVED), ("ingresos", IN)]);
    answers.insert("varios".into(), None);
    let listed = list_of(&bytes, YEAR, &answers).headings;
    let listed: Vec<_> = listed.into_iter().map(|h| h.key).collect();
    assert_eq!(listed, ["ingresos", "ahorro", "varios"]);
    answers.insert("varios".into(), Some(OUT));
    let read = read_exactly(&bytes, YEAR, &answers).expect("a workbook").0;
    let wanted = [
        known("Sueldo inventado", SheetPart::Income),
        asks("AHORRO", Some(SheetPart::Savings)),
        known("Luz inventada", SheetPart::Expense),
    ];
    assert_eq!(labels(&read), wanted);
}

/// F187: what is typed above the days is a summary's, and nothing is under it.
#[test]
fn workbook_ac45_typed_amounts_above_the_days_begin_no_section() {
    let own = |name| line(name, &[(4, "5")]);
    let summary = [own("INGRESOS"), own("GASTOS"), days_line("", 31, false)];
    let mut sheets = year(|month| {
        let rows = match month {
            12 => vec![pay(), gift(), light()],
            _ => vec![heading("INGRESOS"), pay(), heading("GASTOS"), light()],
        };
        [&summary[..], &rows].concat()
    });
    sheets[1..].iter_mut().for_each(|s| s.has_days = false);
    let list = list(&sheets).headings;
    let of_none: Vec<_> = list.iter().filter(|h| h.key == NONE).collect();
    assert!(of_none[0].amounts >= 3);
    let gastos = list.iter().find(|h| h.key == "gastos").unwrap();
    assert_eq!((gastos.proposed, gastos.months), (Some(OUT), 11));
}

/// F162: whatever month says something else, and wherever the word is.
#[test]
fn workbook_ac42_one_month_with_another_remark_is_enough() {
    let sheets = year(|month| {
        let name = match month {
            6 => "TARJETA (abonos)",
            _ => "TARJETA (cargos)",
        };
        vec![heading(name), light()]
    });
    assert_eq!(proposals(&sheets), wanted(&[("tarjeta", None)]));
    let sheets = all_year(&[heading("GASTOS OTROS"), light()]);
    assert_eq!(proposals(&sheets), wanted(&[("gastos otros", None)]));
}

/// F189: one that says a part is no row of the opposite direction without a word (DEC-585).
#[test]
fn workbook_ac47_a_row_that_says_the_other_direction_asks() {
    let own = |name| line(name, &[(4, "5")]);
    let lines = [
        heading("INGRESOS"),
        pay(),
        own("GASTOS"),
        heading("COMIDA"),
        light(),
    ];
    assert_eq!(asking(&all_year(&lines), &[]), ["GASTOS"]);
    let asks_under = |first, name| {
        let lines = [heading(first), water(), own(name)];
        !asking(&all_year(&lines), &[]).is_empty()
    };
    for (first, name) in [
        ("INGRESOS", "Ahorro"),
        ("INGRESOS", "Gastos comunes"),
        ("INGRESOS", "Otros gastos"),
        ("GASTOS", "Ingreso inventado"),
        ("AHORRO", "Sueldos"),
    ] {
        assert!(asks_under(first, name), "{first} / {name}");
    }
    for (first, name) in [
        ("GASTOS", "Ahorro"),
        ("AHORRO", "Gastos comunes"),
        ("INGRESOS", "Sueldos"),
        ("INGRESOS", "Reembolso de gastos"),
        ("INGRESOS", "Comida"),
    ] {
        assert!(!asks_under(first, name), "{first} / {name}");
    }
}

/// F190: two months with the same slip (DEC-585).
#[test]
fn workbook_ac47_months_that_lack_the_same_heading_prove_nothing() {
    let written = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let slip = [heading("INGRESOS"), pay(), gift()];
    let sheets = |may: Vec<Line<'static>>| {
        year(|month| match month {
            3 | 4 => slip.to_vec(),
            5 => may.clone(),
            _ => written.to_vec(),
        })
    };
    let asked = asking(&sheets(written.to_vec()), &[]);
    assert_eq!(asked, ["Regalo inventado"]);
    // A month with all its headings does.
    let may = [&slip[..], &written[2..]].concat();
    assert!(asking(&sheets(may), &[]).is_empty());
    // Each lacks another one: only what lacks the same proves nothing.
    let saved = || line("Fondo ficticio", &[(9, "3")]);
    let whole = [&written[..], &[heading("AHORRO"), saved()]].concat();
    let sheets = year(|month| match month {
        3 => [&slip[..], &whole[4..]].concat(),
        4 => [&slip[..], &whole[2..4]].concat(),
        _ => whole.clone(),
    });
    assert!(asking(&sheets, &[]).is_empty());
}

/// F191: under one of the same part, everything is the same (DEC-585).
#[test]
fn workbook_ac47_a_heading_of_the_same_part_is_not_missing() {
    let written = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let march = [heading("INGRESOS"), pay(), heading("EGRESOS"), light()];
    assert!(asking(&in_march(&march, &written), &[]).is_empty());
    // With another part, it is.
    let sheets = in_march(&march, &written);
    assert_eq!(asking(&sheets, &[("egresos", SAVED)]), ["Luz inventada"]);
    // One that depends on the row can be of any.
    let twice = [&written[..], &[heading("GASTOS"), water()]].concat();
    let march = [heading("INGRESOS"), pay(), gift()];
    let asked = asking(&in_march(&march, &twice), &[("gastos", DEPENDS)]);
    assert!(asked.contains(&"Regalo inventado".to_owned()), "{asked:?}");
}

/// F192: a heading that is there fewer times than in most months (DEC-585).
#[test]
fn workbook_ac47_a_heading_that_is_there_fewer_times_is_missing() {
    let twice = [
        heading("GASTOS"),
        light(),
        heading("INGRESOS"),
        pay(),
        heading("GASTOS"),
        water(),
    ];
    let once = [&twice[..4], &[gift()]].concat();
    let given = [("gastos", OUT)];
    let asked = asking(&in_march(&once, &twice), &given);
    assert_eq!(asked, ["Regalo inventado"]);
    let two_slips = year(|month| match month {
        3 | 4 => once.clone(),
        _ => twice.to_vec(),
    });
    assert_eq!(asking(&two_slips, &given), ["Regalo inventado"]);
    // More times than the others lacks nothing.
    let more = [&twice[..], &[gift()]].concat();
    assert!(asking(&in_march(&more, &twice[..4]), &given).is_empty());
}

/// F193: a row called as its heading, blank in most months, is no line that the others lack.
#[test]
fn workbook_ac47_a_row_called_as_its_heading_makes_none_missing() {
    let year_with = |blank: Line<'static>, used: Line<'static>, fund: bool| {
        year(|month| {
            let mut lines = vec![heading("INGRESOS"), pay(), heading("GASTOS"), light()];
            let has_own = [2, 3, 5, 7, 11].contains(&month);
            if month == 3 {
                lines.push(gift());
            }
            // Among the expenses, or right under its heading.
            let own = if has_own { used.clone() } else { blank.clone() };
            match fund {
                true => lines.extend([own, heading("AHORRO"), line("Fondo ficticio", &[(9, "3")])]),
                false => lines.extend([heading("AHORRO"), own]),
            }
            lines
        })
    };
    let (blank, own) = (heading("Ahorro"), line("Ahorro", &[(4, "5")]));
    for fund in [false, true] {
        let sheets = year_with(blank.clone(), own.clone(), fund);
        let asked = asking(&sheets, &[("ahorro", SAVED)]);
        assert!(!asked.contains(&"Regalo inventado".to_owned()), "{asked:?}");
    }
    // Nor is a summary's, blank in the others.
    let written = |last: [Line<'static>; 2], gift: &[Line<'static>]| {
        let income = [&[heading("INGRESOS"), pay()], gift].concat();
        [&income[..], &[heading("GASTOS"), light()], &last].concat()
    };
    let march = written(
        [typed("INGRESOS", "1060"), typed("GASTOS", "20")],
        &[gift()],
    );
    let others = written([heading("INGRESOS"), heading("GASTOS")], &[]);
    let given = [("ingresos", IN), ("gastos", OUT)];
    assert!(asking(&in_march(&march, &others), &given).is_empty());
    // It doesn't hide one that is there fewer times either.
    let twice = |last: &[Line<'static>]| {
        let first = [heading("GASTOS"), light(), heading("INGRESOS"), pay()];
        [&first[..], last, &[typed("GASTOS", "50")]].concat()
    };
    let sheets = in_march(&twice(&[gift()]), &twice(&[heading("GASTOS"), water()]));
    assert_eq!(asking(&sheets, &given), ["Regalo inventado"]);
}

/// F194: nor does one with fewer lines than most, though it has more than this one.
#[test]
fn workbook_ac47_a_month_that_lacks_it_less_proves_nothing_either() {
    let gastos = || [heading("GASTOS"), light()];
    let income = |row: &[Line<'static>]| [&[heading("INGRESOS"), pay()], row].concat();
    let spare = line("Regalo inventado", &[]);
    let sheets = year(|month| match month {
        3 => [&gastos()[..], &income(&[gift()])].concat(),
        4 => {
            let first = [&gastos()[..], &income(std::slice::from_ref(&spare))].concat();
            [&first[..], &gastos()].concat()
        }
        _ => {
            let first = [&gastos()[..], &income(&[])].concat();
            [&first[..], &gastos(), &[heading("INGRESOS")], &gastos()].concat()
        }
    });
    let given = [("ingresos", IN), ("gastos", OUT)];
    assert_eq!(asking(&sheets, &given), ["Regalo inventado"]);
}

/// F195: each missing heading needs its own proof, and a name is under another by other months.
#[test]
fn workbook_ac47_each_missing_heading_is_proven_apart() {
    let fund = || line("Fondo ficticio", &[(9, "3")]);
    let sheets = year(|month| {
        let mut lines = vec![heading("INGRESOS"), pay()];
        match month {
            3 => lines.push(gift()),
            // Without amounts, so that only March can ask.
            4 => lines.extend([line("Regalo inventado", &[]), heading("AHORRO"), fund()]),
            _ => lines.extend([heading("GASTOS"), light(), heading("AHORRO"), fund()]),
        }
        lines
    });
    assert_eq!(asking(&sheets, &[]), ["Regalo inventado"]);

    let first = [heading("GASTOS"), light(), heading("INGRESOS"), water()];
    let twice = [&first[..], &[heading("GASTOS"), shop()]].concat();
    let once = [&[heading("GASTOS"), light(), water()], &first[2..]].concat();
    assert!(asking(&in_march(&once, &twice), &[("gastos", OUT)]).is_empty());
}

fn shop() -> Line<'static> {
    line("Farmacia", &[(5, "7")])
}

/// Months without amounts, with their headings written, don't make one missing.
#[test]
fn workbook_ac47_months_without_amounts_make_none_missing() {
    let sheets = year(|month| match month {
        1 => vec![heading("INGRESOS"), pay(), heading("GASTOS"), light()],
        3 => vec![heading("INGRESOS"), pay(), gift()],
        2 | 4 => vec![heading("INGRESOS"), pay()],
        _ => vec![heading("INGRESOS"), heading("GASTOS")],
    });
    assert!(asking(&sheets, &[]).is_empty());
}
