//! What the texts of a page mean in each of the four layouts: which are movements, in which column
//! each is, and the sums the file prints. `docs/06-statement-ingestion.md` describes them.

use std::ops::ControlFlow;

use mrk_domain::recurring::Date;
use mrk_money::{Currency, Money};

use super::super::cells::{amount, text_date};
use super::super::grid::{Cell, Line};
use super::super::rows;
use super::super::{
    AmountColumns, ChargeSign, DateFormat, MAX_ROWS, Mapping, ReadError, Refusal, Spent, Statement,
    StatementRow,
};
use super::text::{Letter, POINT, Page, Text};
use super::{Check, CheckKind, PdfLayout, Totals};

const PESOS: Currency = Currency::CLP;
/// How far from where it should a left-aligned text may start.
const NEAR: i64 = 4 * POINT;
/// Rows are far closer: what comes after such a gap is something else.
const GAP: i64 = 40 * POINT;
/// How the description of a card's payment starts.
const PAYMENT: &str = "MONTO CANCELADO";
/// Fewest titles of a line of totals.
const FEWEST_TOTALS: usize = 4;

/// The columns that a movement's cells are given, for [`rows::row`].
const DATE: u32 = 0;
const DESCRIPTION: u32 = 1;
/// A card's amount, or an account's charge.
const CHARGE: u32 = 2;
const CREDIT: u32 = 3;
const BALANCE: u32 = 4;
const CUOTA: u32 = 5;

/// Where a layout has its columns, in points when [`Places::title`] starts at `title_x`: a page can
/// be moved sideways.
struct Places {
    /// What starts the title of the dates.
    title: &'static str,
    title_x: i64,
    date: i64,
    /// A description can touch the date, so the date is this many letters.
    date_letters: usize,
    /// Texts that start from the first to the second.
    description: (i64, i64),
    columns: Columns,
}

enum Columns {
    Card {
        origin: i64,
        cuota: i64,
        month: i64,
        /// One text can hold several columns with nothing between them.
        do_touch: bool,
        /// Its payments stand in the column of the original amount.
        pays_in_origin: bool,
    },
    /// Amounts start past the first and end before each of the next two, or after both.
    Account {
        from: i64,
        charge_end: i64,
        credit_end: i64,
    },
}

fn places(layout: PdfLayout) -> Places {
    match layout {
        PdfLayout::CardOne => Places {
            title: "FECHADE",
            title_x: 103,
            date: 111,
            date_letters: 10,
            description: (144, 267),
            columns: Columns::Card {
                origin: 390,
                cuota: 510,
                month: 535,
                do_touch: false,
                pays_in_origin: true,
            },
        },
        PdfLayout::CardTwo => Places {
            title: "FECHADE",
            title_x: 99,
            date: 99,
            date_letters: 10,
            description: (112, 393),
            columns: Columns::Card {
                origin: 393,
                cuota: 493,
                month: 522,
                do_touch: true,
                pays_in_origin: false,
            },
        },
        PdfLayout::AccountOne => Places {
            title: "FECHA",
            title_x: 34,
            date: 34,
            date_letters: 5,
            description: (107, 322),
            columns: Columns::Account {
                from: 360,
                charge_end: 480,
                credit_end: 560,
            },
        },
        PdfLayout::AccountTwo => Places {
            title: "FECHA",
            title_x: 21,
            date: 21,
            date_letters: 5,
            description: (53, 228),
            columns: Columns::Account {
                from: 345,
                charge_end: 457,
                credit_end: 545,
            },
        },
    }
}

/// `None` when its titles are of no known layout.
pub(super) fn recognise(pages: &[Page]) -> Option<PdfLayout> {
    let lines = pages.iter().flat_map(Page::lines);
    let lines: Vec<String> = lines.map(|(_, texts)| squeezed(&texts)).collect();
    let has = |title: &str| lines.iter().any(|line| line.contains(title));
    if has("ESTADODECUENTAENMONEDANACIONALDETARJETADECREDITO") {
        Some(PdfLayout::CardOne)
    } else if has("ESTADODECUENTA") && has("TOTALOPERACIONESNACIONALES") {
        Some(PdfLayout::CardTwo)
    } else if has("DETALLEDEMOVIMIENTOS") && has("SALDOSDIARIOS") {
        Some(PdfLayout::AccountOne)
    } else if has("DETALLEDETRANSACCION") && has("SALDO") {
        Some(PdfLayout::AccountTwo)
    } else {
        None
    }
}

// --- Words ---------------------------------------------------------------------------------

/// One letter as titles are compared: in capitals, without its accent. `None` for one that says
/// nothing, as a space.
fn plain(letter: char) -> Option<char> {
    Some(match letter {
        'á' | 'Á' => 'A',
        'é' | 'É' => 'E',
        'í' | 'Í' => 'I',
        'ó' | 'Ó' => 'O',
        'ú' | 'Ú' => 'U',
        'º' | '°' => return None,
        _ if letter.is_whitespace() => return None,
        _ => letter.to_ascii_uppercase(),
    })
}

/// A line's letters, without spaces.
fn squeezed(texts: &[Text]) -> String {
    let letters = texts.iter().flat_map(|t| t.letters);
    letters.filter_map(|l| plain(l.letter)).collect()
}

/// Where `title` starts on the page.
fn x_of(title: &str, texts: &[Text]) -> Option<i64> {
    let letters = texts.iter().flat_map(|t| t.letters);
    let letters = letters.filter_map(|l| plain(l.letter).map(|p| (p, l.x)));
    let (letters, places): (Vec<char>, Vec<i32>) = letters.unzip();
    let title: Vec<char> = title.chars().collect();
    let at = letters.windows(title.len()).position(|w| w == title)?;
    Some(places[at].into())
}

fn pesos(text: &str) -> Option<i64> {
    amount(&Cell::Text(text.into()), ',', PESOS).map(|a| a.minor)
}

fn money(minor: i64) -> Money {
    Money::new(minor, PESOS.code)
}

/// Whether every word is one of the titles', which can take several lines.
fn are_titles(texts: &[Text]) -> bool {
    const WORDS: [&str; 38] = [
        "DIA",
        "LUGAR",
        "DE",
        "OPERACION",
        "FECHA",
        "DESCRIPCION",
        "O",
        "COBRO",
        "MONTO",
        "ORIGEN",
        "TOTAL",
        "A",
        "PAGAR",
        "CARGO",
        "DEL",
        "MES",
        "N",
        "NCUOTA",
        "CUOTA",
        "VALOR",
        "MENSUAL",
        "USD",
        "SUCURSAL",
        "DCTO",
        "DOCTO",
        "NDCTO",
        "NDOCTO",
        "CHEQUES",
        "Y",
        "OTROS",
        "CARGOS",
        "DEPOSITOS",
        "ABONOS",
        "SALDO",
        "SALDOS",
        "DIARIOS",
        "DETALLE",
        "TRANSACCION",
    ];
    let words = texts.iter().map(Text::text).collect::<Vec<_>>().join(" ");
    let words: String = words
        .chars()
        .map(|c| plain(c).unwrap_or(if c == ' ' { ' ' } else { '\0' }))
        .collect();
    let words = words.replace('\0', "");
    let mut words = words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words.all(|word| WORDS.contains(&word))
}

// --- Movements -----------------------------------------------------------------------------

/// What a line that is no movement does to the ones after it.
enum Mark {
    /// Movements follow.
    Starts,
    /// It only says something among them.
    Between,
    /// None follow until other titles, or another page.
    Ends,
    /// None follow in the whole file.
    EndsAll,
}

fn mark(columns: &Columns, line: &str) -> Option<Mark> {
    let has = |titles: &[&str]| titles.iter().any(|title| line.contains(title));
    match columns {
        Columns::Card { .. } => {
            if has(&["INFORMACIONCOMPRASENCUOTAS"]) {
                Some(Mark::EndsAll)
            } else if has(&[
                "TOTALOPERACIONES",
                "PRODUCTOSOSERVICIOS",
                "CARGOS,COMISIONES",
            ]) {
                Some(Mark::Starts)
            } else if line.starts_with("CUPON") {
                Some(Mark::Ends)
            } else if has(&["****"]) || line.starts_with("MOVIMIENTOSTARJETA") {
                Some(Mark::Between)
            } else {
                None
            }
        }
        Columns::Account { .. } => {
            let is_end = has(&["RESUMENDECOMISIONES"])
                || line.starts_with("INFORMACIONDE")
                || totals_titles(line).is_some();
            is_end.then_some(Mark::Ends)
        }
    }
}

/// Whether the lines that come are movements.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Table {
    /// Nothing says it: one that is whole starts them, on a new page or after a gap.
    Unknown,
    Inside,
    Outside,
    Over,
}

/// A line that is an account's balance and no movement.
enum Balance {
    Opening,
    Closing,
}

/// A line's cells, and what only its layout knows.
struct Movement {
    cells: Vec<(u32, Cell)>,
    is_payment: bool,
    /// A card's, with something in every column that a movement needs, readable or not.
    is_full: bool,
}

struct Reading {
    places: Places,
    mapping: Mapping,
    /// An account's, from its first day to its last.
    period: Option<(Date, Date)>,
    table: Table,
    /// How far sideways its last titles were from where the layout has them.
    moved: Option<i64>,
    /// The height of the last line of the table, on this page.
    last_y: Option<i64>,
    is_below_titles: bool,
    rows: Vec<StatementRow>,
    /// What a card's movements add up to, payments aside.
    billed: i64,
    opening: Option<i64>,
    closing: Option<i64>,
}

pub(super) fn read(
    layout: PdfLayout,
    pages: &[Page],
    spent: &mut Spent,
    on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
) -> Result<Statement, ReadError> {
    let places = places(layout);
    let is_card = matches!(places.columns, Columns::Card { .. });
    let period = if is_card {
        None
    } else {
        Some(period(pages, places.title)?)
    };
    let mut reading = Reading {
        mapping: mapping(is_card),
        places,
        period,
        table: Table::Unknown,
        moved: None,
        last_y: None,
        is_below_titles: false,
        rows: Vec::new(),
        billed: 0,
        opening: None,
        closing: None,
    };
    for page in pages {
        reading.start_page();
        for (y, texts) in page.lines() {
            reading.line(y, &texts, spent, on_row)?;
        }
    }
    if reading.rows.is_empty() {
        return Err(Refusal::NoRows.into());
    }
    Ok(if is_card {
        let totals = billed(pages, reading.billed);
        reading.statement(None, totals)
    } else {
        let totals = reading.account_totals(pages);
        let printed = || reading.rows.iter().rev().find_map(|r| r.balance);
        let closing = reading.closing.map(money).or_else(printed);
        reading.statement(closing, totals)
    })
}

fn mapping(is_card: bool) -> Mapping {
    Mapping {
        sheet: None,
        encoding: None,
        delimiter: None,
        header_row: 0,
        date: DATE,
        date_format: DateFormat::DayMonthYear,
        description: DESCRIPTION,
        amount: if is_card {
            AmountColumns::Single {
                column: CHARGE,
                charges: ChargeSign::Positive,
            }
        } else {
            AmountColumns::DebitCredit {
                debit: CHARGE,
                credit: CREDIT,
            }
        },
        decimal: ',',
        category: None,
        installment: Some(CUOTA),
        balance: Some(BALANCE),
    }
}

impl Reading {
    fn start_page(&mut self) {
        if self.table != Table::Over {
            self.table = Table::Unknown;
        }
        self.last_y = None;
        self.is_below_titles = false;
    }

    fn line(
        &mut self,
        y: i64,
        texts: &[Text],
        spent: &mut Spent,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<(), ReadError> {
        let line = squeezed(texts);
        if line.is_empty() || self.table == Table::Over {
            return Ok(());
        }
        if let Some(x) = self.titles(&line, texts) {
            self.moved = Some(x - self.places.title_x * POINT);
            self.is_below_titles = true;
            self.goes_on(y);
            return Ok(());
        }
        let Some(moved) = self.moved else {
            return Ok(());
        };
        self.is_below_titles &= are_titles(texts);
        if self.is_below_titles {
            self.last_y = Some(y);
            return Ok(());
        }
        let mark = mark(&self.places.columns, &line);
        if self.table != Table::Outside {
            let is_far = self.last_y.is_some_and(|last| last - y > GAP);
            if self.is_card() && mark.is_none() && is_far {
                self.table = Table::Unknown;
            }
            let movement = self.movement(texts, moved);
            match self.balance(&movement) {
                Some(Balance::Opening) => return Ok(()),
                // What follows is about other things, as retentions.
                Some(Balance::Closing) => {
                    self.table = Table::Outside;
                    return Ok(());
                }
                None => {}
            }
            let row = self.row(movement.cells, spent)?;
            // A footnote can cross every column.
            if self.is_card() && line.starts_with("(*") && row.date.is_none() {
                self.table = Table::Unknown;
                return Ok(());
            }
            // No sum would tell that a payment is missing.
            let is_paid =
                movement.is_payment && row.amount.is_some() && !row.description.is_empty();
            let is_inside = self.table == Table::Inside;
            let is_likely = is_paid
                || movement.is_full
                    && (is_inside
                        || row.date.is_some()
                        || row.amount.is_some()
                        || row.description.starts_with(PAYMENT));
            // Whole, it is a movement whatever its words say.
            let is_movement = row.issues.is_empty()
                || match mark {
                    None => is_inside || is_likely,
                    Some(Mark::Between) => is_likely,
                    _ => false,
                };
            if is_movement {
                self.goes_on(y);
                return self.add(row, movement.is_payment, on_row);
            }
        }
        match mark {
            Some(Mark::Starts) => self.goes_on(y),
            Some(Mark::Ends) => self.table = Table::Outside,
            Some(Mark::EndsAll) => self.table = Table::Over,
            Some(Mark::Between) => self.last_y = Some(y),
            None => {}
        }
        Ok(())
    }

    fn goes_on(&mut self, y: i64) {
        (self.table, self.last_y) = (Table::Inside, Some(y));
    }

    fn is_card(&self) -> bool {
        matches!(self.places.columns, Columns::Card { .. })
    }

    /// Where the dates' title starts, when this is the line of the titles that has it.
    fn titles(&self, line: &str, texts: &[Text]) -> Option<i64> {
        let other = match self.places.columns {
            Columns::Card { .. } => "LUGARDE",
            Columns::Account { .. } => "SUCURSAL",
        };
        let has_both = line.contains(other);
        has_both.then(|| x_of(self.places.title, texts)).flatten()
    }

    /// Each text of a line in its column, on a page moved sideways by `moved`.
    fn movement(&self, texts: &[Text], moved: i64) -> Movement {
        let at = |points: i64| points * POINT + moved;
        let places = &self.places;
        let mut found: [Vec<String>; 6] = Default::default();
        let mut origin = Vec::new();
        let mut put = |column: u32, text: String| found[column as usize].push(text);
        for text in self.parts(texts, moved) {
            let (x, end) = (text.x(), text.end());
            let text = text.text();
            let is_in = |(from, to)| (at(from)..at(to)).contains(&x);
            if text.is_empty() {
            } else if (x - at(places.date)).abs() <= NEAR {
                put(DATE, text);
            } else if is_in(places.description) {
                put(DESCRIPTION, text);
            } else {
                match places.columns {
                    Columns::Card { month, .. } if x >= at(month) => put(CHARGE, text),
                    Columns::Card { cuota, .. } if x >= at(cuota) => put(CUOTA, text),
                    // Up to the total, which is of no use.
                    Columns::Card { origin: from, .. } if is_in((from, from + 55)) => {
                        origin.push(text);
                    }
                    Columns::Account {
                        from,
                        charge_end,
                        credit_end,
                    } if x >= at(from) => put(
                        match end {
                            _ if end < at(charge_end) => CHARGE,
                            _ if end < at(credit_end) => CREDIT,
                            _ => BALANCE,
                        },
                        text,
                    ),
                    _ => {}
                }
            }
        }
        let says_paid = found[DESCRIPTION as usize]
            .first()
            .is_some_and(|text| text.starts_with(PAYMENT));
        // A word isn't an amount: a page's header has a date and words across the columns.
        // A payment's can have no digit that reads, and no sum would tell that it is missing.
        let has_digit = |texts: &[String]| texts.concat().contains(|c: char| c.is_ascii_digit());
        let has_amount = has_digit(&origin)
            || has_digit(&found[CHARGE as usize])
            || says_paid && !(origin.is_empty() && found[CHARGE as usize].is_empty());
        // Nor would one tell of a payment whose date can't be read, or isn't there: with neither a
        // date nor a minus, it is what a coupon says.
        let dates = found[DATE as usize].concat();
        let has_minus = origin
            .iter()
            .chain(&found[CHARGE as usize])
            .any(|text| text.contains('-'));
        let has_date = dates.contains('/') || says_paid && (!dates.is_empty() || has_minus);
        let is_payment = match places.columns {
            Columns::Card {
                pays_in_origin: true,
                ..
            } => {
                let origin = origin.join(" ");
                let is_payment = found[CHARGE as usize].is_empty() && origin.contains('-');
                if is_payment {
                    found[CHARGE as usize].push(origin);
                }
                is_payment
            }
            Columns::Card { .. } => says_paid && found[CHARGE as usize].concat().contains('-'),
            Columns::Account { .. } => false,
        };
        let is_full =
            self.is_card() && has_date && !found[DESCRIPTION as usize].is_empty() && has_amount;
        let cells = (0..).zip(found).filter(|(_, texts)| !texts.is_empty());
        let cells = cells.map(|(column, texts)| {
            let text = texts.join(" ");
            let date = self.period.filter(|_| column == DATE);
            let date = date.and_then(|period| in_period(&text, period));
            (column, date.map_or(Cell::Text(text.into()), Cell::Date))
        });
        Movement {
            cells: cells.collect(),
            is_payment,
            is_full,
        }
    }

    /// A line's texts, cut where a column starts without a space before it.
    fn parts<'a>(&self, texts: &[Text<'a>], moved: i64) -> Vec<Text<'a>> {
        let at = |points: i64| points * POINT + moved;
        let date = at(self.places.date);
        let (from, to) = self.places.description;
        // Where each column starts, and whether what is before it is of no use.
        let (cuts, do_touch) = match self.places.columns {
            Columns::Card {
                origin,
                cuota,
                month,
                do_touch,
                ..
            } => {
                let mut cuts = vec![(date - NEAR, false)];
                if !do_touch {
                    cuts.extend([(at(from), true), (at(to), false)]);
                }
                cuts.extend([origin, cuota, month].map(|x| (at(x), false)));
                (cuts, do_touch)
            }
            Columns::Account { from: amounts, .. } => {
                let cuts = [(from, true), (to, false), (amounts, false)];
                (cuts.map(|(x, is_free)| (at(x), is_free)).to_vec(), false)
            }
        };
        let mut parts = Vec::new();
        for text in texts {
            let mut rest = *text;
            for (cut, is_free) in &cuts {
                if rest.x() >= *cut {
                    continue;
                }
                // Unless one text can hold several columns, each is drawn apart.
                let starts = |l: &Letter| i64::from(l.x) >= *cut && (do_touch || l.is_placed);
                let Some(past) = rest.letters.iter().position(starts) else {
                    continue;
                };
                let (before, after) = rest.split_at(past);
                // A long place can go past the start of the date, which is then a text of its own.
                let is_at_date = *cut == date - NEAR;
                if is_at_date && !after.letters.iter().any(|l| l.letter == '/') {
                    continue;
                }
                // One drawn word by word can be longer than its column: nothing of it is lost.
                let is_whole = before.letters.iter().filter(|l| l.is_placed).count() <= 1;
                if do_touch || *is_free || is_whole {
                    parts.push(before);
                    rest = after;
                }
            }
            parts.push(rest);
        }
        let mut whole = Vec::with_capacity(parts.len() + 1);
        for part in parts.into_iter().filter_map(Text::trimmed) {
            if (part.x() - date).abs() <= NEAR {
                let (date, rest) = part.split_at(self.places.date_letters.min(part.letters.len()));
                whole.extend([date, rest]);
            } else {
                whole.push(part);
            }
        }
        whole
    }

    /// Keeps an account's opening or closing balance, when the line is one.
    fn balance(&mut self, movement: &Movement) -> Option<Balance> {
        let text = |column| {
            let mut cells = movement.cells.iter();
            let cell = cells.find(|(at, _)| *at == column);
            cell.map(|(_, cell)| cell.text()).unwrap_or_default()
        };
        let printed = pesos(&text(BALANCE));
        match (self.period.is_some(), text(DESCRIPTION).as_str()) {
            (true, "SALDO INICIAL") => {
                self.opening = printed;
                Some(Balance::Opening)
            }
            (true, "SALDO FINAL") => {
                self.closing = printed;
                Some(Balance::Closing)
            }
            _ => None,
        }
    }

    fn row(&self, cells: Vec<(u32, Cell)>, spent: &mut Spent) -> Result<StatementRow, Refusal> {
        spent.cells += cells.len() as u64;
        let place = u32::try_from(self.rows.len() + 1).map_err(|_| Refusal::TooManyRows)?;
        if place > MAX_ROWS {
            return Err(Refusal::TooManyRows);
        }
        Ok(rows::row(&Line::new(place, cells), &self.mapping, PESOS))
    }

    fn add(
        &mut self,
        row: StatementRow,
        is_payment: bool,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<(), ReadError> {
        if !is_payment {
            let amount = row.amount.map_or(0, |a| a.minor);
            self.billed = self.billed.saturating_sub(amount);
        }
        let place = row.line;
        self.rows.push(row);
        match on_row(place) {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(()) => Err(ReadError::Stopped),
        }
    }

    fn statement(self, closing_balance: Option<Money>, totals: Totals) -> Statement {
        Statement {
            rows: self.rows,
            closing_balance,
            totals,
        }
    }

    // --- The sums of an account ------------------------------------------------------------

    fn account_totals(&mut self, pages: &[Page]) -> Totals {
        let Some(printed) = printed_totals(pages) else {
            return Totals::NotFound;
        };
        let sum = |titles: &[&str]| {
            let of_titles = printed.iter().filter(|(title, _)| titles.contains(title));
            of_titles.fold(0_i64, |sum, (_, amount)| sum.saturating_add(*amount))
        };
        let one = |title| printed.iter().find(|(t, _)| *t == title).map(|(_, a)| *a);
        self.opening = self.opening.or(one("SALDOINICIAL"));
        self.closing = self.closing.or(one("SALDOFINAL"));
        let (Some(opening), Some(closing), Some((from, _))) =
            (self.opening, self.closing, self.period)
        else {
            return Totals::NotFound;
        };

        let mut checks = Vec::new();
        let mut check = |kind, file, read| {
            checks.push(Check {
                kind,
                file: money(file),
                read: money(read),
            });
        };
        let (mut since, mut day) = (opening, from);
        let (mut charges, mut credits) = (0_i64, 0_i64);
        for row in &self.rows {
            let amount = row.amount.map_or(0, |a| a.minor);
            since = since.saturating_add(amount);
            if amount < 0 {
                charges = charges.saturating_sub(amount);
            } else {
                credits = credits.saturating_add(amount);
            }
            day = row.date.unwrap_or(day);
            if let Some(balance) = row.balance {
                check(CheckKind::DayBalance(day), balance.minor, since);
                since = balance.minor;
            }
        }
        let charged = [
            "CHEQUES",
            "OTROSCARGOS",
            "GIROSCAJEROAUTOMATICO",
            "IMPUESTOS",
        ];
        check(CheckKind::Charges, sum(&charged), charges);
        check(
            CheckKind::Credits,
            sum(&["DEPOSITOS", "OTROSABONOS"]),
            credits,
        );
        let read = opening.saturating_add(credits).saturating_sub(charges);
        check(CheckKind::Closing, closing, read);
        Totals::Compared(checks)
    }
}

/// `text` as a day of `period`, or as the nearest one to it: a movement can be posted a day before.
fn in_period(text: &str, (from, to): (Date, Date)) -> Option<Date> {
    let of = |year: i64| text_date(&format!("{text}/{year:04}"), DateFormat::DayMonthYear);
    let days = (from.year() - 1..=from.year() + 1).filter_map(of);
    days.min_by_key(|day| day.days_until(from).max(to.days_until(*day)).max(0))
}

/// An account's first and last days, from above its first titles.
fn period(pages: &[Page], title: &str) -> Result<(Date, Date), Refusal> {
    let mut above = String::new();
    for (_, texts) in pages.iter().flat_map(Page::lines) {
        let line = squeezed(&texts);
        if line.contains(title) && line.contains("SUCURSAL") {
            break;
        }
        above += &line;
    }
    let letters: Vec<char> = above.chars().collect();
    let date_at = |at: usize| {
        let text: String = letters.iter().skip(at).take(10).collect();
        text_date(&text, DateFormat::DayMonthYear).filter(|_| text.len() == 10)
    };
    let dates: Vec<(usize, Date)> = (0..letters.len())
        .filter_map(|at| Some((at, date_at(at)?)))
        .collect();
    let after = |label: &str| {
        let label: Vec<char> = label.chars().collect();
        let at = letters.windows(label.len()).position(|w| w == label)? + label.len();
        // With at most a mark between them.
        let near = dates.iter().find(|(place, _)| (at..at + 3).contains(place));
        near.map(|(_, date)| *date)
    };
    let nth = |n: usize| dates.get(n).map(|(_, date)| *date);
    let from = after("DESDE").or_else(|| nth(0));
    let to = after("HASTA").or_else(|| nth(1));
    from.zip(to)
        .filter(|(from, to)| from <= to && from.days_until(*to) <= 366)
        .ok_or(Refusal::UnknownLayout)
}

// --- The sums the file prints --------------------------------------------------------------

/// The titles of a line that has nothing but an account's totals.
fn totals_titles(line: &str) -> Option<Vec<&'static str>> {
    const TITLES: [&str; 8] = [
        "SALDOINICIAL",
        "SALDOFINAL",
        "DEPOSITOS",
        "CHEQUES",
        "OTROSABONOS",
        "OTROSCARGOS",
        "GIROSCAJEROAUTOMATICO",
        "IMPUESTOS",
    ];
    let (mut rest, mut found) = (line, Vec::new());
    while !rest.is_empty() {
        let title = TITLES.iter().find(|title| rest.starts_with(**title))?;
        rest = &rest[title.len()..];
        found.push(*title);
    }
    (found.len() >= FEWEST_TOTALS).then_some(found)
}

/// An account's totals, by title. An amount can start past the end of its title, so their order
/// says whose each is.
fn printed_totals(pages: &[Page]) -> Option<Vec<(&'static str, i64)>> {
    pages.iter().find_map(|page| {
        let mut lines = page.lines().map(|(_, texts)| texts);
        let titles = lines.find_map(|texts| totals_titles(&squeezed(&texts)))?;
        let amounts = lines.find(|texts| !squeezed(texts).is_empty())?;
        let amounts = amounts
            .iter()
            .map(Text::text)
            .filter(|text| !text.is_empty());
        let amounts: Option<Vec<i64>> = amounts.map(|text| pesos(&text)).collect();
        let amounts = amounts.filter(|amounts| amounts.len() == titles.len())?;
        Some(titles.into_iter().zip(amounts).collect())
    })
}

/// The amount that follows `title` on its line, before any other title.
fn amount_after(title: &str, texts: &[Text]) -> Option<i64> {
    let line = squeezed(texts);
    let past = line.find(title)? + title.len();
    let mut read = 0;
    let end = texts.iter().position(|text| {
        read += squeezed(&[*text]).len();
        read >= past
    })? + 1;
    let after = texts[end..].iter().map(Text::text);
    let mut amounts = after.take_while(|text| !text.contains(char::is_alphabetic));
    amounts.find_map(|text| pesos(&text))
}

/// A card's total beside what its movements give.
fn billed(pages: &[Page], read: i64) -> Totals {
    let printed = |title: &str| {
        let mut lines = pages.iter().flat_map(Page::lines);
        lines.find_map(|(_, texts)| amount_after(title, &texts))
    };
    let Some(total) = printed("MONTOTOTALFACTURADOAPAGAR") else {
        return Totals::NotFound;
    };
    // What was left owing is in the total and is no movement. In the card's favour, it is a refund
    // that is a movement too.
    let owed = printed("SALDOADEUDADOFINALPERIODOANTERIOR").map_or(0, |owed| owed.max(0));
    let with_owed = read.saturating_add(owed);
    let read = if with_owed == total { with_owed } else { read };
    Totals::Compared(vec![Check {
        kind: CheckKind::Billed,
        file: money(total),
        read: money(read),
    }])
}
