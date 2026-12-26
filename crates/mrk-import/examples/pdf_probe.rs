//! Tries the PDF reader on one file: `pdf_probe FILE [--show]`. A locked file takes its password
//! from the first line of stdin. Prints the layout, how many rows and whether each sum matches;
//! nothing the file says, unless `--show` asks for it.

use std::fs::File;
use std::io::{BufRead, IsTerminal};
use std::ops::ControlFlow;
use std::process::ExitCode;

use mrk_import::statement::{
    CheckKind, Password, ReadError, Refusal, SourceFile, Spent, Statement, Totals, open,
};

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1);
    let (Some(path), more) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: pdf_probe FILE [--show] (a locked file's password goes in stdin)");
        return ExitCode::FAILURE;
    };
    let is_shown = more.is_some_and(|more| more == "--show");
    match read(&path) {
        Ok((file, statement)) => {
            tell(&file, &statement);
            if is_shown {
                show(&statement);
            }
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("refused: {reason:?}");
            ExitCode::FAILURE
        }
    }
}

fn read(path: &std::ffi::OsStr) -> Result<(SourceFile, Statement), ReadError> {
    let open_with = |password: Option<&Password>, spent: &mut Spent| {
        let mut source = File::open(path).map_err(|_| Refusal::CannotOpen)?;
        open(&mut source, "pdf", password, spent)
    };
    let mut spent = Spent::default();
    let file = match open_with(None, &mut spent) {
        Err(Refusal::PasswordNeeded) => {
            if std::io::stdin().is_terminal() {
                eprintln!("password (it shows as you type):");
            }
            let mut typed = String::new();
            let read = std::io::stdin().lock().read_line(&mut typed);
            read.map_err(|_| Refusal::PasswordNeeded)?;
            let typed = typed.trim_end_matches(['\n', '\r']).to_owned();
            let password = Password::new(typed).ok_or(Refusal::PasswordWrong)?;
            spent = Spent::default();
            open_with(Some(&password), &mut spent)?
        }
        opened => opened?,
    };
    let statement = file.read_pdf(&mut spent, &mut |_| ControlFlow::Continue(()))?;
    Ok((file, statement))
}

fn tell(file: &SourceFile, statement: &Statement) {
    if let Some(layout) = file.layout() {
        println!("layout: {layout:?}");
    }
    let bad = statement.rows.iter().filter(|r| !r.issues.is_empty());
    println!("rows: {}, bad: {}", statement.rows.len(), bad.count());
    let Totals::Compared(checks) = &statement.totals else {
        println!("sums: not found");
        return;
    };
    let mut differ: Vec<&str> = Vec::new();
    for check in checks.iter().filter(|check| !check.matches()) {
        differ.push(name(check.kind));
    }
    println!(
        "sums: {} of {} match",
        checks.len() - differ.len(),
        checks.len()
    );
    differ.dedup();
    if !differ.is_empty() {
        println!("differ: {}", differ.join(", "));
    }
}

/// Without the day, which the file says.
fn name(kind: CheckKind) -> &'static str {
    match kind {
        CheckKind::Billed => "Billed",
        CheckKind::Charges => "Charges",
        CheckKind::Credits => "Credits",
        CheckKind::Closing => "Closing",
        CheckKind::DayBalance(_) => "DayBalance",
    }
}

fn show(statement: &Statement) {
    let minor = |amount: Option<mrk_money::Money>| amount.map(|a| a.minor.to_string());
    let or_dash = |text: Option<String>| text.unwrap_or_else(|| "-".into());
    for row in &statement.rows {
        let issues: Vec<String> = row.issues.iter().map(|i| format!("{:?}", i.code)).collect();
        println!(
            "{} | {} | {} | {} | {} | {} | {}",
            row.line,
            or_dash(row.date.map(|d| d.to_string())),
            row.description,
            or_dash(minor(row.amount)),
            or_dash(row.installment.map(|(n, of)| format!("{n}/{of}"))),
            or_dash(minor(row.balance)),
            issues.join(" "),
        );
    }
    if let Totals::Compared(checks) = &statement.totals {
        for check in checks {
            println!(
                "{:?}: file {}, read {}",
                check.kind, check.file.minor, check.read.minor
            );
        }
    }
}
