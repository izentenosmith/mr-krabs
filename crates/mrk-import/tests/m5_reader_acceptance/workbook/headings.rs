//! What the user confirms of a workbook's headings, and which rows still ask (DEC-576 to DEC-580).

use super::*;
use pretty_assertions::assert_eq;

pub(super) const IN: HeadingAnswer = HeadingAnswer::Part(SheetPart::Income);
pub(super) const OUT: HeadingAnswer = HeadingAnswer::Part(SheetPart::Expense);
pub(super) const SAVED: HeadingAnswer = HeadingAnswer::Part(SheetPart::Savings);
pub(super) const NOT: HeadingAnswer = HeadingAnswer::NotHeading;
pub(super) const DEPENDS: HeadingAnswer = HeadingAnswer::DependsOnRow;
/// The key of what no heading has.
pub(super) const NONE: &str = "";

pub(super) type Given<'a> = &'a [(&'a str, HeadingAnswer)];

pub(super) fn as_answers(given: Given) -> HeadingAnswers {
    let answers = given.iter();
    answers.map(|(key, a)| ((*key).into(), Some(*a))).collect()
}

pub(super) fn list_of(bytes: &[u8], year: i16, answers: &HeadingAnswers) -> WorkbookHeadings {
    let mut spent = Spent::default();
    let file = open_bytes(bytes, "xlsx", &mut spent).expect("it opens");
    let go_on = &mut |_| ControlFlow::Continue(());
    let list = file.workbook_headings(year, Currency::CLP, answers, &mut spent, go_on);
    list.expect("its headings")
}

pub(super) fn list(sheets: &[Sheet]) -> WorkbookHeadings {
    list_of(&bytes(sheets), YEAR, &HeadingAnswers::new())
}

/// Each heading's key and what is proposed.
pub(super) fn proposals(sheets: &[Sheet]) -> Vec<(String, Option<HeadingAnswer>)> {
    let headings = list(sheets).headings.into_iter();
    headings.map(|h| (h.key, h.proposed)).collect()
}

pub(super) fn wanted(
    proposals: &[(&str, Option<HeadingAnswer>)],
) -> Vec<(String, Option<HeadingAnswer>)> {
    let all = proposals.iter();
    all.map(|(key, proposed)| ((*key).to_owned(), *proposed))
        .collect()
}

pub(super) fn keys(sheets: &[Sheet]) -> Vec<String> {
    let headings = list(sheets).headings.into_iter();
    headings.map(|heading| heading.key).collect()
}

fn unused(sheets: &[Sheet]) -> Vec<String> {
    let names = list(sheets).unused.into_iter();
    names.map(|name| name.name).collect()
}

pub(super) fn read_exactly(
    bytes: &[u8],
    year: i16,
    answers: &HeadingAnswers,
) -> Result<(Workbook, u32), ReadError> {
    let mut spent = Spent::default();
    let mut told = 0;
    let file = open_bytes(bytes, "xlsx", &mut spent)?;
    let on_row = &mut |rows| {
        told = rows;
        ControlFlow::Continue(())
    };
    let read = file.read_workbook(year, Currency::CLP, answers, &mut spent, on_row);
    assert!(read.is_ok() || told == 0, "a row came back");
    read.map(|read| (read, told))
}

/// With these answers, and for the other headings what is proposed: there must be something.
pub(super) fn read(sheets: &[Sheet], given: Given) -> Workbook {
    let bytes = bytes(sheets);
    let mut answers = as_answers(given);
    for heading in list_of(&bytes, YEAR, &answers).headings {
        let key = heading.key;
        let proposed = heading.proposed;
        answers
            .entry(key.clone())
            .or_insert_with(|| Some(proposed.unwrap_or_else(|| panic!("{key:?} starts empty"))));
    }
    read_exactly(&bytes, YEAR, &answers).expect("a workbook").0
}

pub(super) type Label = (String, Option<SheetPart>, bool);

/// Those that have rows.
pub(super) fn labels(workbook: &Workbook) -> Vec<Label> {
    let has_rows = |at: &usize| workbook.rows.iter().any(|r| r.label == *at);
    let labels = (0..workbook.labels.len()).filter(has_rows);
    let labels = labels.map(|at| &workbook.labels[at]);
    labels
        .map(|l| (l.name.clone(), l.part, l.is_unsure))
        .collect()
}

pub(super) fn asking(sheets: &[Sheet], given: Given) -> Vec<String> {
    let asks = labels(&read(sheets, given)).into_iter().filter(|l| l.2);
    asks.map(|label| label.0).collect()
}

pub(super) fn known(name: &str, part: SheetPart) -> Label {
    (name.to_owned(), Some(part), false)
}

pub(super) fn asks(name: &str, part: Option<SheetPart>) -> Label {
    (name.to_owned(), part, true)
}

fn april(workbook: &Workbook) -> Option<i64> {
    workbook.sheet_totals[3].map(|total| total.minor)
}

/// The lines of [`all_year`], with this row of days above them or among them.
pub(super) fn with_its_days(lines: &[Line<'static>]) -> Vec<Sheet<'static>> {
    let mut sheets = all_year(lines);
    let months = sheets[1..].iter_mut();
    months.for_each(|sheet| sheet.has_days = false);
    sheets
}

// ─── the tracer bullet ───

#[test]
fn workbook_ac03_the_headings_answered_as_they_mean_give_exactly_the_amounts() {
    for file in [files::household_year(SEED), files::household_mixed(SEED)] {
        // Not what is proposed: what the generator put there.
        let part = |part| match part {
            files::Part::Income => IN,
            files::Part::Savings => SAVED,
            files::Part::Expense => OUT,
        };
        let meant = file.rows.iter();
        let meant = meant.map(|r| (r.heading.to_lowercase(), Some(part(r.part))));
        let (read, told) = read_exactly(&file.bytes, file.year, &meant.collect()).expect("rows");
        assert_eq!(read.rows.len(), file.rows.len());
        assert_eq!(told as usize, file.rows.len());
        for (row, wanted) in read.rows.iter().zip(&file.rows) {
            let sign = if wanted.part == files::Part::Income {
                1
            } else {
                -1
            };
            let of_row = (row.month, row.day, row.amount.map(|a| a.minor), &row.note);
            let day = (wanted.month.unsigned_abs(), wanted.day.unsigned_abs());
            let amount = Some(sign * wanted.amount_minor);
            assert_eq!(of_row, (day.0, day.1, amount, &wanted.note));
            let label = &read.labels[row.label];
            assert!(label.name.starts_with(wanted.label), "{}", wanted.label);
            assert_eq!(
                label.part.map(HeadingAnswer::Part),
                Some(part(wanted.part)),
                "{}",
                wanted.label
            );
        }
    }
    // They are the answers that say it: with another one, the same rows go the other way.
    let mixed = files::household_mixed(SEED);
    let other = as_answers(&[("ingresos", IN), ("ahorro", IN), ("comida", OUT)]);
    let (read, _) = read_exactly(&mixed.bytes, mixed.year, &other).expect("rows");
    for (row, wanted) in read.rows.iter().zip(&mixed.rows) {
        let is_out = row.amount.is_some_and(|a| a.minor < 0);
        assert_eq!(is_out, wanted.part == files::Part::Expense);
    }
}

// ─── the list ───

#[test]
fn workbook_ac07_the_list_has_an_entry_for_each_heading_of_the_year() {
    let sheets = year(|month| {
        let on = |days: &[(u32, &'static str)]| line("Feria ficticia", days);
        vec![
            heading("INGRESOS (líquidos)"),
            line("Sueldo inventado", &[(1, "1000")]),
            heading("COMIDA"),
            match month {
                2 => on(&[(1, "10"), (2, "20")]),
                5 => on(&[(3, "-5")]).with(4, Cell::Text("doce mil")),
                _ => on(&[]),
            },
            line("Pan (rico)", if month == 2 { &[(9, "7")] } else { &[] }),
            line("Uno", if month == 5 { &[(9, "1")] } else { &[] }),
            line("Dos", if month == 5 { &[(9, "1")] } else { &[] }),
            line("Tres", if month == 5 { &[(9, "1")] } else { &[] }),
            heading("OCIO"),
            line("Cine imaginario", &[]),
        ]
    });
    let found = list(&sheets);
    let entry = |h: &WorkbookHeading| {
        let rows: Vec<&str> = h.rows.iter().map(String::as_str).collect();
        let rows = rows.join(", ");
        let total = h.total.map(|total| total.minor);
        (
            h.name.clone().unwrap(),
            rows,
            h.more_rows,
            h.amounts,
            h.months,
            total,
        )
    };
    let entries: Vec<_> = found.headings.iter().map(entry).collect();
    let of = |name: &str, rows: &str, more, amounts, months, total| {
        (
            name.to_owned(),
            rows.to_owned(),
            more,
            amounts,
            months,
            Some(total),
        )
    };
    assert_eq!(
        entries,
        [
            of("INGRESOS (líquidos)", "Sueldo inventado", 0, 12, 12, 12_000),
            // A cell that can't be read counts, and its amount doesn't.
            of("COMIDA", "Feria ficticia, Pan, Uno", 2, 8, 2, 35),
        ]
    );
    assert!(found.headings.iter().all(|h| !h.may_depend));

    // Its words say it, in small letters, or all of them are spending names.
    let is_listed = |second: Line<'static>| {
        let key = normalized(second.name);
        let lines = [heading("INGRESOS"), pay(), second, light(), water()];
        keys(&all_year(&lines)).contains(&key)
    };
    for name in [
        "Gastos",
        "Ahorro e inversiones",
        "Comida",
        "Comida y aseo",
        "PLANTA",
    ] {
        assert!(is_listed(heading(name)), "{name}");
        // With what its rows add up to it still is.
        assert!(is_listed(typed(name, "50")), "{name}");
    }
    // Not dropped for being a title, if it has amounts right under it.
    for name in ["PLANILLA 2026", "DÍA A DÍA", "TARJETA 1", "ENERO"] {
        assert!(is_listed(heading(name)), "{name}");
    }
    for name in ["Varios", "Otros ingresos", "Mi planilla de gastos"] {
        assert!(!is_listed(heading(name)), "{name}");
    }
    // Neither with a total of its own, nor with amounts.
    for row in [
        typed("PLANTA", "0"),
        typed("PLANTA", "7"),
        line("Comida", &[]),
    ] {
        assert!(!is_listed(row));
    }
    assert!(!is_listed(line("COMIDA", &[(9, "5")])));
    // With one in a few months only, it is, and its words must say the part (F127).
    for (name, proposed) in [("Comida", None), ("PLANTA", None), ("Gastos", Some(OUT))] {
        let sheets = year(|month| {
            let own = line(name, &[(9, "5")]);
            let second = if month == 6 { own } else { heading(name) };
            vec![heading("INGRESOS"), pay(), second, light()]
        });
        let wanted = wanted(&[("ingresos", Some(IN)), (&normalized(name), proposed)]);
        assert_eq!(proposals(&sheets), wanted, "{name}");
    }

    // On the row of days, or above it, as anywhere (F128).
    for above in [
        vec![days_line("INGRESOS", 31, false)],
        vec![heading("INGRESOS"), days_line("Concepto", 31, false)],
    ] {
        let lines = [above, vec![pay(), heading("GASTOS"), light()]].concat();
        assert_eq!(keys(&with_its_days(&lines)), ["ingresos", "gastos"]);
    }
    let lines = [
        heading("Control de gastos"),
        days_line("", 31, false),
        pay(),
        light(),
    ];
    let starts = proposals(&with_its_days(&lines));
    assert_eq!(starts, wanted(&[(NONE, None)]));
}

/// A summary has the names of the headings, calculated from their rows.
#[test]
fn workbook_ac07_a_summary_leaves_the_headings_as_they_are() {
    let both = wanted(&[("ingresos", Some(IN)), ("gastos", Some(OUT))]);
    let rows = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let after = [
        total("INGRESOS", "AG3*1", "1000"),
        total("GASTOS", "AG5*1", "20"),
        total("SALDO", "AG6-AG7", "980"),
    ];
    let sheets = all_year(&[rows.to_vec(), after.to_vec()].concat());
    assert_eq!(proposals(&sheets), both);
    let of_sheet = read(&sheets, &[]);
    assert_eq!((april(&of_sheet), of_sheet.counts.sums), (Some(980), 36));
    assert!(asking(&sheets, &[]).is_empty());
    let before = [
        total("INGRESOS", "AG6*1", "1000"),
        total("GASTOS", "AG8*1", "20"),
        days_line("", 31, false),
    ];
    let sheets = with_its_days(&[before.to_vec(), rows.to_vec()].concat());
    assert_eq!(proposals(&sheets), both);
    assert_eq!(april(&read(&sheets, &[])), Some(980));
    // Alone, a calculated total is of a heading, though nothing proves it.
    let lines = [
        heading("INGRESOS"),
        pay(),
        total("GASTOS", "AG20*1", "51"),
        light(),
    ];
    let empty = wanted(&[("ingresos", Some(IN)), ("gastos", None)]);
    assert_eq!(proposals(&all_year(&lines)), empty);
}

fn normalized(name: &str) -> String {
    let plain = |c| match c {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' => 'u',
        c => c,
    };
    name.to_lowercase().chars().map(plain).collect()
}

#[test]
fn workbook_ac42_a_part_is_proposed_only_when_the_words_say_it() {
    let start = |name: &'static str| {
        let found = proposals(&all_year(&[heading(name), light()]));
        assert_eq!(found.len(), 1, "{name}");
        found[0].1
    };
    for (name, part) in [
        ("INGRESOS", IN),
        ("Ingresos", IN),
        ("OTROS INGRESOS", IN),
        ("INGRESOS 2026", IN),
        ("HABERES", IN),
        ("SUELDOS", IN),
        ("REMUNERACIONES", IN),
        ("GASTOS", OUT),
        ("GASTOS FIJOS", OUT),
        ("GASTOS DE INVERSIÓN", OUT),
        ("IMPUESTO A LOS INGRESOS", OUT),
        ("EGRESOS", OUT),
        ("AHORRO", SAVED),
        ("AHORRO E INVERSIONES", SAVED),
        ("COMIDA", OUT),
        ("Comida", OUT),
        ("COMIDA Y ASEO", OUT),
        ("TRANSPORTE", OUT),
        ("SUSCRIPCIONES", OUT),
        ("SUBSCRIPCIONES", OUT),
        ("DEUDAS", OUT),
        ("OCIO", OUT),
        ("CUENTAS DEL HOGAR", OUT),
        ("SERVICIOS BÁSICOS", OUT),
        ("NIÑOS", OUT),
        ("PELUQUERÍA", OUT),
        ("VACACIONES", OUT),
    ] {
        assert_eq!(start(name), Some(part), "{name}");
    }
    for name in [
        "PLANTA",
        "DEVOLUCIÓN COMIDA",
        "REEMBOLSO DE GASTOS",
        "DESCUENTOS DE SUELDOS",
        "HABERES Y DESCUENTOS",
        "HABERES MENOS DESCUENTOS",
        "INGRESOS – DESCUENTOS",
        "INGRESOS — DESCUENTOS",
        "INGRESOS Y GASTOS",
        "GASTOS E INGRESOS",
        "INGRESOS / GASTOS",
        "ENTRADAS",
        "ENTRADAS Y SALIDAS",
        "ARRIENDO",
        "OTROS",
        "VARIOS",
        "VARIABLES",
        "COMIDA PERRO",
        "TARJETA 1",
        "CONTROL DE GASTOS",
    ] {
        assert_eq!(start(name), None, "{name}");
    }
    // Twice in a month, even with a word that says it.
    let lines = [heading("GASTOS"), light(), heading("GASTOS"), water()];
    assert_eq!(proposals(&all_year(&lines)), wanted(&[("gastos", None)]));
    let lines = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    let mut sheets = all_year(&lines);
    sheets[4].lines.extend([heading("GASTOS"), water()]);
    let once = wanted(&[("ingresos", Some(IN)), ("gastos", None)]);
    assert_eq!(proposals(&sheets), once);
}

#[test]
fn workbook_ac43_nothing_is_read_without_an_answer_for_each_heading() {
    let changed = Some(ReadError::Refused(Refusal::HeadingsChanged));
    let every = |bytes: &[u8], year| {
        let list = list_of(bytes, year, &HeadingAnswers::new());
        let answers = list.headings.iter();
        let answers = answers.map(|h| (h.key.clone(), Some(h.proposed.unwrap_or(DEPENDS))));
        answers.collect::<HeadingAnswers>()
    };
    let made = [
        files::household_year(SEED),
        files::household_mixed(SEED),
        files::household_template(SEED),
    ];
    let own = with_its_days(&[days_line("", 31, false), pay(), heading("PLANTA"), light()]);
    let mut all: Vec<(Vec<u8>, i16)> = made.map(|file| (file.bytes, file.year)).into();
    all.push((bytes(&own), YEAR));
    let mut removed = 0;
    for (bytes, year) in all {
        let answers = every(&bytes, year);
        assert!(read_exactly(&bytes, year, &answers).is_ok());
        for key in answers.keys() {
            let mut one_less = answers.clone();
            one_less.remove(key);
            let read = read_exactly(&bytes, year, &one_less);
            assert_eq!(read.err(), changed, "{key:?}");
            // Said to be a heading, and not of what.
            one_less.insert(key.clone(), None);
            let read = read_exactly(&bytes, year, &one_less);
            assert_eq!(read.err(), changed, "{key:?}");
            removed += 1;
        }
        // One too many: a name that isn't there, that is a row, or that no amount is under.
        for key in ["viajes inventados", "ocio nunca visto", "saldo"] {
            for answer in [OUT, NOT, DEPENDS] {
                let mut more = answers.clone();
                more.insert(key.into(), Some(answer));
                let read = read_exactly(&bytes, year, &more);
                assert_eq!(read.err(), changed, "{key}");
            }
        }
    }
    // Seven, three and two: the template has nothing under any heading.
    assert_eq!(removed, 12);
    // What no heading has can't be told that it is no heading.
    let answers = as_answers(&[(NONE, NOT), ("planta", OUT)]);
    let read = read_exactly(&bytes(&own), YEAR, &answers);
    assert_eq!(read.err(), changed);
}

/// F200, F201: the list can be stopped before each sheet, like a reading.
#[test]
fn workbook_ac49_listing_the_headings_can_be_stopped() {
    let file = open_bytes(&bytes(&all_year(&[light()])), "xlsx", &mut Spent::default()).unwrap();
    for last in 1..=12 {
        let mut seen = 0;
        let stop = &mut |_| {
            seen += 1;
            match seen == last {
                true => ControlFlow::Break(()),
                false => ControlFlow::Continue(()),
            }
        };
        let none = HeadingAnswers::new();
        let list = file.workbook_headings(YEAR, Currency::CLP, &none, &mut Spent::default(), stop);
        assert_eq!((list.err(), seen), (Some(ReadError::Stopped), last));
    }
}

/// Two names that only differ past the longest description are one label (its rows keep it whole).
#[test]
fn workbook_ac09_a_label_is_no_longer_than_a_description() {
    let long = |end: &str| &*Box::leak(format!("{}{end}", "ñ".repeat(500)).into_boxed_str());
    let on = |name, day| line(name, &[(day, "10")]);
    let sheets = all_year(&[heading("GASTOS"), on(long("a"), 1), on(long("b"), 2)]);
    let read = read(&sheets, &[("gastos", OUT)]);
    assert_eq!(labels(&read), [known(long(""), SheetPart::Expense)]);
    assert_eq!(read.rows.len(), 24);
}

#[test]
fn workbook_ac44_each_answer_does_what_it_says() {
    use SheetPart::{Expense, Income, Savings};
    let sheets = all_year(&[
        heading("INGRESOS"),
        pay(),
        heading("PLANTA"),
        light(),
        heading("COMIDA"),
        water(),
    ]);
    // Its part, in every month, whatever is around it.
    for (answer, part) in [(IN, Income), (OUT, Expense), (SAVED, Savings)] {
        let read = read(&sheets, &[("planta", answer)]);
        let wanted = [
            known("Sueldo inventado", Income),
            known("Luz inventada", part),
            known("Agua imaginaria", Expense),
        ];
        assert_eq!(labels(&read), wanted);
        let sign = if part == Income { 1 } else { -1 };
        assert_eq!(april(&read), Some(1000 + sign * 20 - 30));
        let mut light = read.rows.iter().filter(|r| r.day == 2);
        assert!(light.all(|r| r.amount.unwrap().minor == sign * 20));
    }
    // No heading: its rows are of the one before, and it stays in the list to be changed.
    let of_income = read(&sheets, &[("planta", NOT)]);
    assert!(labels(&of_income).contains(&known("Luz inventada", Income)));
    let after = list_of(&bytes(&sheets), YEAR, &as_answers(&[("planta", NOT)]));
    let seen = after.headings.iter().map(|h| (&*h.key, h.amounts));
    let seen: Vec<_> = seen.collect();
    assert_eq!(seen, [("ingresos", 24), ("planta", 12), ("comida", 12)]);
    // Of the row: no part, and no sign made up.
    let depends = read(&sheets, &[("planta", DEPENDS)]);
    let wanted = [
        known("Sueldo inventado", Income),
        asks("Luz inventada", None),
        known("Agua imaginaria", Expense),
    ];
    assert_eq!(labels(&depends), wanted);
    let shown = depends.rows.iter().filter(|r| r.day == 2);
    let shown: Vec<_> = shown.map(|r| r.amount.unwrap().minor).collect();
    assert_eq!(shown, [20; 12]);

    // It is offered for what can be of both.
    let twice = all_year(&[
        heading("INGRESOS"),
        pay(),
        heading("OTROS"),
        light(),
        heading("GASTOS"),
        water(),
        heading("OTROS"),
        line("Pan ficticio", &[(5, "3")]),
    ]);
    let offered = |sheets: &[Sheet]| {
        let headings = list(sheets).headings.into_iter();
        let offered = headings.filter(|h| h.may_depend);
        offered.map(|h| h.key).collect::<Vec<_>>()
    };
    assert_eq!(offered(&twice), ["otros"]);
    let wanted = ["Luz inventada", "Pan ficticio"];
    assert_eq!(asking(&twice, &[("otros", DEPENDS)]), wanted);
    let alone = with_its_days(&[days_line("", 31, false), pay(), heading("GASTOS"), light()]);
    assert_eq!(offered(&alone), [NONE]);
    assert_eq!(asking(&alone, &[(NONE, DEPENDS)]), ["Sueldo inventado"]);
}

#[test]
fn workbook_ac09_a_label_that_also_depends_on_the_row_is_one_and_asks() {
    use SheetPart::{Expense, Income};
    let twice = |second| {
        all_year(&[
            heading("INGRESOS"),
            pay(),
            heading("COMIDA"),
            line("Otros ficticios", &[(2, "20")]),
            heading(second),
            line("Otros ficticios", &[(3, "30")]),
        ])
    };
    // Two headings of one part are one label; of two, two.
    let of_one = labels(&read(&twice("PLANTA"), &[("planta", OUT)]));
    let pay = || known("Sueldo inventado", Income);
    assert_eq!(of_one, [pay(), known("Otros ficticios", Expense)]);
    let of_two = labels(&read(&twice("PLANTA"), &[("planta", IN)]));
    let both = [
        pay(),
        known("Otros ficticios", Expense),
        known("Otros ficticios", Income),
    ];
    assert_eq!(of_two, both);
    // And one if the other depends on the row, with every amount as the label says.
    let read = read(&twice("PLANTA"), &[("planta", DEPENDS)]);
    assert_eq!(
        labels(&read),
        [pay(), asks("Otros ficticios", Some(Expense))]
    );
    let amounts = read
        .rows
        .iter()
        .take(3)
        .map(|r| r.amount.map(|a| a.minor))
        .collect::<Vec<_>>();
    assert_eq!(amounts, [Some(1000), Some(-20), Some(-30)]);
}

#[test]
fn workbook_ac13_what_depends_on_the_row_leaves_no_total_to_compare() {
    let sheets = year(|month| {
        let planta = (month < 7).then(|| [heading("PLANTA"), light()]);
        let mut lines = vec![heading("INGRESOS"), pay()];
        lines.extend(planta.into_iter().flatten());
        lines
    });
    let totals = |given| {
        let read = read(&sheets, given);
        let totals = read.sheet_totals.iter().map(|t| t.map(|t| t.minor));
        totals.collect::<Vec<_>>()
    };
    let half = |first| [[first; 6], [Some(1000); 6]].concat();
    assert_eq!(totals(&[("planta", OUT)]), half(Some(980)));
    assert_eq!(totals(&[("planta", IN)]), half(Some(1020)));
    assert_eq!(totals(&[("planta", DEPENDS)]), half(None));
}

#[test]
fn workbook_ac45_what_no_heading_has_is_one_entry_that_starts_empty() {
    let of = |lines: &[Line<'static>]| {
        let headings = list(&all_year(lines)).headings.into_iter();
        let none = headings.filter(|h| h.key == NONE);
        let none = none.map(|h| {
            assert!(h.name.is_none() && h.proposed.is_none() && h.may_depend);
            h.rows.join(", ")
        });
        none.collect::<Vec<_>>()
    };
    // Above the first heading.
    assert_eq!(
        of(&[pay(), heading("GASTOS"), light()]),
        ["Sueldo inventado"]
    );
    // Nothing is without one here.
    let tidy = [heading("INGRESOS"), pay(), heading("GASTOS"), light()];
    assert!(of(&tidy).is_empty());
    // After what closes a section, up to the next heading, and once however many there are.
    let closing = [
        typed("Total ingresos", "1000"),
        heading("TOTAL INGRESOS"),
        line("Subtotal", &[(1, "9")]),
        line("Saldo", &[(1, "7")]),
        typed("Disponible", "7"),
        heading("Sobrante"),
        heading("DIFERENCIA"),
        // Calculated from every row of the section, whatever was saved (F120).
        total("Líquido", "SUM(AG3:AG4)", "1100"),
        total("Líquido", "AG3+AG4", "7"),
        total("LÍQUIDO", "ROUND(SUM(AG3:AG4),0)", "0"),
        // From rows of other sections too (F138).
        total("NETO", "AG3-AG9", "7"),
        // Equal to all of them.
        typed("Todo junto", "1200"),
        line("Entró", &[(1, "1000"), (4, "200")]),
    ];
    for close in closing {
        let name = close.name;
        let bonus = line("Bono ficticio", &[(4, "200")]);
        let first = [heading("INGRESOS"), pay(), bonus, close.clone(), light()];
        assert_eq!(of(&first), ["Luz inventada"], "{name}");
    }
    let lines = [
        heading("INGRESOS"),
        pay(),
        typed("Total ingresos", "1000"),
        light(),
        heading("GASTOS"),
        water(),
        typed("Total gastos", "30"),
        line("Pan", &[(9, "1")]),
    ];
    assert_eq!(of(&lines), ["Luz inventada, Pan"]);
    // One of some of its rows closes nothing, and neither does one of the next heading's.
    for some in [
        total("Servicios", "SUM(AG3:AG3)", "1000"),
        line("Propina", &[(1, "100")]).with(1, Cell::Of("B3*0.1", "100")),
        line("Otra compra", &[(4, "200")]),
    ] {
        let bonus = line("Bono ficticio", &[(4, "200")]);
        let lines = [heading("INGRESOS"), pay(), bonus, some, light()];
        assert!(of(&lines).is_empty());
    }
    // An amount without a name there still has something to be called by.
    let lines = [
        heading("GASTOS"),
        light(),
        typed("Total", "20"),
        line("", &[(5, "3")]),
    ];
    let read = read(&all_year(&lines), &[(NONE, OUT)]);
    assert_eq!(labels(&read)[1].0, "GASTOS");
}

#[test]
fn workbook_ac46_the_other_names_without_amounts_can_be_made_headings() {
    // The names are in the file's order, once, without their remarks.
    let sheets = year(|month| {
        vec![
            heading("INGRESOS"),
            pay(),
            heading("Varios"),
            line("Gas", &[]),
            line("Compras casa", &[]),
            line("Ahorro auto (meta)", &[]),
            light(),
            heading("OCIO"),
            match month {
                3 => line("Cine imaginario", &[(1, "5")]),
                _ => line("Cine imaginario", &[]),
            },
        ]
    });
    assert_eq!(keys(&sheets), ["ingresos", "ocio"]);
    let names = ["Varios", "Gas", "Compras casa", "Ahorro auto"];
    assert_eq!(unused(&sheets), names);
    // Each of them can be one, and then what is under it is its own.
    let made = HeadingAnswers::from_iter([("varios".to_owned(), None)]);
    let after = list_of(&bytes(&sheets), YEAR, &made);
    let found: Vec<_> = after
        .headings
        .iter()
        .map(|h| (&*h.key, h.proposed))
        .collect();
    let wanted_after = [
        ("ingresos", Some(IN)),
        ("varios", None),
        ("ocio", Some(OUT)),
    ];
    assert_eq!(found, wanted_after);
    assert_eq!(after.unused.len(), 3);
    for (key, made) in [
        ("varios", "Varios"),
        ("gas", "Gas"),
        ("ahorro auto", "Ahorro auto"),
    ] {
        let read = read(&sheets, &[(key, OUT)]);
        let light = known("Luz inventada", SheetPart::Expense);
        assert!(labels(&read).contains(&light), "{made}");
    }

    // A total of 0 beside a name in capitals, or that says only a part, when it is a known one.
    let with = |name, total| {
        all_year(&[
            heading("INGRESOS"),
            pay(),
            heading(name).with(TOTAL, total),
            light(),
        ])
    };
    for name in ["GASTOS", "Gastos", "COMIDA", "AHORRO AUTO"] {
        for total in [Cell::Number("0"), Cell::Text("-"), Cell::Formula(None)] {
            let found = proposals(&with(name, total));
            let wanted = wanted(&[("ingresos", Some(IN)), (&normalized(name), None)]);
            assert_eq!(found, wanted, "{name}");
        }
    }
    for name in ["Comida", "ENERO", "SPA FICTICIO", "Gas"] {
        let sheets = with(name, Cell::Number("0"));
        assert_eq!(keys(&sheets), ["ingresos"], "{name}");
        assert_eq!(unused(&sheets), [name]);
        assert!(asking(&sheets, &[]).is_empty(), "{name}");
    }
    // No name is without a word: a heading with nothing under it is there too.
    let lines = [heading("INGRESOS"), pay(), heading("VIAJES")];
    assert_eq!(unused(&all_year(&lines)), ["VIAJES"]);
}

// ─── what still asks ───

#[test]
fn workbook_ac47_only_the_rows_that_the_sheet_does_not_place_ask() {
    let mixed = files::household_mixed(SEED);
    let list = list_of(&mixed.bytes, mixed.year, &HeadingAnswers::new());
    let proposed = list.headings.iter().map(|h| (h.key.clone(), h.proposed));
    let proposed: HeadingAnswers = proposed.collect();
    assert_eq!(proposed.len(), 3);
    let (workbook, _) = read_exactly(&mixed.bytes, mixed.year, &proposed).unwrap();
    assert_eq!(workbook.counts.unsure, 0);

    let pan = || line("Pan ficticio", &[(5, "3")]);
    // Between two rows of a section, whose part everyone knows.
    let among = |row: Line<'static>| {
        let lines = [
            heading("INGRESOS"),
            pay(),
            heading("COMIDA"),
            light(),
            row,
            pan(),
            water(),
        ];
        let sheets = all_year(&lines);
        let closes = keys(&sheets).iter().any(|key| key == NONE);
        let given: Given = if closes { &[(NONE, OUT)] } else { &[] };
        asking(&sheets, given)
    };
    for name in [
        "Total comida",
        "SUBTOTAL",
        "Saldo",
        "Balance del mes",
        "Disponible",
        "Sobrante",
        "Diferencia",
    ] {
        assert_eq!(among(line(name, &[(9, "8")])), [name]);
    }
    // Calculated from others without proof, or the sum of some of them.
    for row in [
        line("Propina", &[]).with(6, Cell::Of("C5*2", "40")),
        line("Comido", &[(3, "30"), (5, "3")]),
        line("Entre todos", &[(1, "1000"), (2, "20")]),
        heading("Sin total").with(9, Cell::Number("8")),
    ] {
        let name = row.name;
        assert_eq!(among(row), [name]);
    }
    // Ordinary ones, the same price and the same two days included (F143).
    assert!(among(line("Otra compra", &[(5, "3")])).is_empty());
    let there = |name| line(name, &[(1, "8"), (2, "8")]);
    let lines = [heading("COMIDA"), there("Ida"), there("Vuelta"), water()];
    assert_eq!(asking(&all_year(&lines), &[]), ["Vuelta"]);

    // Above the days.
    let lines = [
        heading("INGRESOS"),
        pay(),
        days_line("GASTOS", 31, false),
        light(),
    ];
    let above = with_its_days(&lines);
    assert_eq!(asking(&above, &[]), ["Sueldo inventado"]);

    // Under income in some months and under expenses in others (F119).
    let sheets = year(|month| {
        let mut lines = vec![heading("INGRESOS"), pay(), heading("GASTOS"), light()];
        if month == 4 {
            lines.remove(2);
        }
        lines
    });
    let both = ["Luz inventada", "Luz inventada"];
    assert_eq!(asking(&sheets, &[]), both);
    // Under both in the same months it is two labels, and nobody asks.
    let lines = [
        heading("INGRESOS"),
        light(),
        pay(),
        heading("GASTOS"),
        light(),
    ];
    assert!(asking(&all_year(&lines), &[]).is_empty());

    // A heading's own amount (F116), and not what is under it.
    let sheets = year(|month| {
        let own = line("GASTOS", &[(9, "5")]);
        let gastos = if month == 7 { own } else { heading("GASTOS") };
        vec![heading("INGRESOS"), pay(), gastos, light(), water()]
    });
    let labels = labels(&read(&sheets, &[]));
    let wanted = [
        known("Sueldo inventado", SheetPart::Income),
        known("Luz inventada", SheetPart::Expense),
        known("Agua imaginaria", SheetPart::Expense),
        asks("GASTOS", Some(SheetPart::Expense)),
    ];
    assert_eq!(sorted(labels), sorted(wanted.to_vec()));
}

fn sorted(mut labels: Vec<Label>) -> Vec<Label> {
    labels.sort_by(|a, b| a.0.cmp(&b.0));
    labels
}

#[test]
fn workbook_ac48_nothing_is_lost_without_a_word() {
    // Money that says no day (F133).
    let lines = [
        heading("INGRESOS"),
        pay(),
        typed("Bono ficticio", "500"),
        heading("GASTOS"),
        light(),
        typed("Arriendo ficticio", "500"),
        typed("Total gastos", "520"),
    ];
    let counts = read(&all_year(&lines), &[]).counts;
    assert_eq!((counts.only_total, counts.sums), (24, 12));

    // What has digits above the days (F134).
    let above = |cell| {
        let sheets = with_its_days(&[
            heading("Dólares").with(5, cell),
            days_line("GASTOS", 31, false),
            light(),
        ]);
        let answers: Given = match keys(&sheets).iter().any(|key| key == NONE) {
            true => &[(NONE, OUT)],
            false => &[],
        };
        let read = read(&sheets, answers);
        let bad = read.rows.iter().filter(|r| !r.issues.is_empty()).count();
        (read.rows.len(), bad)
    };
    assert_eq!(above(Cell::Text("US$ 900")), (24, 12));
    for title in ["Junio 2026", "Semana 1", "Resumen", "-"] {
        assert_eq!(above(Cell::Text(title)), (12, 0), "{title}");
    }
    // The year of a title doesn't hide what is beside it.
    let lines = [
        heading("Planilla")
            .with(3, Cell::Number("2026"))
            .with(5, Cell::Formula(None)),
        days_line("GASTOS", 31, false),
        light(),
    ];
    let read_title = read(&with_its_days(&lines), &[(NONE, OUT)]);
    assert!(read_title.rows.iter().any(|row| !row.issues.is_empty()));

    // After the last day that the row of days says: the month has it, or not.
    let after = |month: usize, last, cell| {
        let mut sheets = only(month, &[]);
        sheets[month].has_days = false;
        let light = light().with(31, cell);
        sheets[month].lines = vec![days_line("GASTOS", last, false), light];
        let read = read(&sheets, &[]);
        let bad = read.rows.iter().filter(|r| !r.issues.is_empty());
        bad.map(|r| (r.day, r.date.is_some())).collect::<Vec<_>>()
    };
    let paid = Cell::Text("15.000 pagado");
    assert_eq!(after(1, 30, paid), [(31, true)]);
    assert_eq!(after(4, 30, paid), [(31, false)]);
    assert_eq!(after(4, 30, Cell::Number("77")), [(31, false)]);
    assert_eq!(after(4, 30, Cell::Text("pagado")), []);

    // A dash or a 0 on a day doesn't hide the formula of a total (F140).
    for nothing in [Cell::Text("-"), Cell::Number("0")] {
        let sum = total("Servicios", "SUM(AG3:AG3)", "20").with(1, nothing);
        let lines = [heading("GASTOS"), light(), water(), sum];
        let read = read(&all_year(&lines), &[]);
        assert_eq!((april(&read), read.counts.sums), (Some(-50), 12));
    }
}

/// A formula is kept once for each cell that copies it, and a name is looked at word by word.
#[test]
fn workbook_ac15_long_formulas_and_long_names_are_no_work() {
    let start = std::time::Instant::now();
    let long = "$C$1*".repeat(9_000)
        + &(1..3_000)
            .map(|n| format!("B{}*", n * 2))
            .collect::<String>();
    let mut lines = vec![heading("GASTOS")];
    lines.push(line("Primera ficticia", &[(1, "10")]).with(2, Cell::Of("x", "7")));
    let copy = line("Copia ficticia", &[(1, "10")]).with(2, Cell::Of("y", "7"));
    lines.extend(std::iter::repeat_n(copy, 9_000));
    let mut parts = parts(&only(4, &lines));
    let april = "xl/worksheets/month5.xml";
    let xml = parts[april].replace(
        "<f>x</f>",
        &format!("<f t=\"shared\" ref=\"C3:C9003\" si=\"0\">{long}1</f>"),
    );
    let xml = xml.replace("<f>y</f>", "<f t=\"shared\" si=\"0\"/>");
    parts.insert(april.into(), xml);
    let bytes = zipped(&parts);
    let answers = as_answers(&[("gastos", OUT), (NONE, OUT)]);
    let read = read_exactly(&bytes, YEAR, &answers).expect("a workbook").0;
    assert_eq!(read.rows.len(), 18_002);

    let words = "GASTOS ".repeat(14_000);
    let many = year(|_| vec![heading(&words), light()]);
    let list = list_of(&super::bytes(&many), YEAR, &HeadingAnswers::new());
    assert_eq!(list.headings[0].proposed, Some(OUT));
    assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
}

// ─── the probe ───

#[test]
fn workbook_ac17_the_probe_counts_the_headings_and_what_asks() {
    let sheets = year(|month| {
        let mut lines = vec![
            heading("INGRESOS"),
            pay(),
            heading("Saldo secreto"),
            light(),
            heading("OTROS"),
            water(),
            line("Regalo secreto", &[]),
            heading("COMIDA"),
            line("Feria secreta", &[(2, "7")]),
        ];
        if month == 4 {
            lines.extend([heading("OTROS"), line("Pan secreto", &[(9, "1")])]);
        }
        lines
    });
    let (said, is_ok) = probe("headings", &bytes(&sheets), &["2026"]);
    assert!(is_ok, "{said}");
    for wanted in [
        "headings: 4, starting empty: 2, twice in a month: 1\n",
        "names without amounts: 1\n",
        "labels to ask about: 3\n",
        "months without a total to compare: 12\n",
        "totals: 0 of 12 match\n",
    ] {
        assert!(said.contains(wanted), "{wanted}{said}");
    }
    assert!(!said.to_lowercase().contains("secret"), "{said}");
}
