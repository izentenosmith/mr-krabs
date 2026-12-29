//! What a file leaves to the user, and which of its lines are read together (DEC-541).

use mrk_fixtures as files;
use mrk_import::statement::*;
use mrk_money::Currency;
use pretty_assertions::assert_eq;

use crate::support::*;

fn draft(csv: &str) -> MappingDraft {
    let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
    file.suggest().expect(csv)
}

/// Cargo in the third column and abono in the fourth.
const TWO: AmountColumns = AmountColumns::DebitCredit {
    debit: 2,
    credit: 3,
};

fn read_with(csv: &str, mapping: &Mapping) -> Statement {
    read(csv.as_bytes(), "csv", mapping, Currency::CLP).expect(csv)
}

/// Line, amount and issues of each row, read as suggested with cargo and abono.
fn rows(csv: &str) -> Vec<(u32, Option<i64>, Vec<IssueCode>)> {
    let mapping = answered(draft(csv), TWO, DateFormat::DayMonthYear).expect(csv);
    seen_in(&read_with(csv, &mapping))
}

fn seen_in(statement: &Statement) -> Vec<(u32, Option<i64>, Vec<IssueCode>)> {
    let codes = |r: &StatementRow| r.issues.iter().map(|i| i.code).collect();
    let rows = statement.rows.iter();
    rows.map(|r| (r.line, r.amount.map(|m| m.minor), codes(r)))
        .collect()
}

const TITLES: &str = "Fecha;Descripción;Cargo;Abono\n";
const MOVEMENTS: &str = "13/12/2026;Tienda Ficticia;5.990;\n14/12/2026;Sueldo;;7.000\n";

#[test]
fn ac14_the_amount_and_its_sign_are_never_suggested() {
    for csv in [
        format!("{TITLES}{MOVEMENTS}"),
        "Fecha;Descripción;Cuotas;Monto\n13/11/2026;Supermercado;;25.000\n\
         14/11/2026;Farmacia;;8.000\n15/11/2026;Devolución tienda;01/03;-30.000\n"
            .into(),
        "Fecha;Descripción;Cuotas;Monto;Saldo\n13/11/2026;Tienda;03/12;10.000;110.000\n\
         14/11/2026;Farmacia;;5.000;115.000\n"
            .into(),
        "Fecha;Descripción;Monto;Saldo\n13/11/2026;Tienda;-10;90\n14/11/2026;Cine;-20;70\n".into(),
        "13/12/2026;Tienda Ficticia;-5.990;94.010\n14/12/2026;Cine Ficticio;-1.000;93.010\n".into(),
    ] {
        let draft = draft(&csv);
        assert_eq!(draft.amount, None, "{csv}");
        assert!(draft.complete().is_none());
        assert!(draft.date.is_some() && draft.description.is_some(), "{csv}");
    }
}

#[test]
fn ac14_the_other_columns_are_suggested_by_their_titles() {
    let columns = |csv: &str| {
        let d = draft(csv);
        (d.date, d.description, d.installment, d.category, d.balance)
    };
    assert_eq!(
        columns(
            "FECHA;Comercio;Categoría;Cuotas; Monto ;Saldo\n\
             13/12/2026;Tienda Ficticia;Hogar;03/12;5.990;10\n"
        ),
        (Some(0), Some(1), Some(3), Some(2), Some(5))
    );
    assert_eq!(
        columns("Date,Details,Amount,Balance\n12/13/2026,Fictional Shop,-12.50,87.50\n"),
        (Some(0), Some(1), None, None, Some(3))
    );
    // Two of a kind say nothing, and a longer title says something else.
    for title in ["Saldo;Saldo", "Saldo anterior;Saldo final"] {
        let csv = format!("Fecha;Detalle;Monto;{title}\n13/12/2026;Tienda;-10;90;900\n");
        assert_eq!(draft(&csv).balance, None, "{title}");
    }
}

#[test]
fn ac21_a_date_that_fits_two_formats_leaves_the_format_to_the_user() {
    let format = |dates: &[&str]| {
        let lines: String = dates.iter().map(|d| format!("{d};Tienda;-10\n")).collect();
        draft(&format!("Fecha;Detalle;Monto\n{lines}")).date_format
    };
    assert_eq!(format(&["11/05/2026", "12/03/2026"]), None);
    assert_eq!(format(&["11/05/2026", "11/11/2026"]), None);
    // Two digits of a year are a day too.
    assert_eq!(format(&["13/12/26"]), None);
    // One date is enough to tell, and one that reads the same in both asks nothing.
    let day_first = Some(DateFormat::DayMonthYear);
    assert_eq!(format(&["11/05/2026", "13/05/2026"]), day_first);
    assert_eq!(format(&["11/11/2026"]), day_first);
    let month_first = Some(DateFormat::MonthDayYear);
    assert_eq!(format(&["11/05/2026", "11/13/2026"]), month_first);
    let year_first = Some(DateFormat::YearMonthDay);
    assert_eq!(format(&["2026-05-11"]), year_first);
    // As many read one way as the other, and none reads all of them.
    assert_eq!(format(&["13/05/2026", "05/14/2026"]), None);
    // A date above the titles is not one of the movements.
    let heading = "30/11/2026;Cartola Ficticia\n";
    let csv = format!("{heading}Fecha;Detalle;Monto\n11/05/2026;Tienda;-10\n");
    assert_eq!(draft(&csv).date_format, None);
}

#[test]
fn ac21_a_date_of_the_spreadsheet_settles_no_doubt_of_a_text() {
    let file = |text: &str| {
        let cells = |r: u32, date: &str| {
            format!(
                "<row r=\"{r}\">{date}<c r=\"B{r}\" t=\"inlineStr\"><is><t>Tienda</t></is></c>\
                 <c r=\"C{r}\"><v>-990</v></c></row>"
            )
        };
        let own = "<c r=\"A1\" s=\"1\"><v>46153</v></c>";
        let text = format!("<c r=\"A2\" t=\"inlineStr\"><is><t>{text}</t></is></c>");
        crate::hostile::workbook_of(&[("Hoja", &(cells(1, own) + &cells(2, &text)))])
    };
    let format = |text: &str| {
        let bytes = file(text);
        let file = open_bytes(&bytes, "xlsx", &mut Spent::default()).unwrap();
        file.suggest().unwrap().date_format
    };
    assert_eq!(format("11/05/2026"), None);
    assert_eq!(format("11/13/2026"), Some(DateFormat::MonthDayYear));
}

#[test]
fn ac21_the_dates_of_a_spreadsheet_ask_nothing() {
    let layout = layout(&fixture("account-xlsx"));
    let movements: Vec<_> = files::movements(SEED, 40, layout.currency)
        .into_iter()
        .filter(|m| m.date.day() <= 12)
        .collect();
    assert!(movements.len() > 3);
    let bytes = files::statement(layout, &movements).bytes;
    let file = open_bytes(&bytes, "xlsx", &mut Spent::default()).unwrap();
    let format = file.suggest().unwrap().date_format;
    assert_eq!(format, Some(DateFormat::DayMonthYear));
}

#[test]
fn ac13_a_section_whose_dates_cannot_be_read_stays_as_bad_rows() {
    let pending = "Pendiente;Supermercado;12.000;\nPendiente;Farmacia;3.000;\n";
    let csv = format!("Cartola Ficticia\n{TITLES}{pending}{TITLES}{MOVEMENTS}");
    assert_eq!(draft(&csv).header_row, 2);
    let unread = || vec![IssueCode::DateUnreadable];
    let rows = rows(&csv);
    assert_eq!(rows[0], (3, Some(-12_000), unread()));
    assert_eq!(rows[1], (4, Some(-3_000), unread()));
    assert_eq!(rows[2].0, 5);
    assert_eq!(
        rows[3..],
        [(6, Some(-5_990), vec![]), (7, Some(7_000), vec![])]
    );
    // With its amounts under another title, it is kept above the movements.
    let csv = format!("Fecha;Descripción;Cargo US$;Abono US$\n{pending}{TITLES}{MOVEMENTS}");
    assert_eq!(draft(&csv).header_row, 4);
    let mapping = answered(draft(&csv), TWO, DateFormat::DayMonthYear).unwrap();
    let statement = read_with(&csv, &mapping);
    let seen = seen_in(&statement);
    assert_eq!(seen[0], (2, Some(-12_000), unread()));
    assert_eq!(seen[1], (3, Some(-3_000), unread()));
    assert!(statement.rows[0].is_skipped && statement.rows[1].is_skipped);
    assert_eq!(seen.len(), 4);
    // And with titles that nobody knows.
    let titles = "Día;Lugar;Gasto;Ingreso\n";
    let csv = format!("{titles}{pending}{titles}{MOVEMENTS}");
    assert_eq!(draft(&csv).header_row, 1);
    // The larger section may be the second. One whose dates are read is kept line by line.
    let one = "13/12/2026;Tienda Ficticia;5.990;\n";
    let csv = format!("{TITLES}{one}{TITLES}{MOVEMENTS}");
    assert_eq!(draft(&csv).header_row, 1);
    // With another title over its descriptions.
    for (section, header_row) in [(pending, 4), (one, 3)] {
        let csv = format!("Fecha;Comercio;Cargo;Abono\n{section}{TITLES}{MOVEMENTS}");
        assert_eq!(draft(&csv).header_row, header_row, "{csv}");
    }
}

#[test]
fn ac14_the_titles_are_those_of_the_movements_and_not_of_a_summary() {
    for (summary, header_row) in [
        (
            "Cartola Ficticia\nFecha corte;Cuenta;Total cargos;Total abonos\n\
             31/12/2026;Cuenta Vista;6.990;7.000\n",
            4,
        ),
        ("Fecha;Saldo;Total\n31/12/2026;100.010;6.990\n", 3),
        ("Detalle;Saldo;Cupo\nNacional;100.010;500.000\n", 3),
        ("Cartola Ficticia\n30/12/2026;Persona Imaginaria\n", 3),
    ] {
        let draft = draft(&format!("{summary}{TITLES}{MOVEMENTS}"));
        assert_eq!(draft.header_row, header_row, "{summary}");
        assert_eq!((draft.date, draft.description), (Some(0), Some(1)));
    }
}

#[test]
fn ac13_the_rows_of_another_table_are_bad_rows() {
    let other = || vec![IssueCode::OtherTable];
    // Its amount isn't read: the column may hold anything there.
    let csv = format!(
        "{TITLES}{MOVEMENTS}Fecha de pago;Detalle;Monto pagado\n\
         15/12/2026;Transferencia;50.000\n16/12/2026;Otra;10;20\n17/12/2026;Vacía\n"
    );
    let seen = rows(&csv);
    assert_eq!(
        seen[..2],
        [(2, Some(-5_990), vec![]), (3, Some(7_000), vec![])]
    );
    assert_eq!((seen[2].0, seen[2].1), (4, None));
    assert_eq!(
        seen[3..],
        [(5, None, other()), (6, None, other()), (7, None, other())]
    );
    let mapping = answered(draft(&csv), TWO, DateFormat::DayMonthYear).unwrap();
    let statement = read_with(&csv, &mapping);
    let issue = &statement.rows[3].issues[0];
    assert_eq!(
        (issue.field, issue.cell.as_deref(), issue.is_charge),
        (Field::Amount, Some("50.000"), None)
    );
    // The preview says the same.
    let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let whole = MappingDraft {
        amount: Some(TWO),
        ..file.suggest().unwrap()
    };
    let head = file.head(&whole, Currency::CLP, 21, &mut Spent::default());
    assert!(head.unwrap().rows == statement.rows);
    // As far as it shows, and with nothing skipped while no date is read.
    let head = |draft: &MappingDraft, last| {
        let head = file.head(draft, Currency::CLP, last, &mut Spent::default());
        let rows = head.unwrap().rows.into_iter();
        rows.map(|r| (r.line, r.is_skipped)).collect::<Vec<_>>()
    };
    assert_eq!(head(&whole, 4), [(2, false), (3, false), (4, true)]);
    let unread = MappingDraft {
        date_format: Some(DateFormat::YearMonthDay),
        ..whole.clone()
    };
    assert_eq!(head(&unread, 3), [(2, false), (3, false)]);
}

#[test]
fn ac13_the_same_titles_again_are_the_same_table() {
    // In each page, whatever their case and spaces.
    let again = TITLES.to_uppercase().replace(';', " ; ");
    let csv = format!("{TITLES}{MOVEMENTS}{again}{MOVEMENTS}");
    let seen = rows(&csv);
    assert_eq!(seen.len(), 5);
    assert!(seen.iter().all(|r| !r.2.contains(&IssueCode::OtherTable)));
    // One title more is another table.
    let wider = "Fecha;Descripción;Cargo;Abono;Moneda\n";
    let csv = format!("{TITLES}{MOVEMENTS}{MOVEMENTS}{wider}{MOVEMENTS}");
    assert_eq!(rows(&csv)[5].2, [IssueCode::OtherTable]);
    // After another table, they are the file's own again.
    let csv = format!("{TITLES}{MOVEMENTS}Fecha;Detalle;Pago\n{MOVEMENTS}{TITLES}{MOVEMENTS}");
    let others: Vec<u32> = rows(&csv)
        .iter()
        .filter(|r| r.2.contains(&IssueCode::OtherTable))
        .map(|r| r.0)
        .collect();
    assert_eq!(others, [5, 6]);
}

#[test]
fn ac13_what_is_no_titles_starts_no_table() {
    for line in [
        "Movimientos internacionales",
        "Pendiente;Supermercado;12.000;",
        ";Compra;sin fecha;",
        "15/12/2026;Compra;sin monto;",
        "Total;12.000",
        // Two texts, a text with a date, and a text with an amount.
        "Pendiente;Compra",
        "Pendiente;Compra;13/12/2026",
        "13/12/2026;Compra;Ciudad Ficticia",
    ] {
        let csv = format!("{TITLES}{MOVEMENTS}{line}\n{MOVEMENTS}");
        let seen = rows(&csv);
        let is_other = |r: &(u32, _, Vec<IssueCode>)| r.2.contains(&IssueCode::OtherTable);
        assert!(!seen.iter().any(is_other), "{line}");
    }
}

#[test]
fn ac27_a_saved_format_marks_another_table_too() {
    let first = format!("{TITLES}{MOVEMENTS}");
    let file = open_bytes(first.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let saved = answered(draft(&first), TWO, DateFormat::DayMonthYear).unwrap();
    let titles = file.titles(&saved, &mut Spent::default()).unwrap();
    let next = format!("{first}Fecha;Detalle;Monto US$;\n15/12/2026;Hotel;45;\n");
    let file = open_bytes(next.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let found = file.locate(&saved, &titles, &mut Spent::default()).unwrap();
    let seen = seen_in(&read_with(&next, &found));
    assert_eq!(seen[3], (5, None, vec![IssueCode::OtherTable]));
    // Also in a month without movements, right below the file's own titles.
    let next = format!("{TITLES}Fecha;Detalle;Monto US$;\n15/12/2026;Hotel;45;\n");
    let seen = seen_in(&read_with(&next, &saved));
    assert_eq!(seen[1], (3, None, vec![IssueCode::OtherTable]));
}

#[test]
fn ac01_another_table_gives_no_closing_balance() {
    let csv = "Fecha;Detalle;Monto;Saldo\n13/12/2026;Tienda Ficticia;-10;90\n\
               Fecha;Detalle;Pago;Deuda\n14/12/2026;Pago;50;4.000\n";
    let mapping = usual(draft(csv)).unwrap();
    assert_eq!(read_with(csv, &mapping).closing_balance, None);
}

#[test]
fn ac01_a_last_date_that_cannot_be_read_leaves_no_closing_balance() {
    let closing = |last: &str| {
        let text = format!(
            "Fecha;Detalle;Monto;Saldo\n03/12/2026;Tienda Ficticia;-10;90\n\
             04/12/2026;Cine Ficticio;-20;70\n{last}\n"
        );
        let mapping = usual(draft(&text)).unwrap();
        read_with(&text, &mapping).closing_balance.map(|m| m.minor)
    };
    assert_eq!(closing("05-dic-2026;Sueldo;50;120"), None);
    assert_eq!(closing("Total;;-30;70"), Some(70));
    assert_eq!(closing(";Total;-30;70"), Some(70));
}

const SUMMARY: &str = "Fecha;Detalle;Saldo\n14/12/2026;Saldo final;93.010\n";

#[test]
fn ac14_the_titles_with_the_most_movements_win_whatever_they_say() {
    // Only one of its titles is known, and all the summary's are.
    let titles = "Fecha operación;Descripción;Cargo;Abono\n";
    assert_eq!(
        draft(&format!("{titles}{MOVEMENTS}{SUMMARY}")).header_row,
        1
    );
    assert_eq!(
        draft(&format!("{SUMMARY}{titles}{MOVEMENTS}")).header_row,
        3
    );
    // And none is.
    let titles = "Día;Lugar;Gasto;Ingreso\n";
    assert_eq!(
        draft(&format!("{titles}{MOVEMENTS}{SUMMARY}")).header_row,
        1
    );
    // Another table without a title over its dates adds nothing to the summary's, and a second
    // line of titles takes nothing from the file's.
    let other = ";Detalle;Monto US$;Saldo US$\n15/12/2026;Hotel;45;\n16/12/2026;Taxi;9;\n";
    let csv = format!("{SUMMARY}{other}{TITLES}{MOVEMENTS}");
    assert_eq!(draft(&csv).header_row, 6);
    let second = ";del comercio;en pesos;en pesos\n";
    let csv = format!("{TITLES}{second}{MOVEMENTS}{SUMMARY}");
    assert_eq!(draft(&csv).header_row, 1);
    // A summary with the same title over its date.
    let summary = "Fecha;Cuenta;Total\n31/12/2026;Cuenta Vista;6.990\n";
    assert_eq!(
        draft(&format!("{summary}{TITLES}{MOVEMENTS}")).header_row,
        3
    );
    // A line with three texts among the movements is no titles.
    let text = "Pendiente;Compra;Ciudad Ficticia\n";
    let csv = format!("{TITLES}{MOVEMENTS}{text}{MOVEMENTS}{MOVEMENTS}");
    assert_eq!(draft(&csv).header_row, 1);
}

#[test]
fn ac14_a_column_titled_as_the_date_is_the_date() {
    let csv = "Fecha;Vencimiento;Descripción;Monto\nPendiente;13/01/2027;Tienda;-10\n\
               14/12/2026;14/01/2027;Cine;-20\n";
    let suggested = draft(csv);
    assert_eq!((suggested.header_row, suggested.date), (1, Some(0)));
    let charges = ChargeSign::Negative;
    let amount = AmountColumns::Single { column: 3, charges };
    let mapping = answered(suggested, amount, DateFormat::DayMonthYear).unwrap();
    let seen = seen_in(&read_with(csv, &mapping));
    assert_eq!(seen[0], (2, Some(-10), vec![IssueCode::DateUnreadable]));
    // With nothing below that title, the dates are where they are.
    let csv = "Fecha;Fecha contable;Descripción;Monto\n;13/12/2026;Tienda;-10\n";
    assert_eq!(draft(csv).date, Some(1));
}

#[test]
fn ac13_another_table_may_have_no_title_over_its_dates() {
    let csv = format!("{TITLES}{MOVEMENTS};Detalle;Monto US$;Saldo US$\n15/12/2026;Hotel;45;\n");
    let seen = rows(&csv);
    assert_eq!(seen[3], (5, None, vec![IssueCode::OtherTable]));
    // Right below the titles, it is their second line.
    let csv = format!("{TITLES};del comercio;en pesos;en pesos\n{MOVEMENTS}");
    let seen = rows(&csv);
    assert_eq!(
        seen[1..],
        [(3, Some(-5_990), vec![]), (4, Some(7_000), vec![])]
    );
}

#[test]
fn ac13_the_rows_of_another_table_wait_for_the_user() {
    let main = "Fecha;Detalle;Monto;Saldo\n03/12/2026;Tienda;-10;90\n04/12/2026;Cine;-20;70\n";
    let read_it = |other: &str| {
        let csv = format!("{main}Total;;-30;\n{other}");
        let mapping = usual(draft(&csv)).unwrap();
        read_with(&csv, &mapping)
    };
    for other in [
        "Fecha;Comercio;Pago;Saldo\n05-dic-2026;Sueldo;50;120\n",
        "Comercio;Fecha;Pago;Saldo\nSueldo;05/12/2026;50;120\n",
        "Fecha;Comercio;Pago;Saldo\n05/12/2026;Sueldo;50;120\n",
        "Fecha;Comercio;Pago;Saldo\n01/12/2026;Sueldo;50;120\n",
    ] {
        let statement = read_it(other);
        let skipped: Vec<u32> = statement
            .rows
            .iter()
            .filter(|r| r.is_skipped)
            .map(|r| r.line)
            .collect();
        // The total and the titles are closing lines, and the row isn't.
        assert_eq!(skipped, [4, 5], "{other}");
        assert_eq!(statement.closing_balance, None, "{other}");
    }
    assert_eq!(read_it("").closing_balance.map(|m| m.minor), Some(70));
}

#[test]
fn ac13_a_dated_amount_above_the_titles_arrives_skipped() {
    let above = "Cartola Ficticia;al;31/12/2026\n31/12/2026;Cuenta Vista;6.990;\n\
                 31/12/2026;Persona Imaginaria\n30/12/2026;Dos;10;20\n";
    let csv = format!("{above}{TITLES}{MOVEMENTS}");
    let mapping = answered(draft(&csv), TWO, DateFormat::DayMonthYear).unwrap();
    assert_eq!(mapping.header_row, 5);
    let statement = read_with(&csv, &mapping);
    let both = vec![IssueCode::BothAmounts, IssueCode::BothAmounts];
    assert_eq!(
        seen_in(&statement),
        [
            (2, Some(-6_990), vec![]),
            (4, None, both),
            (6, Some(-5_990), vec![]),
            (7, Some(7_000), vec![]),
        ]
    );
    let skipped: Vec<bool> = statement.rows.iter().map(|r| r.is_skipped).collect();
    assert_eq!(skipped, [true, true, false, false]);
    // The preview has them too, once the amount is chosen.
    let file = open_bytes(csv.as_bytes(), "csv", &mut Spent::default()).unwrap();
    let whole = MappingDraft {
        amount: Some(TWO),
        ..file.suggest().unwrap()
    };
    let head = file.head(&whole, Currency::CLP, 25, &mut Spent::default());
    assert!(head.unwrap().rows == statement.rows);
    // Without a date, whatever has an amount below other titles (DEC-545).
    let above = "Cuenta;Titular;Cupo\nCuenta Vista;Persona Imaginaria;500.000\nTotal;;9\n";
    let csv = format!("Vista;Persona Imaginaria;1\n{above}{TITLES}{MOVEMENTS}");
    let seen = rows(&csv);
    assert_eq!((seen.len(), seen[0].0, seen[1].0), (4, 3, 4));
    // Another format of date than the chosen one is still a date.
    let csv = format!("2026-12-31;Cuenta Vista;6.990;\n{TITLES}{MOVEMENTS}");
    let seen = rows(&csv);
    assert_eq!(seen[0], (1, Some(-6_990), vec![IssueCode::DateUnreadable]));
}

#[test]
fn ac01_a_movement_above_the_titles_leaves_no_closing_balance() {
    let csv = "31/12/2026;Compra;-5;65\nFecha;Detalle;Monto;Saldo\n03/12/2026;Tienda;-10;90\n\
               04/12/2026;Cine;-20;70\n";
    let mapping = usual(draft(csv)).unwrap();
    assert_eq!(read_with(csv, &mapping).closing_balance, None);
}

/// Line, whether it arrives skipped, and its issues.
type Arriving = (u32, bool, Vec<IssueCode>);

/// The rows and the closing balance.
fn arriving(csv: &str) -> (Vec<Arriving>, Option<i64>) {
    let mapping = usual(draft(csv)).expect(csv);
    let statement = read_with(csv, &mapping);
    let codes = |r: &StatementRow| r.issues.iter().map(|i| i.code).collect();
    let rows = statement.rows.iter();
    (
        rows.map(|r| (r.line, r.is_skipped, codes(r))).collect(),
        statement.closing_balance.map(|m| m.minor),
    )
}

#[test]
fn ac13_a_last_movement_without_its_date_waits_for_the_user() {
    const DAYS: &str = "Fecha;Detalle;Monto;Saldo\n13/12/2026;Tienda;-10;90\n;Cine;-20;70\n\
                        14/12/2026;Farmacia;-5;65\n";
    let undated = || vec![IssueCode::DateMissing];
    // The date is written once a day.
    let (rows, closing) = arriving(&format!("{DAYS};Panadería;-15;50\n"));
    assert_eq!(rows[3], (5, false, undated()));
    assert_eq!(closing, None);
    // One of them may leave the balance as it was.
    let (rows, closing) = arriving(&format!("{DAYS};Panadería;-15;50\n;Devolución;15;65\n"));
    assert_eq!(rows[3..], [(5, false, undated()), (6, false, undated())]);
    assert_eq!(closing, None);
    // A total that repeats the balance is a closing line, and so is one without a balance.
    for total in [";Total;-35;65\n", ";Total;-35;\n"] {
        let (rows, closing) = arriving(&format!("{DAYS}{total}"));
        assert_eq!(rows[3], (5, true, undated()), "{total}");
        assert_eq!(closing, Some(65), "{total}");
    }
    // The newest first.
    let newest = "Fecha;Detalle;Monto;Saldo\n14/12/2026;Farmacia;-5;50\n;Panadería;-15;55\n\
                  13/12/2026;Tienda;-10;70\n;Cine;-20;80\n";
    let (rows, _) = arriving(newest);
    assert_eq!(rows[3], (5, false, undated()));
    // The newest day first, and each day in its own order.
    let days = "Fecha;Detalle;Monto;Saldo\n14/12/2026;Farmacia;-5;65\n;Panadería;-15;50\n\
                13/12/2026;Tienda;-10;70\n";
    assert_eq!(arriving(days).1, Some(50));
}

#[test]
fn ac13_two_lines_of_titles_may_come_again_in_each_page() {
    let movements = "13/12/2026;13/12/2026;Tienda;-100\n14/12/2026;14/12/2026;Cine;-101\n";
    let first = "Fecha;Fecha;Descripción;Monto\n";
    for second in [
        "operación;cargo;del comercio;en $\n",
        "(dd/mm/aaaa);;($);($)\n",
    ] {
        let titles = format!("{first}{second}");
        let csv = format!("{titles}{movements}{titles}{movements}{movements}");
        let suggested = draft(&csv);
        assert_eq!(suggested.header_row, 2, "{second}");
        let charges = ChargeSign::Negative;
        let amount = AmountColumns::Single { column: 3, charges };
        let mapping = answered(suggested, amount, DateFormat::DayMonthYear).unwrap();
        let statement = read_with(&csv, &mapping);
        let sure = statement.rows.iter().filter(|r| r.issues.is_empty());
        let sure: Vec<u32> = sure.map(|r| r.line).collect();
        assert_eq!(sure, [3, 4, 7, 8, 9, 10], "{second}");
    }
}

#[test]
fn ac14_two_lines_of_titles_win_below_a_dated_amount() {
    let second = "operación;del comercio;en pesos;en pesos\n";
    for above in [SUMMARY, "31/12/2026;Cupo;500.000\n"] {
        let csv = format!("{above}{TITLES}{second}{MOVEMENTS}");
        let header = u32::try_from(above.lines().count()).unwrap() + 2;
        assert_eq!(draft(&csv).header_row, header, "{above}");
        assert_eq!(
            rows(&csv)[1..],
            [
                (header + 1, Some(-5_990), vec![]),
                (header + 2, Some(7_000), vec![])
            ],
            "{above}"
        );
    }
}

#[test]
fn ac14_movements_without_their_date_count_for_their_titles() {
    let days = "Fecha;Descripción;Cargo;Abono;Saldo\n13/12/2026;Tienda;10;;90\n;Cine;20;;70\n\
                ;Farmacia;5;;65\n";
    let balances = "Fecha;Detalle;Saldo\n01/12/2026;Saldo inicial;100\n31/12/2026;Saldo final;65\n";
    assert_eq!(draft(&format!("{days}{balances}")).header_row, 1);
    // Amounts without any date are no movements.
    let limits = "Fecha;Cuenta;Cupo\n;Vista;1\n;Dos;2\n;Tres;3\n31/12/2026;Cuatro;4\n";
    assert_eq!(draft(&format!("{limits}{TITLES}{MOVEMENTS}")).header_row, 6);
}

#[test]
fn ac14_a_second_line_of_titles_ends_no_table_in_any_page() {
    let page = format!("{TITLES};del comercio;en pesos;en pesos\n{MOVEMENTS}");
    let summary = "Fecha;Detalle;Saldo\n01/12/2026;Saldo inicial;100\n\
                   30/12/2026;Saldo;80\n31/12/2026;Saldo final;65\n";
    assert_eq!(draft(&format!("{page}{page}{summary}")).header_row, 1);
}

#[test]
fn ac13_two_dates_in_a_cell_are_no_date() {
    for dates in [
        "01/12/2026 al 31/12/2026",
        "01/12/2026 - 31/12/2026",
        "01/12/2026 al 31/12",
        "01-12-2026 (31-12-2026)",
        "01.12.2026 al 31.12.2026",
    ] {
        let csv = format!("{TITLES}{MOVEMENTS}{dates};Total del período;303;\n");
        let mapping = answered(draft(&csv), TWO, DateFormat::DayMonthYear).unwrap();
        let last = &read_with(&csv, &mapping).rows[2];
        assert_eq!((last.date, last.is_skipped), (None, true), "{dates}");
        assert_eq!(last.issues[0].code, IssueCode::DateUnreadable, "{dates}");
        // Nor is it a title, so what comes after is still of the file's table.
        let period = format!("{dates};Cuenta Vista;Página dos\n");
        let seen = rows(&format!("{TITLES}{MOVEMENTS}{period}{MOVEMENTS}"));
        assert_eq!(seen[3], (5, Some(-5_990), vec![]), "{dates}");
    }
    // A time after the date is not another.
    for date in [
        "15/12/2026 10:30",
        "15/12/2026 10.30.15",
        "2026-12-15T10:30:00-03:00",
        "15/12/2026 10:30 GMT-3",
    ] {
        let csv = format!("{TITLES}{date};Tienda;303;\n");
        let format = match date.starts_with("2026") {
            true => DateFormat::YearMonthDay,
            false => DateFormat::DayMonthYear,
        };
        let mapping = answered(draft(&csv), TWO, format).unwrap();
        let read = read_with(&csv, &mapping).rows[0].date;
        assert_eq!(
            read.map(|d| d.to_string()).as_deref(),
            Some("2026-12-15"),
            "{date}"
        );
    }
}

#[test]
fn ac13_whatever_has_an_amount_below_other_titles_arrives_skipped() {
    let other = "Fecha;Comercio;Cargo;Abono\n";
    let main = format!("Fecha;Descripción;Cargo;Abono\n{MOVEMENTS}{MOVEMENTS}");
    for line in [
        "12/12/2026;Super;$ 12.000.-;",
        "12/12/2026;Super;12.000 pesos;",
        "12/12/2026;Super;;#N/A",
        "12-dic;;12.000;",
        "12-dic;4512;12.000;",
        "Pendiente;Super;12.000 pesos;",
    ] {
        let csv = format!("{other}{line}\n{main}");
        let mapping = answered(draft(&csv), TWO, DateFormat::DayMonthYear).unwrap();
        assert_eq!(mapping.header_row, 3, "{line}");
        let rows = read_with(&csv, &mapping).rows;
        assert_eq!(
            (rows[0].line, rows[0].is_skipped, rows.len()),
            (2, true, 5),
            "{line}"
        );
    }
    // Titles are no rows, the second line of them included, nor is a line without an amount.
    let csv = format!("{other}operación;del local;en pesos;en pesos\n12/12/2026;Super;;\n{main}");
    assert_eq!(rows(&csv)[0].0, 5);
}

/// X-559: both were found by the random test below.
#[test]
fn ac14_two_lines_of_titles_win_a_tie_by_what_both_say() {
    const SUMMARY: &str = "Fecha;Cuenta;Total\n31/12/2026;Cuenta Vista;6.990\n";
    const TOTAL: &str = ";Total;12.000;\n";
    let titles = "Fecha;Descripción;Cargo;Abono;Saldo\n\
                  operación;del comercio;en pesos;en pesos;en pesos\n";
    let page = |days: &[u32]| {
        let line =
            |day: &u32| format!("{day:02}/12/2026;Tienda Ficticia;1.000;;{}.000\n", 90 - day);
        titles.to_owned() + &days.iter().map(line).collect::<String>()
    };
    let movements = page(&[2, 3]) + &page(&[4, 5]) + &page(&[6]);
    // The summaries and their totals are as many as the movements.
    for (above, below, own) in [
        (
            [SUMMARY, TOTAL, SUMMARY].concat(),
            [SUMMARY, SUMMARY].concat(),
            [8, 9, 12, 13, 16],
        ),
        (
            [SUMMARY, TOTAL].concat(),
            [SUMMARY, SUMMARY, TOTAL].concat(),
            [6, 7, 10, 11, 14],
        ),
    ] {
        let csv = format!("{above}{movements}{below}");
        let suggested = draft(&csv);
        assert_eq!(suggested.header_row, own[0] - 1, "{csv}");
        let mapping = answered(suggested, TWO, DateFormat::DayMonthYear).unwrap();
        let statement = read_with(&csv, &mapping);
        let sure = statement.rows.iter();
        let sure = sure.filter(|r| r.issues.is_empty() && !r.is_skipped);
        assert_eq!(sure.map(|r| r.line).collect::<Vec<_>>(), own, "{csv}");
    }
}

/// F172: a shop whose name begins like a total is no total.
#[test]
fn ac14_a_name_that_only_begins_like_a_total_is_a_name() {
    let titles = "Fecha;Descripción;Categoría;Cargo\n";
    let file =
        |name: &str| format!("{titles}02/12/2026;Tienda;{name};1.000\n03/12/2026;Otra;Casa;5\n");
    let categories = |name| draft(&file(name)).category;
    assert_eq!(categories("Totalpack Ficticio"), Some(2));
    for total in ["Total", "TOTAL: mes", "Totales del mes"] {
        assert_eq!(categories(total), None, "{total}");
    }
}

/// Parts of a file that aren't its movements; none of their rows is one.
const OTHERS: [&str; 12] = [
    "Fecha;Detalle;Saldo\n14/12/2026;Saldo final;93.010\n",
    "Fecha;Cuenta;Total\n31/12/2026;Cuenta Vista;6.990\n",
    "Fecha corte;Cuenta;Total cargos;Total abonos\n31/12/2026;Cuenta Vista;6.990;7.000\n",
    ";Detalle;Monto US$;Saldo US$\n15/12/2026;Hotel;45;\n16/12/2026;Taxi;;12\n",
    "Comercio;Fecha;Monto pagado\nSueldo;15/12/2026;50.000\n",
    "Fecha;Descripción;Cargo US$;Abono US$\nPendiente;Hotel;45;\n",
    "Fecha;Comercio;Cargo US$;Abono US$\n12/12/2026;Super;$ 12.000.-;\n12-dic;;9;\n",
    "Movimientos internacionales\n",
    "Total;;12.000;7.000\n",
    ";Total;12.000;\n",
    "01/12/2026 al 31/12/2026;Total del período;12.000;\n",
    "31/12/2026;Persona Imaginaria\n",
];

/// A second line of titles, if there is one.
const SECOND: [&str; 3] = [
    "",
    ";del comercio;en pesos;en pesos;en pesos\n",
    "operación;del comercio;en pesos;en pesos;en pesos\n",
];

/// The lines of a statement read without a doubt, with small tables above and below its five
/// movements, whose titles come again every two; and the lines they are in.
fn sure_among_small_tables(titles: &str, above: &str, below: &str) -> (Vec<u32>, Vec<u32>) {
    let mut csv = above.to_string();
    let mut own = Vec::new();
    for n in 0..5 {
        if n % 2 == 0 {
            csv += titles;
        }
        own.push(u32::try_from(csv.lines().count()).unwrap() + 1);
        csv += &format!(
            "{:02}/12/2026;Tienda Ficticia;{};;{}\n",
            n + 2,
            1_000 + n,
            80_000 - n
        );
    }
    csv += below;
    let mapping = answered(draft(&csv), TWO, DateFormat::DayMonthYear).unwrap();
    let rows = read_with(&csv, &mapping).rows.into_iter();
    let sure = rows.filter(|r| r.issues.is_empty() && !r.is_skipped);
    (sure.map(|r| r.line).collect(), own)
}

/// X-579, found by the random test below.
#[test]
fn ac14_small_tables_around_a_paged_statement_do_not_win() {
    const BALANCE: &str = OTHERS[0];
    const TOTAL: &str = OTHERS[9];
    let two_lines = format!("Fecha;Descripción;Cargo;Abono;Saldo\n{}", SECOND[2]);
    // Its titles say less than theirs.
    let less_known = "Fecha operación;Descripción;Cargo;Abono;Saldo\n";
    for titles in [&two_lines, less_known] {
        // A total without a date is no movement.
        let below = format!("{BALANCE}{TOTAL}{TOTAL}");
        let (sure, own) = sure_among_small_tables(titles, &BALANCE.repeat(2), &below);
        assert_eq!(sure, own, "{titles}");
        // As many movements, but titles for each.
        let (sure, own) = sure_among_small_tables(titles, &BALANCE.repeat(3), &BALANCE.repeat(2));
        assert_eq!(sure, own, "{titles}");
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(2_000))]

    /// Every line with a date and an amount in the columns read is a row, and so is one without
    /// its date in a table. One read without a doubt is of the file's own table, and its closing
    /// balance is right or empty. With the date written once a day, the others wait for the user.
    #[test]
    fn ac13_no_dated_amount_is_lost_whatever_is_around_the_movements(
        above in proptest::collection::vec(0..OTHERS.len(), 0..4),
        below in proptest::collection::vec(0..OTHERS.len(), 0..4),
        titles in 0..3_usize,
        second in 0..SECOND.len(),
        count in 5..12_u32,
        page in 2..12_u32,
        in_a_day in 1..4_u32,
        is_dated_once in proptest::bool::ANY,
    ) {
        let titles = [
            "Fecha;Descripción;Cargo;Abono;Saldo\n",
            "Fecha operación;Descripción;Cargo;Abono;Saldo\n",
            "Fecha;Comercio;Gasto;Ingreso;Saldo\n",
        ][titles];
        let titles = format!("{titles}{}", SECOND[second]);
        let mut csv: String = above.iter().map(|i| OTHERS[*i]).collect();
        let (mut own, mut undated) = (Vec::new(), Vec::new());
        let mut balance = 90_000;
        for n in 0..count {
            if n % page == 0 {
                csv += &titles;
            }
            let is_undated = is_dated_once && n % in_a_day > 0;
            let line = u32::try_from(csv.lines().count()).unwrap() + 1;
            if is_undated { undated.push(line) } else { own.push(line) }
            let date = if is_undated { String::new() } else { format!("{:02}/12/2026", 2 + n / in_a_day) };
            balance -= 1_000 + n;
            csv += &format!("{date};Tienda Ficticia;{};;{balance}\n", 1_000 + n);
        }
        csv.extend(below.iter().map(|i| OTHERS[*i]));
        // A known limit: the date is the column with the most dates, even if it is another table's.
        let in_another_column = csv.lines().filter(|l| l.starts_with("Sueldo;")).count();
        proptest::prop_assume!(in_another_column <= own.len());
        // Another: the titles are those with the most rows, even if they are of a summary that comes
        // again and again. These are the ones with one row each.
        let of_summaries = above.iter().chain(&below).filter(|i| [0, 1, 2].contains(*i)).count();
        proptest::prop_assume!(of_summaries <= own.len() + undated.len());

        let mapping = answered(draft(&csv), TWO, DateFormat::DayMonthYear).unwrap();
        // A second line of titles may not say which column has the balance; the user does.
        let mapping = Mapping { balance: Some(4), ..mapping };
        let statement = read_with(&csv, &mapping);
        let lines: Vec<u32> = statement.rows.iter().map(|r| r.line).collect();
        let is_date = |text: &str| text.len() == 10 && text.matches('/').count() == 2;
        let has_digit = |text: &&str| text.contains(|c: char| c.is_ascii_digit());
        let mut wanted = 0;
        for (number, line) in (1..).zip(csv.lines()) {
            let cells: Vec<&str> = line.split(';').collect();
            let is_pending = cells[0] == "Pendiente" || cells[0] == "12-dic";
            let is_own = undated.contains(&number);
            if (is_date(cells[0]) || is_pending || is_own) && cells.iter().skip(2).any(has_digit) {
                wanted += 1;
                let times = lines.iter().filter(|l| **l == number).count();
                proptest::prop_assert_eq!(times, 1, "line {} of\n{}", number, csv);
            }
        }
        proptest::prop_assert!(wanted >= own.len() + undated.len());
        let sure = statement.rows.iter().filter(|r| r.issues.is_empty() && !r.is_skipped);
        let sure: Vec<u32> = sure.map(|r| r.line).collect();
        proptest::prop_assert_eq!(sure, own, "{}", csv);
        for row in statement.rows.iter().filter(|r| undated.contains(&r.line)) {
            let seen = (row.is_skipped, row.amount.is_some(), row.issues.len());
            proptest::prop_assert_eq!(seen, (false, true, 1), "line {} of\n{}", row.line, csv);
        }
        let closing = statement.closing_balance.map(|m| m.minor);
        proptest::prop_assert!(closing.is_none_or(|c| c == i64::from(balance)), "{:?} of\n{}", closing, csv);
    }
}
