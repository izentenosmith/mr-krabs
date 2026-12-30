//! Tries the workbook's reader on one file: `workbook_probe FILE YEAR`. Answers its headings with
//! what is proposed, and where nothing is, that it depends on the row. Prints how many of each thing
//! it has, and nothing the file says.

use std::ffi::OsStr;
use std::fs::File;
use std::ops::ControlFlow;
use std::process::ExitCode;

use mrk_import::statement::{
    HeadingAnswer, HeadingAnswers, ReadError, Refusal, Spent, Workbook, WorkbookHeadings, open,
};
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
        Ok((headings, workbook)) => {
            tell_headings(&headings);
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

fn read(path: &OsStr, year: i16) -> Result<(WorkbookHeadings, Workbook), ReadError> {
    let mut source = File::open(path).map_err(|_| Refusal::CannotOpen)?;
    let file = open(&mut source, "xlsx", None, &mut Spent::default())?;
    let (clp, none) = (Currency::CLP, HeadingAnswers::new());
    let go_on = &mut |_| ControlFlow::Continue(());
    let list = file.workbook_headings(year, clp, &none, &mut Spent::default(), go_on)?;
    let answers = list.headings.iter().map(|heading| {
        let answer = heading.proposed.unwrap_or(HeadingAnswer::DependsOnRow);
        (heading.key.clone(), Some(answer))
    });
    let answers = answers.collect();
    let workbook = file.read_workbook(year, clp, &answers, &mut Spent::default(), go_on)?;
    Ok((list, workbook))
}

fn tell_headings(list: &WorkbookHeadings) {
    let headings = list.headings.iter();
    let twice = headings
        .clone()
        .filter(|h| h.may_depend && h.name.is_some());
    println!(
        "headings: {}, starting empty: {}, twice in a month: {}",
        list.headings.len(),
        headings.filter(|h| h.proposed.is_none()).count(),
        twice.count()
    );
    println!("names without amounts: {}", list.unused.len());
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
    println!("lines with only a total: {}", counts.only_total);
    println!("sums, not read: {}", counts.sums);
    println!("labels to ask about: {}", counts.unsure);
    let without = workbook.sheet_totals.iter().filter(|t| t.is_none());
    println!("months without a total to compare: {}", without.count());
    println!(
        "totals: {} of {} match",
        matching.count(),
        workbook.sheet_totals.len()
    );
}
