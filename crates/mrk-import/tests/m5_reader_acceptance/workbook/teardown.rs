//! What the teardown of the confirmed headings found (iteration 5), each by its criterion.

use super::headings::{
    DEPENDS, Given, IN, Label, NONE, NOT, OUT, as_answers, asking, asks, known, labels, list_of,
    read, read_exactly, with_its_days,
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
    let go_on = &mut |_| ControlFlow::Continue(());
    let list = file.workbook_headings(YEAR, Currency::CLP, &none, &mut Spent::default(), go_on);
    assert_eq!(list.unwrap().headings.len(), given.len());
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    let start = std::time::Instant::now();
    let read = read_exactly(&bytes, YEAR, &as_answers(given))
        .expect("rows")
        .0;
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    read
}

/// F152: one heading over many lines that close its section.
#[test]
fn workbook_ac15_a_long_heading_is_not_copied_for_each_sum() {
    let long = "A".repeat(100_000);
    let mut lines = vec![heading(&long), light()];
    for _ in 0..3_000 {
        lines.extend([heading("Total"), line("", &[(1, "10")])]);
    }
    let key = long.to_lowercase();
    let read = reads_in_time(&only(4, &lines), &[(&key, OUT), (NONE, OUT)]);
    assert_eq!((read.rows.len(), read.labels.len()), (3_001, 2));
}

/// F153: many formulas over many rows, which are compared with where each of its runs is, and not
/// one by one.
#[test]
fn workbook_ac15_many_formulas_over_many_rows_are_no_work() {
    let mut lines = vec![heading("GASTOS")];
    // As many runs as are followed: all but the last have one line each, with nothing.
    lines.extend(std::iter::repeat_n(line("", &[]), 196));
    let spare: String = (3..199).step_by(2).map(|at| format!("B{at},")).collect();
    let formula = format!("SUM({spare}B199:B4198)");
    // No two together cost the same: whether they add up others is not looked for here.
    let row = |n: usize| line("Luz ficticia", &[(1, if n % 2 == 0 { "10" } else { "30" })]);
    lines.extend((0..4_000).map(row));
    lines.push(water());
    let copy = heading("Copia").with(1, Cell::Of(&formula, "0"));
    lines.extend(std::iter::repeat_n(copy, 3_000));
    let read = reads_in_time(&only(4, &lines), &[("gastos", OUT)]);
    assert_eq!(read.rows.len(), 4_001);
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

// ─── what the reader of those fixes found ───

/// These lines in April, and in the other months the same names with nothing.
fn in_april(lines: &[Line<'static>], given: Given) -> (Vec<Label>, Workbook) {
    let read = read(&only(4, lines), given);
    (labels(&read), read)
}

/// F174: the amounts of a heading are part of what a typed sum adds up.
#[test]
fn workbook_ac47_a_sum_with_a_heading_s_own_amounts_asks_and_closes() {
    use SheetPart::{Expense, Income};
    let own = |name, day, amount| heading(name).with(day, Cell::Number(amount));
    // Of a part, over two sections.
    let spent = line("Gastado ficticio", &[(5, "20"), (6, "30"), (7, "5")]);
    let lines = [
        heading("GASTOS"),
        line("Luz inventada", &[(5, "20")]),
        heading("INGRESOS"),
        pay(),
        own("COMIDA", 6, "30"),
        line("Pan ficticio", &[(7, "5")]),
        spent,
    ];
    let (labels, read) = in_april(&lines, &[("comida", OUT)]);
    assert!(labels.contains(&asks("Gastado ficticio", Some(Expense))));
    // Its line comes before those of its rows.
    let names: Vec<_> = rows_of(&read).into_iter().map(|row| row.2).collect();
    let order = [
        "Luz inventada",
        "Sueldo inventado",
        "COMIDA",
        "Pan ficticio",
    ];
    assert_eq!(names[..4], order);

    // Of a section, which ends there, by its days, its total or a formula.
    let days = line("Gastado ficticio", &[(4, "100"), (5, "20")]);
    let formula = heading("Gastado ficticio").with(1, Cell::Of("AG4+AG5*1", "120"));
    for sum in [days, typed("Gastado ficticio", "120"), formula] {
        let lines = [
            heading("INGRESOS"),
            pay(),
            own("GASTOS", 4, "100"),
            line("Luz inventada", &[(5, "20")]),
            sum,
            line("Devolución ficticia", &[(8, "50")]),
        ];
        // It is of no heading there, and of GASTOS in the other months.
        let (labels, _) = in_april(&lines, &[(NONE, IN)]);
        assert!(
            labels.contains(&asks("Devolución ficticia", Some(Income))),
            "{labels:?}"
        );
    }
    // The heading's sum of its rows still is none of them, with a subtotal at the end.
    let lines = [
        line("GASTOS", &[(2, "20"), (3, "30")]),
        light(),
        water(),
        line("Gastado ficticio", &[(2, "20"), (3, "30")]),
    ];
    let (labels, read) = in_april(&lines, &[]);
    assert_eq!(read.counts.sums, 1);
    assert_eq!(labels[2..], [asks("Gastado ficticio", Some(Expense))]);
}

/// F175: only a line in the heading's place begins its section.
#[test]
fn workbook_ac45_a_summary_gives_its_part_to_no_row() {
    let gift = || line("Aguinaldo ficticio", &[(2, "300")]);
    let summary = [
        total("INGRESOS", "AG90*1", "1"),
        total("GASTOS", "AG91*1", "1"),
        days_line("", 31, false),
    ];
    // Above the days, with no heading written below them in December.
    let sheets = year(|month| {
        let rows = match month {
            12 => vec![pay(), gift(), light()],
            _ => vec![heading("INGRESOS"), pay(), heading("GASTOS"), light()],
        };
        [&summary[..], &rows[..]].concat()
    });
    let none = |sheets: &[Sheet]| {
        let list = list_of(&bytes(sheets), YEAR, &HeadingAnswers::new());
        let none = list.headings.into_iter().find(|h| h.key == NONE);
        none.map(|h| h.rows).unwrap_or_default()
    };
    let rows = ["Sueldo inventado", "Aguinaldo ficticio", "Luz inventada"];
    assert_eq!(none(&with_days_in(sheets)), rows);
    // With another line of its name in the month, nobody knows which one is the heading.
    let sheets = year(|month| match month {
        12 => vec![
            heading("INGRESOS"),
            pay(),
            line("Bono ficticio", &[(2, "10")]),
            total("GASTOS", "AG3*0.5", "500"),
            light(),
            gift(),
            typed("GASTOS", "80"),
        ],
        _ => vec![heading("INGRESOS"), pay(), heading("GASTOS"), light()],
    });
    assert_eq!(none(&sheets), ["Luz inventada", "Aguinaldo ficticio"]);
}

fn with_days_in(mut sheets: Vec<Sheet<'static>>) -> Vec<Sheet<'static>> {
    let months = sheets[1..].iter_mut();
    months.for_each(|sheet| sheet.has_days = false);
    sheets
}

/// F176: whatever its remarks are.
#[test]
fn workbook_ac47_a_name_with_remarks_asks_when_its_heading_is_missing() {
    let sheets = year(|month| {
        let car = line("Cuota (auto)", &[(4, "70")]);
        match month {
            3 => vec![heading("INGRESOS"), pay(), car],
            _ => vec![
                heading("INGRESOS"),
                pay(),
                heading("GASTOS"),
                car,
                line("Cuota (casa)", &[(5, "80")]),
            ],
        }
    });
    let read = read(&sheets, &[]);
    let march = read.rows.iter().find(|row| row.month == 3 && row.day == 4);
    assert!(read.labels[march.unwrap().label].is_unsure);
}

/// F145: what no test told apart when it was broken on purpose.
#[test]
fn workbook_ac07_only_the_lines_of_a_heading_say_that_it_is_one() {
    let keys = |sheets: &[Sheet]| {
        let list = list_of(&bytes(sheets), YEAR, &HeadingAnswers::new());
        let keys = list.headings.into_iter().map(|h| h.key);
        keys.collect::<Vec<_>>()
    };
    // The sum at its end has its name.
    let sum = total("PLANTA", "SUM(AG5:AG6)", "50")
        .with(2, Cell::Of("SUM(C5:C6)", "20"))
        .with(3, Cell::Of("SUM(D5:D6)", "30"));
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("PLANTA"),
        light(),
        water(),
        sum,
    ];
    assert_eq!(keys(&all_year(&lines)), ["ingresos", "planta"]);
    // A total of its own in most months is a row's.
    let sheets = year(|month| {
        let own = if month < 6 {
            heading("PLANTA")
        } else {
            typed("PLANTA", "7")
        };
        vec![heading("INGRESOS"), pay(), own, light()]
    });
    assert_eq!(keys(&sheets), ["ingresos"]);
}

#[test]
fn workbook_ac45_what_adds_up_the_whole_sheet_closes_its_last_section() {
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("GASTOS"),
        light(),
        water(),
        line("Todo ficticio", &[(1, "1000"), (2, "20"), (3, "30")]),
        shop(),
    ];
    let list = list_of(&bytes(&all_year(&lines)), YEAR, &HeadingAnswers::new());
    assert_eq!(list.headings.last().unwrap().rows, ["Farmacia"]);
    // The same total as an earlier section of one row is no sum: it is counted apart.
    let lines = [
        heading("INGRESOS"),
        pay(),
        heading("GASTOS"),
        light(),
        water(),
        typed("Arriendo ficticio", "1000"),
    ];
    let counts = read(&all_year(&lines), &[]).counts;
    assert_eq!((counts.only_total, counts.sums), (12, 0));
}

#[test]
fn workbook_ac46_a_name_over_its_rows_can_be_made_a_heading() {
    let lines = [
        heading("INGRESOS"),
        pay(),
        total("Casa y otros", "SUM(AG5:AG6)", "50"),
        light(),
        water(),
    ];
    let list = list_of(&bytes(&all_year(&lines)), YEAR, &HeadingAnswers::new());
    let unused: Vec<_> = list.unused.iter().map(|name| &*name.name).collect();
    assert_eq!(unused, ["Casa y otros"]);
}

#[test]
fn workbook_ac07_the_list_is_refused_or_has_no_total_when_it_can_t_tell() {
    let large = |name| line(name, &[(1, "9000000000000000000")]);
    let sheets = only(
        4,
        &[
            heading("GASTOS"),
            large("Uno ficticio"),
            large("Dos ficticio"),
        ],
    );
    let list = list_of(&bytes(&sheets), YEAR, &HeadingAnswers::new());
    assert_eq!(list.headings[0].total, None);
    let mut spent = Spent::default();
    let nameless = bytes(&only(
        4,
        &[line("", &[(1, "10")]), heading("GASTOS"), light()],
    ));
    let file = open_bytes(&nameless, "xlsx", &mut spent).unwrap();
    let go_on = &mut |_| ControlFlow::Continue(());
    let list = file.workbook_headings(
        YEAR,
        Currency::CLP,
        &HeadingAnswers::new(),
        &mut spent,
        go_on,
    );
    assert_eq!(list.err(), Some(Refusal::DaysUnreadable.into()));
}

/// The rows that no heading has, of what its list says.
fn of_no_heading(sheets: &[Sheet]) -> Vec<String> {
    let list = list_of(&bytes(sheets), YEAR, &HeadingAnswers::new());
    let none = list.headings.into_iter().find(|h| h.key == NONE);
    none.map(|heading| heading.rows).unwrap_or_default()
}

/// F180: only what the user confirmed says the part of a name.
#[test]
fn workbook_ac09_a_part_comes_from_one_confirmed_heading_or_from_none() {
    let bread = |days| line("Pan ficticio", days);
    let depends = [heading("PLANTA"), bread(&[(4, "9")])];
    // COMIDA has no amounts, so nobody was asked about it.
    let unasked = [heading("INGRESOS"), pay(), heading("COMIDA"), bread(&[])];
    let two = [
        heading("INGRESOS"),
        pay(),
        bread(&[(5, "8")]),
        heading("GASTOS"),
        bread(&[(6, "7")]),
    ];
    for first in [&unasked[..], &two[..]] {
        let sheets = all_year(&[first, &depends[..]].concat());
        let labels = labels(&read(&sheets, &[("planta", DEPENDS)]));
        assert!(labels.contains(&asks("Pan ficticio", None)), "{labels:?}");
    }
}

/// F180: a formula ends the section when it is calculated from all its rows.
#[test]
fn workbook_ac45_only_a_formula_over_every_row_closes_a_section() {
    let copy = |days: &[(u32, &'static str)]| {
        let of_day = |line: Line<'static>, (day, formula): &(u32, &'static str)| {
            line.with(*day, Cell::Of(formula, "57"))
        };
        days.iter().fold(heading("Copia ficticia"), of_day)
    };
    let own = heading("GASTOS").with(4, Cell::Number("100"));
    for (gastos, copy, closes) in [
        // Rows apart, and with one of another sheet.
        (heading("GASTOS"), copy(&[(1, "C5*1+F7*1")]), false),
        (heading("GASTOS"), copy(&[(1, "Resumen!B3+C5*1")]), false),
        // Another formula each day.
        (
            heading("GASTOS"),
            copy(&[(1, "C5*1+D6*1"), (2, "F7*1")]),
            true,
        ),
        // All but the heading's own amounts.
        (own, copy(&[(1, "C5*1+D6*1+F7*1")]), true),
    ] {
        let lines = [
            heading("INGRESOS"),
            pay(),
            gastos,
            light(),
            water(),
            shop(),
            copy,
            line("Colegio ficticio", &[(8, "40")]),
        ];
        let wanted: &[&str] = if closes { &["Colegio ficticio"] } else { &[] };
        assert_eq!(of_no_heading(&only(4, &lines)), wanted);
    }
}

/// F180: a line whose formulas name too many rows apart counts as calculated from all of them.
#[test]
fn workbook_ac45_a_line_over_too_many_rows_apart_closes_a_section() {
    // Each one names 60 lines, fewer than are followed.
    let every_fourth = |first: u32| {
        let lines = (0..60).map(|n| format!("B{}*1", first + 4 * n));
        lines.collect::<Vec<_>>().join("+")
    };
    let (one, other) = (every_fourth(3), every_fourth(5));
    let mut lines = vec![heading("GASTOS")];
    lines.extend(std::iter::repeat_n(line("Luz ficticia", &[(1, "10")]), 240));
    let copy = heading("Copia ficticia").with(1, Cell::Of(&one, "600"));
    lines.push(copy.with(2, Cell::Of(&other, "600")));
    lines.push(shop());
    assert_eq!(of_no_heading(&only(4, &lines)), ["Farmacia"]);
}

/// F180: also when it is income that is missing.
#[test]
fn workbook_ac47_an_income_with_one_amount_asks_when_its_heading_is_missing() {
    let sheets = year(|month| {
        let refund: &[_] = if month == 3 { &[(5, "90")] } else { &[] };
        let mut lines = vec![
            heading("GASTOS"),
            light(),
            heading("INGRESOS"),
            pay(),
            line("Reembolso ficticio", refund),
        ];
        if month == 3 {
            lines.remove(2);
        }
        lines
    });
    let labels = labels(&read(&sheets, &[]));
    let wanted = asks("Reembolso ficticio", Some(SheetPart::Expense));
    assert!(labels.contains(&wanted), "{labels:?}");
}

/// F180: after its section ends, the user says what they are.
#[test]
fn workbook_ac45_rows_without_a_name_have_the_part_of_where_they_are() {
    let lines = [
        heading("GASTOS"),
        line("", &[(2, "20")]),
        heading("Total"),
        line("", &[(3, "30")]),
    ];
    let labels = labels(&read(&all_year(&lines), &[(NONE, IN)]));
    let parts: Vec<_> = labels.iter().map(|label| (&*label.0, label.1)).collect();
    let wanted = [SheetPart::Expense, SheetPart::Income].map(|part| ("GASTOS", Some(part)));
    assert_eq!(parts, wanted);
}

/// F180: a dash is a total of nothing.
#[test]
fn workbook_ac47_a_dash_in_the_total_s_column_is_a_total() {
    let lines = [
        heading("GASTOS"),
        light().without_total(),
        water().with(TOTAL, Cell::Text("-")),
    ];
    assert_eq!(asking(&all_year(&lines), &[]), ["Luz inventada"]);
}

/// F180: a row that may be a sum counts among those of a heading's own amounts.
#[test]
fn workbook_ac47_a_heading_s_own_sum_is_none_of_the_rows_that_others_add_up() {
    let tip = |formula| heading("Propina ficticia").with(5, Cell::Of(formula, "7"));
    let all = [(2, "20"), (3, "30"), (5, "7")];
    let lines = [line("GASTOS", &all), light(), water(), tip("C3*0.35")];
    let (_, read) = in_april(&lines, &[]);
    assert_eq!(read.counts.sums, 1);
    // Once it is left out, a sum further down is still seen.
    let lines = [
        line("GASTOS", &all[..2]),
        light(),
        water(),
        tip("C3*0.35"),
        heading("INGRESOS"),
        pay(),
        line("Gastado ficticio", &all),
    ];
    let (labels, read) = in_april(&lines, &[]);
    assert_eq!(read.counts.sums, 1);
    let wanted = asks("Gastado ficticio", Some(SheetPart::Income));
    assert!(labels.contains(&wanted), "{labels:?}");
}
