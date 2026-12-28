//! Four invented PDF statements, two of a card and two of a current account, laid out as the ones
//! the app reads (`docs/06-statement-ingestion.md`). No bank is named: a layout is its titles.

use jiff::ToSpan;

use crate::pdf::{
    FONT_SIZE, Line, PdfLock, PdfObject, Style, amount_ending_at, drawn, ending_at, font, length,
    packed_pdf_of, pdf_of,
};
use crate::{Currency, Date, ExpectedRow, Installment, RowIssue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfLayout {
    /// Amounts with `$`, the payment in the column of the origin, coupons on page 1.
    CardOne,
    /// One run of text holds a whole line; every movement says its cuota.
    CardTwo,
    /// Two pages, a summary that repeats a fee, and the balances of each day.
    AccountOne,
    /// One page, in two standard fonts without widths; cash withdrawals have their own total.
    AccountTwo,
}

impl PdfLayout {
    pub const ALL: [Self; 4] = [
        Self::CardOne,
        Self::CardTwo,
        Self::AccountOne,
        Self::AccountTwo,
    ];

    /// The bank locks this one.
    pub fn is_locked(self) -> bool {
        matches!(self, Self::CardOne | Self::AccountOne)
    }

    fn style(self) -> Style {
        match self {
            Self::CardOne => Style::Moved,
            Self::CardTwo => Style::Runs,
            Self::AccountOne => Style::Spaced,
            Self::AccountTwo => Style::Standard,
        }
    }

    fn height(self) -> i64 {
        match self {
            Self::AccountOne => 905,
            _ => 792,
        }
    }
}

/// What a file has besides, or instead of, what its layout always has.
#[derive(Clone, Debug, Default)]
pub struct PdfOptions {
    pub password: Option<(PdfLock, &'static str)>,
    /// Everything this many points to the right.
    pub shift: i64,
    /// The period goes from December to January.
    pub crosses_year: bool,
    /// The account's movements go on in its second page.
    pub is_spread: bool,
    /// Not drawn, though the totals count it. By its place, from 0.
    pub without: Option<usize>,
    pub spoiled: Option<(usize, Spoiled)>,
    /// The file has none of its totals.
    pub has_no_totals: bool,
    /// On a card: part of the previous period was left owing, and is in the total.
    pub owing: i64,
    /// So many ordinary movements instead of the layout's; accounts only.
    pub many: Option<usize>,
    pub extra: Vec<PdfExtra>,
}

impl PdfOptions {
    /// Whether the movement at `index` can be read into a sum.
    fn counts(&self, index: usize) -> bool {
        let has_no_amount = [Spoiled::Amount, Spoiled::OnlyText]
            .iter()
            .any(|spoiled| self.spoils(index, *spoiled));
        self.without != Some(index) && !has_no_amount
    }

    fn spoils(&self, index: usize, what: Spoiled) -> bool {
        self.spoiled == Some((index, what))
    }

    /// Leaves only the description of a movement spoiled that way.
    fn spoil_line(&self, index: usize, text: &str, parts: &mut Vec<(i64, String)>) {
        if self.spoils(index, Spoiled::OnlyText) {
            parts.retain(|(_, part)| part == text);
        }
    }

    fn draws_date(&self, index: usize) -> bool {
        !self.spoils(index, Spoiled::NoDate) && !self.spoils(index, Spoiled::OnlyText)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spoiled {
    Date,
    Amount,
    /// Its date is not drawn.
    NoDate,
    /// Nothing but its description is drawn.
    OnlyText,
}

/// What no statement needs, for the limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfExtra {
    /// Blank pages.
    Pages(usize),
    /// Objects that nothing uses.
    Objects(usize),
    /// A list of so many numbers that nothing uses.
    Values(usize),
    /// Lists inside lists.
    Depth(usize),
    /// A page whose content is so many spaces.
    Unpacked(usize),
    /// A script, a link, an attachment and a file elsewhere.
    Actions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfCheckKind {
    /// A card's total billed.
    Billed,
    Charges,
    Credits,
    Closing,
    DayBalance(Date),
}

/// What the file says a sum is, and what its movements give, both as printed: on a card, positive
/// is owed. A day's balance starts from the one printed before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExpectedCheck {
    pub kind: PdfCheckKind,
    pub file_minor: i64,
    pub read_minor: i64,
}

#[derive(Clone, Debug)]
pub struct PdfFile {
    pub bytes: Vec<u8>,
    /// `row` is the movement's place in the file, from 1.
    pub rows: Vec<ExpectedRow>,
    /// Empty when the file has no totals.
    pub checks: Vec<ExpectedCheck>,
    /// Accounts only.
    pub closing_minor: Option<i64>,
}

pub fn pdf_statement(layout: PdfLayout, options: &PdfOptions) -> PdfFile {
    let start = if options.crosses_year {
        Date::constant(2026, 12, 10)
    } else {
        Date::constant(2026, 11, 2)
    };
    match layout {
        PdfLayout::CardOne | PdfLayout::CardTwo => card(layout, start, options),
        PdfLayout::AccountOne | PdfLayout::AccountTwo => account(layout, start, options),
    }
}

// --- The page ------------------------------------------------------------------------------

/// Hundredths of a point.
const POINT: i64 = 100;
const ROW: i64 = 10 * POINT;

#[derive(Default)]
struct Page {
    lines: Vec<Line>,
    y: i64,
}

impl Page {
    fn new(layout: PdfLayout) -> Self {
        Self {
            lines: Vec::new(),
            y: (layout.height() - 40) * POINT,
        }
    }

    /// Texts with where they start, in points, on the next line down.
    fn line(&mut self, texts: &[(i64, &str)]) {
        let part = |(x, text): &(i64, &str)| (x * POINT, (*text).to_owned());
        self.bold(texts.iter().map(part).collect());
    }

    fn exact(&mut self, parts: Vec<(i64, String)>) {
        self.put(false, parts);
    }

    fn bold(&mut self, parts: Vec<(i64, String)>) {
        self.put(true, parts);
    }

    fn put(&mut self, is_bold: bool, parts: Vec<(i64, String)>) {
        self.y -= ROW;
        let y = self.y;
        self.lines.push(Line { y, is_bold, parts });
    }

    fn gap(&mut self) {
        self.y -= ROW;
    }
}

fn file(layout: PdfLayout, mut pages: Vec<Page>, options: &PdfOptions) -> Vec<u8> {
    for part in pages
        .iter_mut()
        .flat_map(|p| &mut p.lines)
        .flat_map(|l| &mut l.parts)
    {
        part.0 += options.shift * POINT;
    }
    // A long page keeps every line above its lower edge.
    let depth = pages.iter().map(|p| p.y).min().unwrap_or(0).min(0);
    let mut contents: Vec<String> = pages
        .iter()
        .map(|page| {
            let up = |line: &Line| Line {
                y: line.y - depth,
                ..line.clone()
            };
            let lines: Vec<Line> = page.lines.iter().map(up).collect();
            drawn(layout.style(), &lines)
        })
        .collect();
    let mut others = Vec::new();
    let mut catalogue = String::new();
    let mut annotations = String::new();
    for extra in &options.extra {
        match *extra {
            PdfExtra::Pages(count) => contents.extend(vec![String::new(); count]),
            PdfExtra::Unpacked(count) => contents.push(" ".repeat(count)),
            PdfExtra::Objects(count) => others.extend(vec![PdfObject::plain("[]"); count]),
            PdfExtra::Values(count) => {
                others.push(PdfObject::plain(format!("[{}]", "0 ".repeat(count))));
            }
            PdfExtra::Depth(count) => {
                let lists = "[".repeat(count) + &"]".repeat(count);
                others.push(PdfObject::plain(lists));
            }
            PdfExtra::Actions => {
                catalogue += " /OpenAction <</S /JavaScript /JS (app.alert 1)>> /Names \
                              <</EmbeddedFiles <</Names [(otro.txt) <</Type /Filespec \
                              /F (otro.txt)>>]>>>>";
                annotations += " /Annots [<</Subtype /Link /Rect [0 0 600 700] \
                                /A <</S /URI /URI (http://banco-ficticio.invalid/)>>>> \
                                <</Subtype /Link /Rect [0 0 600 700] \
                                /A <</S /GoToR /F (/etc/ficticio) /D [0 /Fit]>>>>]";
            }
        }
    }

    // Catalogue, page list, the font, then each page and its content, then what nothing uses.
    let mut objects = vec![PdfObject::plain(format!(
        "<</Type /Catalog /Pages 2 0 R{catalogue}>>"
    ))];
    let letters = font(layout.style(), 3);
    let first = 3 + letters.len();
    let fonts = match layout.style() {
        Style::Standard => "/F1 3 0 R /F2 4 0 R",
        _ => "/F1 3 0 R",
    };
    let kids = (0..contents.len()).map(|i| format!("{} 0 R", first + 2 * i));
    objects.push(PdfObject::plain(format!(
        "<</Type /Pages /Count {} /Kids [{}] /MediaBox [0 0 612 {}]>>",
        contents.len(),
        kids.collect::<Vec<_>>().join(" "),
        layout.height() - depth / POINT,
    )));
    objects.extend(letters);
    for (i, content) in contents.into_iter().enumerate() {
        objects.push(PdfObject::plain(format!(
            "<</Type /Page /Parent 2 0 R /Resources <</Font <<{fonts}>>>> \
             /Contents {} 0 R{annotations}>>",
            first + 2 * i + 1
        )));
        objects.push(PdfObject::stream("", content));
    }
    objects.extend(others);
    // The oldest lock is older than packing.
    let can_pack = matches!(options.password, None | Some((PdfLock::Aes256, _)));
    if layout == PdfLayout::CardTwo && can_pack && options.extra.is_empty() {
        packed_pdf_of(&objects, options.password)
    } else {
        pdf_of(&objects, options.password)
    }
}

// --- Amounts and dates ---------------------------------------------------------------------

/// Whole pesos, with a point every three digits.
fn pesos(amount: i64) -> String {
    let digits = amount.unsigned_abs().to_string();
    let mut text = String::from(if amount < 0 { "-" } else { "" });
    for (i, digit) in digits.char_indices() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('.');
        }
        text.push(digit);
    }
    text
}

fn day_month(date: Date) -> String {
    format!("{:02}/{:02}", date.day(), date.month())
}

fn full(date: Date) -> String {
    format!("{}/{:04}", day_month(date), date.year())
}

/// `text`, spoiled when it is what `options` spoils in the movement at `index`.
fn printed(options: &PdfOptions, index: usize, what: Spoiled, text: String) -> String {
    if !options.spoils(index, what) {
        return text;
    }
    let first_digit = text.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
    let (start, rest) = text.split_at(first_digit);
    format!("{start}Z{}", &rest[1..])
}

/// What a reader should make of a movement, spoiled or not.
fn expected(
    options: &PdfOptions,
    index: usize,
    row: usize,
    (date, text, amount): (Date, &str, i64),
    balance_minor: Option<i64>,
    installment: Option<Installment>,
) -> ExpectedRow {
    let issues = match options.spoiled {
        Some((at, spoiled)) if at == index => match spoiled {
            Spoiled::Date => vec![RowIssue::DateUnreadable],
            Spoiled::NoDate => vec![RowIssue::DateMissing],
            Spoiled::Amount => vec![RowIssue::AmountUnreadable],
            Spoiled::OnlyText => vec![RowIssue::DateMissing, RowIssue::AmountMissing],
        },
        _ => Vec::new(),
    };
    let is_whole = !options.spoils(index, Spoiled::OnlyText);
    let has_date = options.draws_date(index) && !options.spoils(index, Spoiled::Date);
    ExpectedRow {
        row: u32::try_from(row).expect("few rows"),
        date: has_date.then_some(date),
        text: text.into(),
        amount_minor: options.counts(index).then_some(amount),
        currency: Currency::CLP,
        balance_minor: balance_minor.filter(|_| is_whole),
        installment: installment.filter(|_| is_whole),
        category: None,
        issues,
        is_skipped: false,
        case: None,
    }
}

// --- Current accounts ----------------------------------------------------------------------

/// The column of the file's totals that a movement is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Deposit,
    OtherCredit,
    Cheque,
    OtherCharge,
    /// Only the second account sums it apart.
    Cash,
    Tax,
}

#[derive(Clone)]
struct AccountLine {
    /// From the period's first day.
    day: i64,
    text: String,
    document: Option<&'static str>,
    /// Money out is negative.
    amount: i64,
    group: Group,
}

const OPENING: i64 = 500_000;
const FEE: &str = "COMISION MANTENCION FICTICIA";

fn account_lines() -> Vec<AccountLine> {
    let line = |day, text: &str, document, amount, group| AccountLine {
        day,
        text: text.into(),
        document,
        amount,
        group,
    };
    use Group::{Cheque, Deposit, OtherCharge, OtherCredit, Tax};
    vec![
        // "PAGO" is money in here and money out below: only the column tells.
        line(
            0,
            "PAGO SUELDO EMPRESA FICTICIA",
            Some("0000101"),
            1_450_000,
            OtherCredit,
        ),
        line(
            1,
            "PAGO CUENTA LUZ INVENTADA",
            Some("0000102"),
            -38_450,
            OtherCharge,
        ),
        line(1, "COMPRA ALMACEN FICTICIO", None, -21_990, OtherCharge),
        line(
            3,
            "CHEQUE COBRADO FICTICIO",
            Some("0000103"),
            -120_000,
            Cheque,
        ),
        line(
            8,
            "TRANSFERENCIA A PERSONA IMAGINARIA",
            Some("0000104"),
            -300_000,
            OtherCharge,
        ),
        line(
            8,
            "TRANSFERENCIA DE PERSONA IMAGINARIA",
            Some("0000105"),
            55_000,
            OtherCredit,
        ),
        line(12, "DEPOSITO EN EFECTIVO FICTICIO", None, 80_000, Deposit),
        line(17, "IMPUESTO INVENTADO", None, -1_234, Tax),
        line(20, FEE, Some("0000106"), -5_990, OtherCharge),
        line(23, "COMPRA LIBRERIA IMAGINARIA", None, -950, OtherCharge),
        line(
            29,
            "PAGO TARJETA FICTICIA",
            Some("0000107"),
            -210_000,
            OtherCharge,
        ),
    ]
}

/// Where an account's columns are: texts start at the first four and amounts end at the others.
struct AccountColumns {
    date: i64,
    text: i64,
    branch: i64,
    document: i64,
    charge: i64,
    credit: i64,
    balance: i64,
}

fn account(layout: PdfLayout, start: Date, options: &PdfOptions) -> PdfFile {
    let is_one = layout == PdfLayout::AccountOne;
    let at = if is_one {
        AccountColumns {
            date: 34,
            text: 112,
            branch: 70,
            document: 327,
            charge: 440,
            credit: 520,
            balance: 600,
        }
    } else {
        AccountColumns {
            date: 21,
            text: 58,
            // Ten points before its title.
            branch: 232,
            document: 304,
            charge: 415,
            credit: 500,
            balance: 590,
        }
    };
    let mut movements = match options.many {
        None => account_lines(),
        Some(count) => (0..count)
            .map(|i| AccountLine {
                day: i64::try_from(i * 29 / count).expect("a day"),
                text: "COMPRA FICTICIA".into(),
                document: None,
                amount: -1,
                group: Group::OtherCharge,
            })
            .collect(),
    };
    if !is_one && let Some(small) = movements.iter_mut().find(|m| m.amount == -950) {
        small.text = "GIRO CAJERO INVENTADO".into();
        small.group = Group::Cash;
    }
    let end = start + 29.days();
    let is_drawn = |index: usize| options.without != Some(index);
    let closing = OPENING + movements.iter().map(|m| m.amount).sum::<i64>();

    let header = |page: &mut Page, number: usize| {
        let (from, to) = (full(start), full(end));
        if is_one {
            page.line(&[(34, "CARTOLA"), (480, &format!("PAGINA {number} DE 2"))]);
            page.line(&[(34, "TITULAR FICTICIO")]);
            page.line(&[(34, "DESDE"), (70, &from), (140, "HASTA"), (180, &to)]);
            page.gap();
            page.line(&[(34, "DETALLE DE MOVIMIENTOS"), (557, "SALDOS DIARIOS")]);
            page.line(&[(390, "CHEQUES Y"), (472, "DEPOSITOS Y")]);
            page.line(&[
                (34, "FECHA"),
                (70, "SUCURSAL"),
                (196, "DESCRIPCION"),
                (332, "Nº DCTO"),
                (390, "OTROS CARGOS"),
                (472, "OTROS ABONOS"),
                (557, "SALDO"),
            ]);
        } else {
            page.line(&[(21, "TITULAR FICTICIO")]);
            page.line(&[(21, "DESDE"), (58, &from), (140, "HASTA"), (180, &to)]);
            page.gap();
            page.line(&[(354, "MONTO CHEQUES"), (433, "MONTO DEPOSITOS")]);
            page.line(&[
                (21, "FECHA"),
                (88, "DETALLE DE TRANSACCION"),
                (242, "SUCURSAL"),
                (304, "Nº DOCTO"),
                (354, "O CARGOS"),
                (433, "O ABONOS"),
                (539, "SALDO"),
            ]);
            page.line(&[(21, "DIA/MES")]);
        }
    };
    let ending_in = |is_bold: bool, end: i64, text: &str| {
        let x = amount_ending_at(end * POINT, text, layout.style(), is_bold);
        (x, text.to_owned())
    };
    let ending = |end: i64, text: &str| ending_in(false, end, text);
    let balance_line = |page: &mut Page, date: Date, text: &str, amount: i64| {
        page.exact(vec![
            (at.date * POINT, day_month(date)),
            (at.text * POINT, text.into()),
            ending(at.balance, &pesos(amount)),
        ]);
    };

    let under_table = |page: &mut Page| {
        page.gap();
        page.line(&[(39, "INFORMACION DE SERVICIOS FICTICIOS")]);
    };

    let mut pages = vec![Page::new(layout)];
    header(&mut pages[0], 1);
    if !is_one && !options.has_no_totals {
        balance_line(&mut pages[0], start, "SALDO INICIAL", OPENING);
    }
    let (mut rows, mut checks) = (Vec::new(), Vec::new());
    let (mut balance, mut read) = (OPENING, OPENING);
    // The last balance printed, with what was read after it: a missing line shows on its own day.
    let mut since_balance = OPENING;
    // Where the second page starts: in the middle, or after every movement.
    let turn = if options.is_spread {
        movements.len() / 2
    } else {
        movements.len()
    };
    for (index, movement) in movements.iter().enumerate() {
        if is_one && index == turn {
            under_table(&mut pages[0]);
            pages.push(Page::new(layout));
            header(&mut pages[1], 2);
        }
        let date = start + movement.day.days();
        balance += movement.amount;
        let is_last = movements
            .get(index + 1)
            .is_none_or(|next| next.day != movement.day);
        if options.counts(index) {
            read += movement.amount;
            since_balance += movement.amount;
        }
        if is_drawn(index) {
            let mut parts = Vec::new();
            if options.draws_date(index) {
                let date = printed(options, index, Spoiled::Date, day_month(date));
                parts.push((at.date * POINT, date));
            }
            parts.push((at.text * POINT, movement.text.clone()));
            if options.many.is_none() {
                parts.push((at.branch * POINT, "CENTRO".into()));
            }
            parts.extend(movement.document.map(|d| (at.document * POINT, d.into())));
            let column = if movement.amount < 0 {
                at.charge
            } else {
                at.credit
            };
            let amount = pesos(movement.amount.abs());
            let amount = printed(options, index, Spoiled::Amount, amount);
            parts.push(ending(column, &amount));
            if is_last {
                parts.push(ending(at.balance, &pesos(balance)));
            }
            options.spoil_line(index, &movement.text, &mut parts);
            let page = pages.last_mut().expect("a page");
            page.exact(parts);
            let what = (date, movement.text.as_str(), movement.amount);
            let shown = is_last.then_some(balance);
            rows.push(expected(options, index, rows.len() + 1, what, shown, None));
            if is_last {
                checks.push(ExpectedCheck {
                    kind: PdfCheckKind::DayBalance(date),
                    file_minor: balance,
                    read_minor: since_balance,
                });
                since_balance = balance;
            }
        }
    }
    if is_one && pages.len() == 1 {
        under_table(&mut pages[0]);
        pages.push(Page::new(layout));
        header(&mut pages[1], 2);
    }

    let page = pages.last_mut().expect("a page");
    if is_one {
        under_table(page);
        page.gap();
        page.line(&[(34, "RESUMEN DE COMISIONES")]);
        if let Some(fee) = movements.iter().find(|m| m.text == FEE) {
            // As above, and in the column of the charges: it must not count again.
            page.exact(vec![
                (at.date * POINT, day_month(start + fee.day.days())),
                (at.text * POINT, FEE.into()),
                ending(at.charge, &pesos(fee.amount.abs())),
            ]);
        }
    } else if !options.has_no_totals {
        balance_line(page, end, "SALDO FINAL", closing);
        page.gap();
        page.line(&[(63, "RETENCION A 1 DIA"), (240, "RETENCION A 2 DIAS")]);
        page.gap();
        // The last one ends where the balances do.
        page.bold([106, 330, 590].map(|end| ending_in(true, end, "0")).into());
    }
    let total = |movements: &[AccountLine], group: Group| -> i64 {
        let of_group = movements.iter().filter(|m| m.group == group);
        of_group.map(|m| m.amount.abs()).sum()
    };
    if !options.has_no_totals {
        page.gap();
        let of = |group| pesos(total(&movements, group));
        if is_one {
            let totals = [
                (34, "SALDO INICIAL", pesos(OPENING)),
                (112, "DEPOSITOS", of(Group::Deposit)),
                (190, "OTROS ABONOS", of(Group::OtherCredit)),
                (270, "CHEQUES", of(Group::Cheque)),
                (340, "OTROS CARGOS", of(Group::OtherCharge)),
                (430, "IMPUESTOS", of(Group::Tax)),
                (520, "SALDO FINAL", pesos(closing)),
            ];
            page.line(&totals.each_ref().map(|(x, title, _)| (*x, *title)));
            page.line(
                &totals
                    .each_ref()
                    .map(|(x, _, amount)| (*x, amount.as_str())),
            );
        } else {
            // Where each title starts and its amount ends: a short one starts after its title.
            let totals = [
                (43, "DEPOSITOS", 106, Group::Deposit),
                (139, "CHEQUES", 203, Group::Cheque),
                (220, "OTROS ABONOS", 290, Group::OtherCredit),
                (311, "OTROS CARGOS", 383, Group::OtherCharge),
                (394, "GIROS CAJERO AUTOMATICO", 507, Group::Cash),
                (532, "IMPUESTOS", 590, Group::Tax),
            ];
            page.line(&totals.map(|(x, title, ..)| (x, title)));
            page.gap();
            let amount =
                |(_, _, end, group): (i64, &str, i64, Group)| ending_in(true, end, &of(group));
            page.bold(totals.map(amount).into());
        }
    }

    if options.has_no_totals {
        checks.clear();
    } else {
        let drawn: Vec<AccountLine> = (0..)
            .zip(&movements)
            .filter(|(index, _)| options.counts(*index))
            .map(|(_, m)| m.clone())
            .collect();
        let sum = |movements: &[AccountLine], groups: &[Group]| -> i64 {
            groups.iter().map(|group| total(movements, *group)).sum()
        };
        for (kind, groups) in [
            (
                PdfCheckKind::Charges,
                [Group::Cheque, Group::OtherCharge, Group::Cash, Group::Tax].as_slice(),
            ),
            (
                PdfCheckKind::Credits,
                [Group::Deposit, Group::OtherCredit].as_slice(),
            ),
        ] {
            checks.push(ExpectedCheck {
                kind,
                file_minor: sum(&movements, groups),
                read_minor: sum(&drawn, groups),
            });
        }
        checks.push(ExpectedCheck {
            kind: PdfCheckKind::Closing,
            file_minor: closing,
            read_minor: read,
        });
    }
    PdfFile {
        bytes: file(layout, pages, options),
        rows,
        checks,
        closing_minor: Some(closing),
    }
}

// --- Cards ---------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    National,
    International,
    Fees,
}

struct CardLine {
    /// From the period's first day; a later cuota was bought long before.
    day: i64,
    place: &'static str,
    text: &'static str,
    /// Beside the description: "CUOTA COMERCIO", "COMPRAS P.A.T.".
    note: &'static str,
    origin: String,
    total: i64,
    cuota: Option<(u8, u8)>,
    /// Billed this month; a payment or a refund is negative.
    month: i64,
    is_payment: bool,
    part: Part,
}

const PAID: i64 = 210_000;
const REFUND: i64 = 15_990;

fn purchase(day: i64, place: &'static str, text: &'static str, month: i64) -> CardLine {
    CardLine {
        day,
        place,
        text,
        note: "",
        origin: String::new(),
        total: month,
        cuota: None,
        month,
        is_payment: false,
        part: Part::National,
    }
}

fn card_lines(layout: PdfLayout) -> Vec<CardLine> {
    let payment = CardLine {
        is_payment: true,
        ..purchase(4, "", "MONTO CANCELADO", -PAID)
    };
    let in_cuotas = |day, text, total, cuota, month| CardLine {
        note: "CUOTA COMERCIO",
        total,
        cuota: Some(cuota),
        ..purchase(day, "SANTIAGO", text, month)
    };
    if layout == PdfLayout::CardOne {
        let abroad = |day, place, text, origin: &str, month| CardLine {
            origin: origin.into(),
            ..purchase(day, place, text, month)
        };
        return vec![
            payment,
            purchase(2, "PROVIDENCIA", "ALMACÉN INVENTADO", 45_990),
            // Bought months before; the first two cuotas are in no file.
            in_cuotas(-70, "MUEBLERÍA INVENTADA", 119_880, (3, 12), 9_990),
            abroad(
                5,
                "WWW.TIENDA-FICTICIA.CL",
                "TIENDA FICTICIA",
                "CL 12.990,00",
                12_990,
            ),
            abroad(9, "000 000 0000", "SERVICIO IMAGINARIO", "US 45,30", 43_215),
            in_cuotas(11, "ZAPATERÍA IMAGINARIA", 60_000, (1, 3), 20_450),
            CardLine {
                note: "COMPRAS P.A.T.",
                ..purchase(15, "", "SEGURO FICTICIO", 18_700)
            },
            // An ordinary purchase, whatever its first word says.
            purchase(20, "SANTIAGO", "PAGO EN LINEA TIENDA INVENTADA", 7_500),
        ];
    }
    let once = |line: CardLine| CardLine {
        cuota: Some((1, 1)),
        ..line
    };
    vec![
        once(payment),
        once(purchase(2, "SANTIAGO", "ALMACÉN INVENTADO", 45_990)),
        in_cuotas(-70, "MUEBLERÍA INVENTADA", 119_880, (3, 12), 10_990),
        in_cuotas(11, "ZAPATERÍA IMAGINARIA", 60_000, (1, 3), 20_450),
        once(purchase(
            20,
            "SANTIAGO",
            "PAGO EN LINEA TIENDA INVENTADA",
            7_500,
        )),
        once(CardLine {
            part: Part::International,
            ..purchase(9, "", "SERVICIO IMAGINARIO 10 USD", 9_540)
        }),
        once(CardLine {
            part: Part::Fees,
            ..purchase(16, "", "COMISIÓN FICTICIA", 3_200)
        }),
        once(CardLine {
            part: Part::Fees,
            ..purchase(18, "", "DEVOLUCIÓN ALMACÉN INVENTADO", -REFUND)
        }),
    ]
}

fn card(layout: PdfLayout, start: Date, options: &PdfOptions) -> PdfFile {
    let lines = card_lines(layout);
    let end = start + 29.days();
    let due = end + 15.days();
    let is_one = layout == PdfLayout::CardOne;
    let billed = |lines: &mut dyn Iterator<Item = &CardLine>| -> i64 {
        lines.filter(|l| !l.is_payment).map(|l| l.month).sum()
    };
    let total = billed(&mut lines.iter()) + options.owing;
    let drawn_lines = (0..)
        .zip(&lines)
        .filter(|(index, _)| options.without != Some(*index));
    let counted = drawn_lines.clone().filter(|(i, _)| options.counts(*i));
    let read = billed(&mut counted.map(|(_, line)| line));
    // Only what was left owing is in the total. Without it the first card still prints a balance,
    // and the second one has money in its favour.
    let previous = match options.owing {
        0 if is_one => PAID,
        0 => -REFUND,
        owing => owing,
    };

    let rows: Vec<ExpectedRow> = drawn_lines
        .clone()
        .enumerate()
        .map(|(place, (index, line))| {
            let what = (start + line.day.days(), line.text, -line.month);
            let cuota = line.cuota.map(|(number, of)| Installment { number, of });
            expected(options, index, place + 1, what, None, cuota)
        })
        .collect();
    let mut checks = Vec::new();
    if !options.has_no_totals {
        checks.push(ExpectedCheck {
            kind: PdfCheckKind::Billed,
            file_minor: total,
            // What was left owing explains its part of the total.
            read_minor: read + options.owing,
        });
    }

    let summary = CardSummary {
        period: (full(start), full(end)),
        before: (full(start - 30.days()), full(start - 1.day())),
        due: full(due),
        total: (!options.has_no_totals).then_some(total),
        previous,
    };
    let drawn_lines: Vec<(usize, &CardLine)> = drawn_lines.collect();
    let pages = if is_one {
        first_card(&drawn_lines, start, &summary, options)
    } else {
        second_card(&drawn_lines, start, &summary, options)
    };
    PdfFile {
        bytes: file(layout, pages, options),
        rows,
        checks,
        closing_minor: None,
    }
}

struct CardSummary {
    period: (String, String),
    before: (String, String),
    due: String,
    /// `None` when the file has no totals.
    total: Option<i64>,
    previous: i64,
}

fn first_card(
    lines: &[(usize, &CardLine)],
    start: Date,
    summary: &CardSummary,
    options: &PdfOptions,
) -> Vec<Page> {
    let layout = PdfLayout::CardOne;
    let money = |amount: i64| format!("$ {}", pesos(amount));
    let ending = |end: i64, text: String| (ending_at(end * POINT, &text), text);
    let titles = |page: &mut Page| {
        page.line(&[
            (40, "LUGAR DE"),
            (103, "FECHA DE"),
            (152, "DESCRIPCIÓN OPERACIÓN"),
            (395, "MONTO ORIGEN"),
            (450, "MONTO TOTAL"),
            (515, "CARGO DEL MES"),
        ]);
        page.line(&[
            (40, "OPERACIÓN"),
            (103, "OPERACIÓN"),
            (152, "O COBRO"),
            (395, "OPERACIÓN"),
            (450, "A PAGAR"),
            (502, "NºCUOTA"),
            (542, "VALOR CUOTA"),
        ]);
        page.line(&[(542, "MENSUAL")]);
    };
    let (from, to) = (&summary.period.0, &summary.period.1);
    let mut first = Page::new(layout);
    first.line(&[(
        40,
        "ESTADO DE CUENTA EN MONEDA NACIONAL DE TARJETA DE CRÉDITO",
    )]);
    first.line(&[(40, "TITULAR FICTICIO")]);
    first.line(&[(40, "PERÍODO FACTURADO"), (152, from), (220, to)]);
    first.line(&[(40, "PAGAR HASTA"), (152, &summary.due)]);
    first.line(&[
        (40, "1.PERÍODO ANTERIOR"),
        (152, &summary.before.0),
        (220, &summary.before.1),
    ]);
    first.line(&[
        (40, "MONTO FACTURADO PERÍODO ANTERIOR"),
        (300, &money(PAID + options.owing)),
    ]);
    first.line(&[(40, "MONTO PAGADO PERÍODO ANTERIOR"), (300, &money(-PAID))]);
    if summary.total.is_some() {
        first.line(&[
            (40, "SALDO ADEUDADO FINAL PERÍODO ANTERIOR"),
            (300, &money(summary.previous)),
        ]);
    }
    first.gap();
    titles(&mut first);
    if let Some(total) = summary.total {
        first.line(&[
            (40, "1. TOTAL OPERACIONES"),
            (560, &money(total - options.owing)),
        ]);
        // The section's total again, where a movement has its amount.
        first.exact(vec![
            (148 * POINT, "MOVIMIENTOS TARJETA XXXX-0000".into()),
            (554 * POINT, "$".into()),
            ending(594, pesos(total - options.owing)),
        ]);
    }

    let mut second = Page::new(layout);
    titles(&mut second);
    for (index, line) in lines {
        let mut parts = Vec::new();
        if !line.place.is_empty() {
            parts.push((40 * POINT, line.place.to_owned()));
        }
        if options.draws_date(*index) {
            let date = full(start + line.day.days());
            parts.push((111 * POINT, printed(options, *index, Spoiled::Date, date)));
        }
        parts.push((149 * POINT, line.text.into()));
        if line.is_payment {
            let amount = printed(options, *index, Spoiled::Amount, money(line.month));
            parts.push((408 * POINT, amount));
        } else {
            if !line.note.is_empty() {
                parts.push((272 * POINT, line.note.into()));
            }
            if let Some((number, of)) = line.cuota {
                parts.push((367 * POINT, "0,00 %".into()));
                parts.push((416 * POINT, money(line.total)));
                parts.push((469 * POINT, money(line.total)));
                parts.push((516 * POINT, format!("{number:02}/{of:02}")));
            }
            if let Some((country, origin)) = line.origin.split_once(' ') {
                parts.push((396 * POINT, country.into()));
                parts.push((412 * POINT, origin.into()));
            }
            let amount = format!("${}", pesos(line.month));
            let amount = printed(options, *index, Spoiled::Amount, amount);
            parts.push(ending(600, amount));
        }
        options.spoil_line(*index, line.text, &mut parts);
        let page = if *index < 4 { &mut first } else { &mut second };
        page.exact(parts);
    }

    // Two coupons that repeat dates, totals and the payment's words.
    first.y = 160 * POINT;
    for _ in 0..2 {
        let total = money(summary.total.unwrap_or(0));
        first.line(&[(40, "CUPÓN DE PAGO"), (111, &summary.due)]);
        first.line(&[(111, to), (149, "MONTO CANCELADO"), (408, &total)]);
        // To be filled in by hand.
        first.line(&[
            (40, "MONTO TOTAL FACTURADO A PAGAR"),
            (300, "MONTO MÍNIMO A PAGAR"),
        ]);
        first.gap();
    }
    for title in [
        "2. PRODUCTOS O SERVICIOS VOLUNTARIAMENTE CONTRATADOS",
        "3. CARGOS, COMISIONES, IMPUESTOS Y ABONOS",
        "4. INFORMACION COMPRAS EN CUOTAS EN EL PERIODO",
    ] {
        second.gap();
        second.line(&[(40, title), (580, "$ 0")]);
    }
    // Written as a movement: it only informs.
    second.exact(vec![
        (40 * POINT, "SANTIAGO".into()),
        (111 * POINT, full(start + 11.days())),
        (149 * POINT, "ZAPATERÍA IMAGINARIA".into()),
        (416 * POINT, money(60_000)),
        (469 * POINT, money(61_350)),
        (516 * POINT, "01/03".into()),
        ending(600, format!("${}", pesos(20_450))),
    ]);
    let mut third = Page::new(layout);
    third.line(&[(40, "INFORMACIÓN FICTICIA SIN MOVIMIENTOS")]);
    if let Some(total) = summary.total {
        // Another title follows the amount.
        third.exact(vec![
            (43 * POINT, "MONTO TOTAL FACTURADO A PAGAR".into()),
            (297 * POINT, "$".into()),
            ending(337, pesos(total)),
            (369 * POINT, "PRÓXIMO PERÍODO FICTICIO".into()),
        ]);
    }
    vec![first, second, third]
}

fn second_card(
    lines: &[(usize, &CardLine)],
    start: Date,
    summary: &CardSummary,
    options: &PdfOptions,
) -> Vec<Page> {
    let layout = PdfLayout::CardTwo;
    // On top of every page. Its last word goes past the start of the original amounts.
    let headed = || {
        let mut page = Page::new(layout);
        page.line(&[(57, "TARJETA"), (100, "************0000")]);
        page.y -= 4 * POINT;
        let at = |tenths: i64, text: &str| (tenths * POINT / 10, text.to_owned());
        // Where it starts, a date that can be read is left after the cut at the date's column.
        let date = full(start + 27.days());
        page.bold(vec![
            at(573, "FECHA"),
            at(917, &date),
            at(3_649, "IMAGINARIA"),
        ]);
        page.y -= 15 * POINT;
        page.bold(vec![
            at(461, "2. PERIODO FICTICIO"),
            at(5_015, "CARGO DEL MES"),
        ]);
        page
    };
    let mut first = headed();
    first.line(&[(50, "ESTADO DE CUENTA")]);
    first.line(&[(50, "TITULAR FICTICIO")]);
    first.line(&[(50, "TARJETA ************0000")]);
    first.line(&[
        (50, "PERIODO FACTURADO"),
        (150, &summary.period.0),
        (220, &summary.period.1),
    ]);
    first.line(&[(50, "PAGAR HASTA"), (150, &summary.due)]);
    first.line(&[
        (50, "MONTO FACTURADO PERIODO ANTERIOR"),
        (300, &pesos(PAID + options.owing)),
    ]);
    if let Some(total) = summary.total {
        first.line(&[
            (50, "SALDO ADEUDADO FINAL PERIODO ANTERIOR"),
            (300, &pesos(summary.previous)),
        ]);
        first.line(&[(50, "MONTO TOTAL FACTURADO A PAGAR"), (300, &pesos(total))]);
    }
    let movement = |page: &mut Page, index: usize, line: &CardLine| {
        let mut parts = Vec::new();
        if !line.place.is_empty() {
            parts.push((50 * POINT, line.place.to_owned()));
        }
        // The description starts where the date ends, with no space.
        let date = full(start + line.day.days());
        // A little before their title.
        let date_start = 99 * POINT - 130;
        if options.draws_date(index) {
            let date = printed(options, index, Spoiled::Date, date.clone());
            parts.push((date_start, date));
        }
        parts.push((date_start + length(&date), line.text.into()));
        let total = pesos(line.total);
        let total_start = ending_at(480 * POINT, &total);
        if line.is_payment {
            // The minus of the total touches the amount before it.
            let origin = pesos(-line.total);
            parts.push((ending_at(total_start, &origin), origin));
        } else {
            let origin = pesos(line.total);
            parts.push((ending_at(440 * POINT, &origin), origin));
        }
        parts.push((total_start, total));
        let (number, of) = line.cuota.expect("every line of this card has one");
        parts.push((505 * POINT, format!("{number}/{of}")));
        let amount = printed(options, index, Spoiled::Amount, pesos(line.month));
        parts.push((ending_at(572 * POINT, &amount), amount));
        options.spoil_line(index, line.text, &mut parts);
        page.exact(parts);
    };
    let holder = |page: &mut Page| page.line(&[(50, "************0000 - TITULAR FICTICIO")]);
    let section = |page: &mut Page, part: Part| {
        for (index, line) in lines.iter().filter(|(_, line)| line.part == part) {
            movement(page, *index, line);
        }
    };

    let mut second = headed();
    second.line(&[
        (50, "LUGAR DE"),
        (99, "FECHA DE"),
        (160, "DESCRIPCIÓN OPERACIÓN"),
        (396, "MONTO OPERACIÓN"),
        (457, "MONTO TOTAL"),
        (529, "VALOR CUOTA"),
    ]);
    second.line(&[
        (50, "OPERACIÓN"),
        (99, "OPERACIÓN"),
        (160, "O COBRO"),
        (396, "O COBRO ($/USD)"),
        (457, "A PAGAR ($)"),
        (497, "Nº CUOTA"),
        (529, "MENSUAL ($)"),
    ]);
    second.line(&[(50, "1.TOTAL OPERACIONES NACIONALES")]);
    holder(&mut second);
    section(&mut second, Part::National);
    // Two and a half rows down.
    second.y -= 16 * POINT;
    // Each is one text across every column.
    let across = "FICTICIA QUE CRUZA TODAS LAS COLUMNAS DE LA TABLA ".repeat(3);
    for note in ["(*) NOTA", "(**) OTRA NOTA", "(***) NOTA FINAL"] {
        second.line(&[(28, &format!("{note} {across}"))]);
    }

    // No titles on this page.
    let mut third = headed();
    third.line(&[(50, "2.TOTAL OPERACIONES INTERNACIONALES")]);
    holder(&mut third);
    section(&mut third, Part::International);
    third.line(&[(50, "3.PRODUCTOS O SERVICIOS VOLUNTARIAMENTE CONTRATADOS")]);
    third.line(&[(50, "3.CARGOS, COMISIONES, IMPUESTOS Y ABONOS")]);
    holder(&mut third);
    section(&mut third, Part::Fees);

    let mut fourth = headed();
    fourth.line(&[(50, "4.INFORMACIÓN COMPRAS EN CUOTAS EN PERIODO")]);
    holder(&mut fourth);
    let cuota = |line: &&(usize, &CardLine)| line.1.cuota == Some((1, 3));
    if let Some((_, line)) = lines.iter().find(cuota) {
        movement(&mut fourth, usize::MAX, line);
    }
    let mut fifth = headed();
    fifth.line(&[(50, "INFORMACIÓN FICTICIA SIN MOVIMIENTOS")]);
    vec![first, second, third, fourth, fifth]
}

const _: () = assert!(FONT_SIZE < 10, "a line is 10 points high");
