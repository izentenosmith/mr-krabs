//! The household workbook: its invented content, and any content in any workbook layout.

use crate::layout::*;
use crate::random::Random;
use crate::statement::Value;
use crate::xlsx::{self, Options, Sheet};

/// Planned and actual amounts for every label, and one total that doesn't match.
pub(crate) fn content(seed: u64, layout: &WorkbookLayout) -> WorkbookContent {
    let mut random = Random::new(seed, "workbook");
    let mut content = WorkbookContent {
        wrong_totals: vec![WrongTotal {
            part: Part::Expense,
            month: 11,
        }],
        ..WorkbookContent::default()
    };
    let has_days = matches!(layout.months, Months::SheetEach { .. });
    for PartLayout { part, labels, .. } in layout.parts {
        for label in *labels {
            for month in 1i8..=12 {
                let mut thousands = |low, high| random.between(low, high) * 1_000;
                content.planned.push(PlannedAmount {
                    part: *part,
                    label,
                    month,
                    amount_minor: thousands(20, 900),
                });
                // Up to three different days, in order; none in some months.
                let days = [(1, 9), (10, 18), (19, 28)];
                let count = usize::try_from(random.between(0, 3)).expect("a count");
                for (low, high) in days.into_iter().take(count) {
                    let day = i8::try_from(random.between(low, high)).expect("a day");
                    content.actual.push(ActualAmount {
                        part: *part,
                        label,
                        month,
                        day: has_days.then_some(day),
                        amount_minor: random.between(990, 389_990),
                    });
                    if !has_days {
                        break;
                    }
                }
            }
        }
    }
    content
}

pub(crate) fn write(layout: &WorkbookLayout, content: &WorkbookContent) -> Vec<u8> {
    let sheets: Vec<(&str, Vec<Vec<Value>>)> = match layout.months {
        Months::SheetEach { sheets, summary } => {
            let months = (1i8..).zip(sheets);
            let mut sheets: Vec<_> = months
                .map(|(month, name)| (name, month_sheet(layout, content, month)))
                .collect();
            sheets.push((summary, summary_sheet(layout, content)));
            sheets
        }
        Months::Columns { sheet } => vec![(sheet, columns_sheet(layout, content))],
    };
    let sheets: Vec<Sheet> = sheets
        .iter()
        .map(|(name, lines)| Sheet { name, lines })
        .collect();
    xlsx::write(&sheets, Options::default())
}

/// The parts one under another, a blank line between them. `titles` are the title row's cells
/// after the part's title; `amounts` gives a label's cells, and the total row's for `None`.
fn parts_sheet(
    layout: &WorkbookLayout,
    titles: &[String],
    amounts: impl Fn(Part, Option<&str>) -> Vec<Option<i64>>,
) -> Vec<Vec<Value>> {
    let row = |first: &str, cells: Vec<Option<i64>>| {
        let cells = cells
            .into_iter()
            .map(|c| c.map_or(Value::Empty, Value::Amount));
        std::iter::once(Value::Text(first.into()))
            .chain(cells)
            .collect()
    };
    let mut lines: Vec<Vec<Value>> = Vec::new();
    for part in layout.parts {
        let titles = titles.iter().cloned().map(Value::Text);
        lines.push(
            std::iter::once(Value::Text(part.title.into()))
                .chain(titles)
                .collect(),
        );
        for label in part.labels {
            lines.push(row(label, amounts(part.part, Some(label))));
        }
        lines.push(row(part.total, amounts(part.part, None)));
        lines.push(Vec::new());
    }
    lines
}

fn month_sheet(layout: &WorkbookLayout, content: &WorkbookContent, month: i8) -> Vec<Vec<Value>> {
    let mut titles: Vec<String> = (1..=31).map(|day| day.to_string()).collect();
    titles.push("Total".into());
    parts_sheet(layout, &titles, |part, label| {
        let mut cells: Vec<Option<i64>> = (1..=31)
            .map(|day| {
                let is_day = |a: &ActualAmount| a.month == month && a.day == Some(day);
                actual(content, part, label, is_day)
            })
            .collect();
        let total = actual(content, part, label, |a| a.month == month);
        cells.push(match label {
            Some(_) => total,
            None => Some(written_total(content, part, month, total)),
        });
        cells
    })
}

fn summary_sheet(layout: &WorkbookLayout, content: &WorkbookContent) -> Vec<Vec<Value>> {
    let Months::SheetEach { sheets, .. } = layout.months else {
        return Vec::new();
    };
    parts_sheet(layout, &sheets.map(String::from), |part, label| {
        (1..=12)
            .map(|month| planned(content, part, label, month))
            .collect()
    })
}

fn columns_sheet(layout: &WorkbookLayout, content: &WorkbookContent) -> Vec<Vec<Value>> {
    let titles: Vec<String> = (1..=12)
        .flat_map(|m| [format!("{m:02} planificado"), format!("{m:02} real")])
        .collect();
    parts_sheet(layout, &titles, |part, label| {
        (1..=12)
            .flat_map(|month| {
                let real = actual(content, part, label, |a| a.month == month);
                let real = match label {
                    Some(_) => real,
                    None => Some(written_total(content, part, month, real)),
                };
                [planned(content, part, label, month), real]
            })
            .collect()
    })
}

/// The sum over a label, or over the whole part; `None` when there is nothing to add.
fn actual(
    content: &WorkbookContent,
    part: Part,
    label: Option<&str>,
    wanted: impl Fn(&ActualAmount) -> bool,
) -> Option<i64> {
    let amounts = content
        .actual
        .iter()
        .filter(|a| a.part == part && label.is_none_or(|l| l == a.label) && wanted(a));
    amounts.map(|a| a.amount_minor).reduce(|a, b| a + b)
}

fn planned(content: &WorkbookContent, part: Part, label: Option<&str>, month: i8) -> Option<i64> {
    let amounts = content
        .planned
        .iter()
        .filter(|p| p.part == part && label.is_none_or(|l| l == p.label) && p.month == month);
    amounts.map(|p| p.amount_minor).reduce(|a, b| a + b)
}

fn written_total(content: &WorkbookContent, part: Part, month: i8, total: Option<i64>) -> i64 {
    let is_wrong = content.wrong_totals.contains(&WrongTotal { part, month });
    total.unwrap_or(0) + if is_wrong { 1_000 } else { 0 }
}
