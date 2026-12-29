//! What the teardown of the confirmed headings found (iteration 5), each by its criterion.

use super::headings::{
    DEPENDS, Given, NONE, NOT, OUT, as_answers, asking, asks, known, labels, list_of, read,
    read_exactly, with_its_days,
};
use super::*;
use pretty_assertions::assert_eq;

fn shop() -> Line<'static> {
    line("Farmacia", &[(5, "7")])
}

/// F150: also in a month where its line is calculated from others.
#[test]
fn workbook_ac44_a_heading_calculated_in_one_month_has_its_rows_there_too() {
    use SheetPart::{Expense, Income};
    let budget = heading("GASTOS").with(TOTAL, Cell::Of("AG4*0.5", "500"));
    let elsewhere = heading("GASTOS").with(9, Cell::Of("Resumen!B3", "5"));
    for (december, asked) in [(budget, false), (elsewhere, true)] {
        let sheets = year(|month| {
            let is_last = month == 12;
            let gastos = if is_last {
                december.clone()
            } else {
                heading("GASTOS")
            };
            let gift = line("Regalo ficticio", if is_last { &[(4, "60")] } else { &[] });
            let bonus = line("Bono ficticio", &[(2, "10")]);
            vec![heading("INGRESOS"), pay(), bonus, gastos, light(), gift]
        });
        let labels = labels(&read(&sheets, &[]));
        for wanted in [
            known("Sueldo inventado", Income),
            known("Luz inventada", Expense),
            known("Regalo ficticio", Expense),
        ] {
            assert!(labels.contains(&wanted), "{labels:?}");
        }
        assert_eq!(labels.contains(&asks("GASTOS", Some(Expense))), asked);
    }
}

/// F151: a row with a spending name is like any other.
#[test]
fn workbook_ac47_a_row_that_adds_up_the_first_ones_below_it_asks() {
    let food = |name| line(name, &[(2, "20"), (3, "30")]);
    let first = [heading("INGRESOS"), pay(), heading("GASTOS")];
    let lines = |name| [&first[..], &[food(name), light(), water(), shop()]].concat();
    // All year and said to be none, or in one month of a row.
    let all = all_year(&lines("COMIDA"));
    assert_eq!(
        asking(&all, &[("comida", NOT), ("gastos", OUT)]),
        ["COMIDA"]
    );
    let one = year(|month| match month {
        4 => lines("Supermercado"),
        _ => [
            &first[..],
            &[line("Supermercado", &[(8, "90")]), light(), water(), shop()],
        ]
        .concat(),
    });
    assert_eq!(asking(&one, &[]), ["Supermercado"]);
    // The own line of what is no heading is a row, over one alone too.
    let lines = [
        heading("INGRESOS"),
        pay(),
        food("COMIDA"),
        line("Feria ficticia", &[(2, "20"), (3, "30")]),
    ];
    let read = read(&all_year(&lines), &[("comida", NOT)]);
    let own = labels(&read).into_iter().find(|label| label.0 == "COMIDA");
    assert_eq!(own, Some(asks("COMIDA", Some(SheetPart::Income))));
}

/// F154 and F155.
#[test]
fn workbook_ac47_a_heading_s_own_amounts_are_left_out_only_when_they_are_its_rows() {
    let with = |own: Line<'static>, rows: &[Line<'static>]| {
        let sheets = year(|month| {
            let own = if month == 4 {
                own.clone()
            } else {
                heading("GASTOS")
            };
            [&[heading("INGRESOS"), pay(), own], rows].concat()
        });
        let read = read(&sheets, &[]);
        let here = read.rows.iter().filter(|r| r.month == 4);
        let bad = here.clone().filter(|r| !r.issues.is_empty()).count();
        (here.count(), bad, read.counts.sums, asking(&sheets, &[]))
    };
    let own = || line("GASTOS", &[(2, "20"), (3, "30")]);
    // All of them: they aren't read twice.
    assert_eq!(with(own(), &[light(), water()]), (3, 0, 1, vec![]));
    // Only the first ones, though a name that looks like a heading comes next.
    let some = with(own(), &[light(), water(), shop()]);
    assert_eq!(some, (6, 0, 0, vec!["GASTOS".to_owned()]));
    // With one more that can't be read.
    let unread = own().with(7, Cell::Text("5.000 y 3.000"));
    let some = with(unread, &[light(), water()]);
    assert_eq!(some, (6, 1, 0, vec!["GASTOS".to_owned()]));
}

/// F156: a yearly expense has one amount.
#[test]
fn workbook_ac47_a_name_with_one_amount_asks_when_its_heading_is_missing() {
    let sheets = year(|month| {
        let permit: &[_] = if month == 3 { &[(5, "90")] } else { &[] };
        let mut lines = vec![
            heading("INGRESOS"),
            pay(),
            heading("GASTOS"),
            line("Permiso ficticio", permit),
            shop(),
        ];
        if month == 3 {
            lines.remove(2);
        }
        lines
    });
    let asks = asking(&sheets, &[]);
    assert!(asks.contains(&"Permiso ficticio".to_owned()), "{asks:?}");
    // One that is only added to another part later doesn't.
    let sheets = year(|month| {
        let other = || line("Otros ficticios", &[(6, "8")]);
        let mut lines = vec![heading("INGRESOS"), pay(), other(), heading("GASTOS")];
        lines.extend((month > 6).then(other));
        lines.push(light());
        lines
    });
    assert!(asking(&sheets, &[]).is_empty());
}

/// F157: what one answer hides doesn't make another one too many.
#[test]
fn workbook_ac44_two_names_together_can_be_no_headings() {
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("GASTOS"),
        heading("DEPTO CENTRO"),
        heading("PLANTA"),
        light(),
    ];
    let sheets = all_year(&lines);
    let answers = [("depto centro", NOT), ("planta", NOT)];
    let read = read(&sheets, &answers);
    let wanted = known("Luz inventada", SheetPart::Expense);
    assert!(labels(&read).contains(&wanted));
    // Only that: a part for a heading that has nothing is still one answer too many.
    for answer in [OUT, DEPENDS] {
        let answers = as_answers(&[
            ("ingresos", OUT),
            ("gastos", OUT),
            ("depto centro", answer),
            ("planta", OUT),
        ]);
        let refused = read_exactly(&bytes(&sheets), YEAR, &answers).err();
        assert_eq!(refused, Some(ReadError::Refused(Refusal::HeadingsChanged)));
    }
}

/// F169: DEC-579's list, by its families.
#[test]
fn workbook_ac42_every_spending_name_is_proposed_as_expenses() {
    let names = "alimentación comidas supermercado feria almacén restaurante delivery casa hogar \
        aseo limpieza muebles mantención reparaciones cuentas servicios luz agua gas internet \
        teléfono celular suscripciones subscripción seguros deudas tarjetas comisiones multas \
        transporte movilización auto vehículo bencina combustible peajes estacionamiento salud \
        médico farmacia dentista educación colegio universidad cursos hijos niños mascotas ropa \
        vestuario belleza peluquería deportes gimnasio ocio entretención diversión salidas paseos \
        viajes vacaciones regalos compras";
    let names: Vec<String> = names.split_whitespace().map(str::to_uppercase).collect();
    let lines = |_| {
        let sections = names.iter().map(|name| [heading(name), light()]);
        sections.flatten().collect()
    };
    let list = list_of(&bytes(&year(lines)), YEAR, &HeadingAnswers::new());
    assert_eq!(list.headings.len(), names.len());
    for heading in list.headings {
        assert_eq!(heading.proposed, Some(OUT), "{}", heading.key);
    }
}

/// F158: a subtotal of the rows below ends nothing.
#[test]
fn workbook_ac45_a_sum_of_the_rows_below_closes_nothing() {
    for name in ["DEPTO CENTRO", "Depto centro"] {
        let lines = [
            heading("INGRESOS"),
            pay(),
            heading("GASTOS"),
            light(),
            total(name, "SUM(AG7:AG8)", "37"),
            water(),
            shop(),
        ];
        let given: &[_] = &[("depto centro", NOT)];
        let is_heading = name == "DEPTO CENTRO";
        let labels = labels(&read(
            &all_year(&lines),
            if is_heading { given } else { &[] },
        ));
        let wanted = [
            "Sueldo inventado",
            "Luz inventada",
            "Agua imaginaria",
            "Farmacia",
        ];
        let names: Vec<_> = labels.iter().map(|label| &*label.0).collect();
        assert_eq!(names, wanted);
        assert!(labels[1..].iter().all(|l| l.1 == Some(SheetPart::Expense)));
    }
}

/// F164, F165 and F166.
#[test]
fn workbook_ac48_money_in_an_odd_place_is_not_lost_without_a_word() {
    let lines = [heading("GASTOS"), light(), typed("", "500")];
    assert_eq!(read(&all_year(&lines), &[]).counts.only_total, 12);
    // Above the days, written as a text.
    let lines = [
        heading("Arriendo ficticio").with(TOTAL, Cell::Text("$ 500.000")),
        days_line("GASTOS", 31, false),
        light(),
    ];
    let counts = read(&with_its_days(&lines), &[]).counts;
    assert_eq!(counts.numbers_outside, 12);
    // A date after the last day that is said.
    let mut sheets = only(4, &[]);
    sheets[4].has_days = false;
    let dated = light().with(31, Cell::Date(46_000));
    sheets[4].lines = vec![days_line("GASTOS", 30, false), dated];
    let read = read(&sheets, &[]);
    let bad = read.rows.iter().filter(|row| !row.issues.is_empty());
    assert_eq!(bad.map(|row| row.day).collect::<Vec<_>>(), [31]);
}

/// F167: a remark where a total goes says no total.
#[test]
fn workbook_ac47_a_text_in_the_total_s_column_is_no_total() {
    let lines = [
        heading("GASTOS"),
        light().without_total(),
        water().with(TOTAL, Cell::Text("ok")),
    ];
    assert!(asking(&all_year(&lines), &[]).is_empty());
}

/// F169: an empty heading that depends on the row leaves the month's total as it is.
#[test]
fn workbook_ac13_only_what_has_something_leaves_no_total() {
    let sheets = year(|month| {
        let own: &[_] = if month == 1 { &[(4, "9")] } else { &[] };
        let rows = [heading("PLANTA"), line("Pan ficticio", own)];
        [&[heading("INGRESOS"), pay()], &rows[..]].concat()
    });
    let totals = read(&sheets, &[("planta", DEPENDS)]).sheet_totals;
    let totals = totals.map(|total| total.map(|total| total.minor));
    assert_eq!((totals[0], &totals[1..]), (None, &[Some(1000); 11][..]));
}

/// Its headings and its rows, each reading in time.
fn reads_in_time(sheets: &[Sheet], given: Given) -> Workbook {
    let bytes = bytes(sheets);
    let file = open_bytes(&bytes, "xlsx", &mut Spent::default()).unwrap();
    let start = std::time::Instant::now();
    let none = HeadingAnswers::new();
    let list = file.workbook_headings(YEAR, Currency::CLP, &none, &mut Spent::default());
    assert_eq!(list.unwrap().headings.len(), given.len());
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    read_exactly(&bytes, YEAR, &as_answers(given))
        .expect("rows")
        .0
}

/// F152: one heading over many lines that close its section.
#[test]
fn workbook_ac15_a_long_heading_is_not_copied_for_each_sum() {
    let long = "A".repeat(100_000);
    let mut lines = vec![heading(&long), light()];
    for _ in 0..9_000 {
        lines.extend([heading("Total"), line("", &[(1, "10")])]);
    }
    let key = long.to_lowercase();
    let read = reads_in_time(&only(4, &lines), &[(&key, OUT), (NONE, OUT)]);
    assert_eq!((read.rows.len(), read.labels.len()), (9_001, 2));
}

/// F153: many formulas over many rows.
#[test]
fn workbook_ac15_many_formulas_over_many_rows_are_no_work() {
    let mut lines = vec![heading("GASTOS")];
    let (mut formula, mut first) = (String::new(), 3);
    // As many runs as are followed.
    for _ in 0..99 {
        lines.extend(std::iter::repeat_n(line("Luz ficticia", &[(1, "10")]), 90));
        lines.push(line("", &[]));
        formula += &format!("+SUM(B{first}:B{})", first + 89);
        first += 91;
    }
    lines.push(water());
    let copy = heading("Copia").with(1, Cell::Of(&formula, "0"));
    lines.extend(std::iter::repeat_n(copy, 9_000));
    let read = reads_in_time(&only(4, &lines), &[("gastos", OUT)]);
    assert_eq!(read.rows.len(), 8_911);
}

/// F159: many sections with an amount that was rounded.
#[test]
fn workbook_ac15_many_sections_with_rounded_amounts_are_no_work() {
    let amounts: Vec<String> = (0..5_000)
        .map(|n| format!("{}.4", 1_000_000 + n * 7))
        .collect();
    let rows = amounts.iter().map(|amount| line("Luz", &[(31, amount)]));
    let lines: Vec<Line> = rows.flat_map(|row| [heading("PLANTA"), row]).collect();
    let mut sheets = only(1, &lines);
    sheets[3].lines = lines;
    let read = reads_in_time(&sheets, &[("planta", OUT)]);
    // What there was no time to compare may be a sum, so it asks.
    assert_eq!((read.rows.len(), read.counts.unsure), (10_000, 1));
}
