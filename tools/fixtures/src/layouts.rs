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
];
pub static WORKBOOKS: &[(&str, &WorkbookLayout)] = &[];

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
        _ => panic!("say what {name} is for"),
    }
}
