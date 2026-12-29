//! Tries the workbook's reader on one file: `workbook_probe FILE YEAR`. Prints how many of each
//! thing it has, and nothing the file says.

use std::ffi::OsStr;
use std::fs::File;
use std::ops::ControlFlow;
use std::process::ExitCode;

use mrk_import::statement::{HeadingAnswers, ReadError, Refusal, Spent, Workbook, open};
use mrk_money::Currency;

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let year = |text: &OsStr| text.to_str().and_then(|text| text.parse().ok());
    let Some((path, year)) = (match arguments.as_slice() {
        [path, text] => year(text).map(|year| (path, year)),
        _ => None,
    }) else {
        eprintln!("usage: workbook_probe FILE YEAR");
        return ExitCode::FAILURE;
    };
    match read(path, year) {
        Ok(workbook) => {
            tell(&workbook);
            ExitCode::SUCCESS
        }
        Err(ReadError::Refused(reason)) => {
            eprintln!("refused: {reason:?}");
            ExitCode::FAILURE
        }
        Err(ReadError::Stopped) => ExitCode::FAILURE,
    }
}

fn read(path: &OsStr, year: i16) -> Result<Workbook, ReadError> {
    let mut source = File::open(path).map_err(|_| Refusal::CannotOpen)?;
    let mut spent = Spent::default();
    let file = open(&mut source, "xlsx", None, &mut spent)?;
    let go_on = &mut |_| ControlFlow::Continue(());
    file.read_workbook(
        year,
        Currency::CLP,
        &HeadingAnswers::new(),
        &mut spent,
        go_on,
    )
}

fn tell(workbook: &Workbook) {
    let (rows, counts) = (&workbook.rows, workbook.counts);
    // `None` when it is too much to add.
    let sum = |month: usize| {
        let mut here = rows.iter().filter(|r| usize::from(r.month) == month);
        here.try_fold(0_i64, |sum, r| {
            sum.checked_add(r.amount.map_or(0, |a| a.minor))
        })
    };
    let totals = (1..).zip(&workbook.sheet_totals);
    let matching =
        totals.filter(|(month, total)| total.is_some_and(|t| Some(t.minor) == sum(*month)));
    println!(
        "months: {}, without their row of days: {}",
        workbook.sheet_totals.len(),
        counts.without_days
    );
    println!(
        "labels: {}, not in every month: {}",
        workbook.labels.len(),
        counts.not_in_every_month
    );
    println!(
        "rows: {}, bad: {}, without a name: {}",
        rows.len(),
        rows.iter().filter(|r| !r.issues.is_empty()).count(),
        counts.without_name
    );
    println!(
        "notes on amounts: {}, elsewhere: {}",
        rows.iter().filter(|r| r.note.is_some()).count(),
        counts.notes_elsewhere
    );
    println!("numbers outside the table: {}", counts.numbers_outside);
    println!("rows without a total: {}", counts.without_total);
    println!("sums, not read: {}", counts.sums);
    println!("labels to ask about: {}", counts.unsure);
    println!(
        "totals: {} of {} match",
        matching.count(),
        workbook.sheet_totals.len()
    );
}
