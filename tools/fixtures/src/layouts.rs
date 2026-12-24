//! The invented layouts. A new one is a new value in one of these lists.

use crate::layout::*;
use crate::{Currency, StatementLayout, WorkbookLayout};

pub static STATEMENTS: &[(&str, &StatementLayout)] = &[
    ("account-csv", &ACCOUNT),
    ("account-bom-csv", &ACCOUNT_BOM),
    ("account-windows-1252-csv", &ACCOUNT_WINDOWS_1252),
    ("account-cargo-abono-csv", &ACCOUNT_CARGO_ABONO),
    ("account-no-titles-csv", &ACCOUNT_NO_TITLES),
    ("card-csv", &CARD),
    ("card-long-cuotas-csv", &CARD_LONG_CUOTAS),
    ("card-dollars-csv", &CARD_DOLLARS),
    ("account-xlsx", &ACCOUNT_XLSX),
    ("account-text-dates-xlsx", &ACCOUNT_TEXT_DATES),
    ("account-1904-xlsx", &ACCOUNT_1904),
    ("account-cargo-abono-xlsx", &ACCOUNT_CARGO_ABONO_XLSX),
    ("card-xlsx", &CARD_XLSX),
    ("card-dollars-xlsx", &CARD_DOLLARS_XLSX),
];
pub static WORKBOOKS: &[(&str, &WorkbookLayout)] = &[
    ("workbook-sheet-per-month-xlsx", &SHEET_PER_MONTH),
    ("workbook-months-in-columns-xlsx", &MONTHS_IN_COLUMNS),
];

const fn column(title: &'static str, holds: Holds) -> Column {
    Column { title, holds }
}

pub(crate) static ACCOUNT: StatementLayout = StatementLayout {
    format: csv(';', Encoding::Utf8),
    currency: Currency::CLP,
    // The check digit is wrong on purpose, as in every RUT here.
    above: &[
        &["Banco Ficticio", "Cuenta corriente 000-000-1"],
        &["Titular", "Persona Imaginaria", "RUT 12.345.678-0"],
        &[],
    ],
    has_titles: true,
    columns: &[
        column("Fecha", Holds::Date),
        column("Descripción", Holds::Text),
        column("Monto", Holds::Amount(ChargeSign::Negative)),
        column("Saldo", Holds::Balance),
    ],
    decimal: ',',
    thousands: Some('.'),
    date: DateStyle::DayMonthYear,
    installments: InstallmentStyle::Short,
    below: &[],
};

const fn csv(separator: char, encoding: Encoding) -> Format {
    Format::Csv {
        separator,
        encoding,
    }
}

pub(crate) static ACCOUNT_BOM: StatementLayout = StatementLayout {
    format: csv(';', Encoding::Utf8Bom),
    ..ACCOUNT
};

pub(crate) static ACCOUNT_WINDOWS_1252: StatementLayout = StatementLayout {
    format: csv(';', Encoding::Windows1252),
    ..ACCOUNT
};

pub(crate) static ACCOUNT_CARGO_ABONO: StatementLayout = StatementLayout {
    format: csv(',', Encoding::Utf8),
    currency: Currency::CLP,
    above: &[],
    has_titles: true,
    columns: &[
        column("Detalle", Holds::Text),
        column("Fecha", Holds::Date),
        column("Sucursal", Holds::Other("Oficina Imaginaria")),
        column("Cargos", Holds::Charge),
        column("Abonos", Holds::Credit),
        column("Saldo", Holds::Balance),
    ],
    decimal: ',',
    thousands: None,
    date: DateStyle::YearMonthDay,
    installments: InstallmentStyle::Short,
    below: &[
        FooterLine::Totals("Totales"),
        FooterLine::Text(&["Documento ficticio, sin valor"]),
    ],
};

pub(crate) static ACCOUNT_NO_TITLES: StatementLayout = StatementLayout {
    format: csv('\t', Encoding::Utf8),
    above: &[],
    has_titles: false,
    ..ACCOUNT
};

pub(crate) static CARD: StatementLayout = StatementLayout {
    format: csv('|', Encoding::Utf8),
    currency: Currency::CLP,
    above: &[&["Tarjeta Ficticia", "XXXX-0000"], &[]],
    has_titles: true,
    columns: &[
        column("Fecha", Holds::Date),
        column("Comercio", Holds::Text),
        column("Categoría", Holds::Category),
        column("Cuota", Holds::Installment),
        column("Monto", Holds::Amount(ChargeSign::Positive)),
    ],
    decimal: ',',
    thousands: Some('.'),
    date: DateStyle::DayMonthYear,
    installments: InstallmentStyle::Short,
    below: &[
        FooterLine::Totals("Total a pagar"),
        FooterLine::Text(&["Consultas: tarjeta-ficticia.invalid"]),
    ],
};

pub(crate) static CARD_LONG_CUOTAS: StatementLayout = StatementLayout {
    format: csv(';', Encoding::Utf8),
    installments: InstallmentStyle::Long,
    ..CARD
};

pub(crate) static CARD_DOLLARS: StatementLayout = StatementLayout {
    format: csv(',', Encoding::Utf8),
    currency: Currency::USD,
    decimal: '.',
    thousands: Some(','),
    date: DateStyle::MonthDayYear,
    ..CARD
};

const fn xlsx(dates: DateCells) -> Format {
    Format::Xlsx {
        sheet: "Movimientos",
        dates,
    }
}

pub(crate) static ACCOUNT_XLSX: StatementLayout = StatementLayout {
    format: xlsx(DateCells::From1900),
    ..ACCOUNT
};

pub(crate) static ACCOUNT_DOLLARS_XLSX: StatementLayout = StatementLayout {
    currency: Currency::USD,
    ..ACCOUNT_XLSX
};

pub(crate) static ACCOUNT_TEXT_DATES: StatementLayout = StatementLayout {
    format: xlsx(DateCells::Text),
    ..ACCOUNT
};

pub(crate) static ACCOUNT_1904: StatementLayout = StatementLayout {
    format: xlsx(DateCells::From1904),
    ..ACCOUNT
};

pub(crate) static ACCOUNT_CARGO_ABONO_XLSX: StatementLayout = StatementLayout {
    format: xlsx(DateCells::From1900),
    ..ACCOUNT_CARGO_ABONO
};

pub(crate) static CARD_XLSX: StatementLayout = StatementLayout {
    format: xlsx(DateCells::From1900),
    ..CARD
};

pub(crate) static CARD_DOLLARS_XLSX: StatementLayout = StatementLayout {
    format: xlsx(DateCells::From1900),
    ..CARD_DOLLARS
};

/// "Otros" is under income and under expenses on purpose (DEC-511).
const PARTS: &[PartLayout] = &[
    PartLayout {
        part: Part::Income,
        title: "Ingresos",
        labels: &["Sueldo", "Otros"],
        total: "Total ingresos",
    },
    PartLayout {
        part: Part::Expense,
        title: "Gastos",
        labels: &["Arriendo", "Supermercado", "Cuentas", "Educación", "Otros"],
        total: "Total gastos",
    },
    PartLayout {
        part: Part::Savings,
        title: "Ahorros",
        labels: &["Fondo de emergencia", "Vacaciones"],
        total: "Total ahorros",
    },
];

/// The shape FR-IM-06 describes. The household's own arrives later, in words.
pub(crate) static SHEET_PER_MONTH: WorkbookLayout = WorkbookLayout {
    year: 2026,
    months: Months::SheetEach {
        sheets: [
            "Enero",
            "Febrero",
            "Marzo",
            "Abril",
            "Mayo",
            "Junio",
            "Julio",
            "Agosto",
            "Septiembre",
            "Octubre",
            "Noviembre",
            "Diciembre",
        ],
        summary: "Resumen",
    },
    parts: PARTS,
};

pub(crate) static MONTHS_IN_COLUMNS: WorkbookLayout = WorkbookLayout {
    year: 2026,
    months: Months::Columns { sheet: "2026" },
    parts: PARTS,
};

pub(crate) fn purpose(name: &str) -> &'static str {
    match name {
        "account-csv" => "Account: one signed amount, `;`, UTF-8, lines above the titles",
        "account-bom-csv" => "The same statement as `account-csv`, in UTF-8 with BOM",
        "account-windows-1252-csv" => "The same statement as `account-csv`, in Windows-1252",
        "account-cargo-abono-csv" => {
            "Account: cargo and abono columns, `,`, text before date, year first, totals"
        }
        "account-no-titles-csv" => "Account: tab separated, starts at the first movement",
        "card-csv" => "Card: charges without a sign, `|`, categories, cuotas as 03/12, totals",
        "card-long-cuotas-csv" => "Card: `;`, cuotas as \"Cuota 3 de 12\"",
        "card-dollars-csv" => "Card in dollars: cents, decimal point, month first",
        "account-xlsx" => "The same statement as `account-csv`, with date cells",
        "account-text-dates-xlsx" => "The same statement as `account-csv`, with dates as text",
        "account-1904-xlsx" => "The same statement as `account-csv`, with dates counted from 1904",
        "account-cargo-abono-xlsx" => "Account: cargo and abono columns, totals",
        "card-xlsx" => "Card: charges without a sign, categories, cuotas, totals",
        "card-dollars-xlsx" => "Card in dollars: number cells with cents",
        "workbook-sheet-per-month-xlsx" => {
            "Household workbook: a sheet per month with a column per day, planned amounts in a \
             summary, one label in two parts, one total that doesn't match"
        }
        "workbook-months-in-columns-xlsx" => {
            "Household workbook: one sheet, planned and actual columns per month, one label in \
             two parts, one total that doesn't match"
        }
        _ => panic!("say what {name} is for"),
    }
}
