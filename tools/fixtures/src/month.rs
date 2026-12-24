//! One invented household month across several files, with a case for each matching rule.

use std::collections::HashSet;

use crate::random::Random;
use crate::statement::Table;
use crate::{Currency, Date, Fixture, Installment, Movement, StatementLayout, layouts};

/// The files are in the catalogue too, under the same names.
#[derive(Clone, Debug)]
pub struct HouseholdMonth {
    pub files: Vec<MonthFile>,
    pub card: CardDays,
    /// What the test should record before importing.
    pub recorded: Vec<Recorded>,
}

/// The days to give the card, so that its cuotas are due when their lines say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardDays {
    pub statement_day: i8,
    /// After the statement day, so in the same month.
    pub due_day: i8,
}

#[derive(Clone, Debug)]
pub struct MonthFile {
    pub account: &'static str,
    pub fixture: Fixture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub id: &'static str,
    pub account: &'static str,
    pub kind: RecordedKind,
    pub date: Date,
    pub text: String,
    /// On `account`, money out negative. For a purchase in cuotas, the whole purchase.
    pub amount_minor: i64,
    pub currency: Currency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedKind {
    Movement,
    /// `to` receives the opposite amount.
    Transfer {
        to: &'static str,
    },
    Purchase {
        installments: u8,
        /// The day the first cuota is due; the others follow monthly.
        first_due: Date,
    },
    /// A recurring item due on `date`, not paid yet.
    UnpaidRecurring,
}

/// Why a row is in the month (DEC-501, DEC-502, DEC-504). A file and row name another line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Case {
    /// Already recorded.
    Duplicate {
        recorded: &'static str,
    },
    /// Two recorded movements fit.
    Ambiguous {
        recorded: [&'static str; 2],
    },
    /// The other side is in another account's file.
    Transfer {
        file: &'static str,
        row: u32,
    },
    /// Seen on the card; `None` when the payment is not recorded.
    CardPayment {
        recorded: Option<&'static str>,
    },
    /// Money back for an earlier charge of the same file, in the same expense category.
    Refund,
    /// Cuota 1 of a purchase that is not recorded.
    FirstInstallment,
    /// A later cuota of a purchase that is not recorded.
    LaterInstallment,
    RecordedInstallment {
        recorded: &'static str,
    },
    Recurring {
        recorded: &'static str,
    },
    /// The same line is in an earlier file of the same account.
    AlreadyImported {
        file: &'static str,
        row: u32,
    },
}

/// A movement of the month before its file is written: the key finds its line afterwards.
struct Planned {
    key: &'static str,
    day: i8,
    text: &'static str,
    amount_minor: i64,
    installment: Option<Installment>,
    category: Option<&'static str>,
    case: Link,
}

/// A case that may still name a line by its key.
#[derive(Clone)]
enum Link {
    None,
    Known(Case),
    TransferTo {
        file: &'static str,
        key: &'static str,
    },
    SameAs {
        file: &'static str,
        key: &'static str,
    },
}

const OPENING: i64 = 500_000;

const CHECKING: &str = "month-checking-csv";
const SAVINGS: &str = "month-savings-csv";
const CARD: &str = "month-card-xlsx";
const OVERLAP: &str = "month-checking-overlap-csv";

/// Hands out amounts that are all different, so no two lines match unless they are meant to.
struct Amounts {
    random: Random,
    used: HashSet<i64>,
}

impl Amounts {
    fn next(&mut self) -> i64 {
        loop {
            let amount = self.random.between(1_990, 289_990);
            if self.used.insert(amount) {
                return amount;
            }
        }
    }
}

/// November 2026 of an invented household.
pub fn month(seed: u64) -> HouseholdMonth {
    let mut amounts = Amounts {
        random: Random::new(seed, "month"),
        used: HashSet::new(),
    };
    let mut recorded = Vec::new();
    let mut record = |id, account, kind, date, text: &str, amount_minor| {
        recorded.push(Recorded {
            id,
            account,
            kind,
            date,
            text: text.into(),
            amount_minor,
            currency: Currency::CLP,
        });
    };
    let line = |key, day, text, amount_minor| Planned {
        key,
        day,
        text,
        amount_minor,
        installment: None,
        category: None,
        case: Link::None,
    };
    let cuota = |number, of| Some(Installment { number, of });

    // Recorded a day apart from the bank's date, with other words.
    let groceries = -amounts.next();
    record(
        "groceries",
        "checking",
        RecordedKind::Movement,
        november(5),
        "Almacén inventado",
        groceries,
    );
    // Two recorded coffees fit one line.
    let coffee = -amounts.next();
    record(
        "coffee-1",
        "checking",
        RecordedKind::Movement,
        november(9),
        "Café ficticio",
        coffee,
    );
    record(
        "coffee-2",
        "checking",
        RecordedKind::Movement,
        november(11),
        "Café ficticio",
        coffee,
    );
    // The card was paid from the account, and that is recorded.
    let payment = amounts.next();
    let to_card = RecordedKind::Transfer { to: "card" };
    record(
        "card-payment",
        "checking",
        to_card,
        november(14),
        "Pago tarjeta ficticia",
        -payment,
    );
    let rent = -amounts.next();
    record(
        "rent",
        "checking",
        RecordedKind::UnpaidRecurring,
        november(3),
        "Arriendo inventado",
        rent,
    );
    // Six cuotas of the same amount: the second is due in November.
    let sofa = -amounts.next();
    let six = RecordedKind::Purchase {
        installments: 6,
        first_due: Date::constant(2026, 10, 25),
    };
    let bought = Date::constant(2026, 9, 20);
    record(
        "sofa",
        "card",
        six,
        bought,
        "Sofá mueblería inventada",
        sofa * 6,
    );

    let saved = amounts.next();
    let book = amounts.next();
    let checking = vec![
        line("salary", 1, "SUELDO EMPRESA FICTICIA LTDA", 1_950_000),
        Planned {
            case: Link::Known(Case::Recurring { recorded: "rent" }),
            ..line("rent", 4, "TRANSFERENCIA ARRIENDO CASA INVENTADA", rent)
        },
        Planned {
            case: Link::Known(Case::Duplicate {
                recorded: "groceries",
            }),
            ..line("groceries", 6, "COMPRA ALMACÉN INVENTADO", groceries)
        },
        Planned {
            case: Link::Known(Case::Ambiguous {
                recorded: ["coffee-1", "coffee-2"],
            }),
            ..line("coffee", 10, "CAFETERÍA FICTICIA CENTRO", coffee)
        },
        Planned {
            case: Link::TransferTo {
                file: SAVINGS,
                key: "saved",
            },
            ..line("saved", 12, "TRASPASO A AHORRO FICTICIO", -saved)
        },
        Planned {
            case: Link::Known(Case::Duplicate {
                recorded: "card-payment",
            }),
            ..line("card", 14, "PAGO TARJETA FICTICIA", -payment)
        },
        line(
            "power",
            18,
            "CUENTA LUZ ELÉCTRICA FICTICIA",
            -amounts.next(),
        ),
        line("pharmacy", 21, "FARMACIA INVENTADA", -amounts.next()),
        line("cinema", 23, "CINE IMAGINARIO", -amounts.next()),
        line("bakery", 24, "PANADERÍA IMAGINARIA", -amounts.next()),
    ];
    // The next statement starts before the first one ends.
    let again = |key| {
        let first: &Planned = checking.iter().find(|p| p.key == key).expect("a line");
        Planned {
            case: Link::SameAs {
                file: CHECKING,
                key,
            },
            ..line(key, first.day, first.text, first.amount_minor)
        }
    };
    let overlap = vec![
        again("pharmacy"),
        again("cinema"),
        again("bakery"),
        line("water", 26, "CUENTA AGUA IMAGINARIA", -amounts.next()),
        line("hardware", 28, "FERRETERÍA IMAGINARIA", -amounts.next()),
    ];

    // Its first line has the balance it has in the first statement.
    let before = checking.iter().take_while(|p| p.key != "pharmacy");
    let overlap_opening = OPENING + before.map(|p| p.amount_minor).sum::<i64>();

    let savings = vec![
        line("interest", 2, "INTERESES BANCO FICTICIO", amounts.next()),
        Planned {
            case: Link::TransferTo {
                file: CHECKING,
                key: "saved",
            },
            ..line("saved", 13, "TRASPASO DESDE CUENTA FICTICIA", saved)
        },
    ];

    let card = vec![
        line("fuel", 2, "BENCINERA IMAGINARIA", -amounts.next()),
        Planned {
            installment: cuota(2, 6),
            case: Link::Known(Case::RecordedInstallment { recorded: "sofa" }),
            ..line("sofa", 5, "MUEBLERÍA INVENTADA SOFÁ", sofa)
        },
        Planned {
            installment: cuota(1, 3),
            case: Link::Known(Case::FirstInstallment),
            ..line("shoes", 7, "ZAPATERÍA ÑANDÚ IMAGINARIO", -amounts.next())
        },
        Planned {
            installment: cuota(4, 12),
            case: Link::Known(Case::LaterInstallment),
            ..line("fridge", 8, "ELECTRODOMÉSTICOS FICTICIOS", -amounts.next())
        },
        Planned {
            category: Some("Educación"),
            ..line("book", 9, "LIBRERÍA PÁGINAS FICTICIAS", -book)
        },
        Planned {
            case: Link::Known(Case::CardPayment {
                recorded: Some("card-payment"),
            }),
            ..line("payment", 15, "PAGO RECIBIDO TARJETA FICTICIA", payment)
        },
        Planned {
            category: Some("Educación"),
            case: Link::Known(Case::Refund),
            ..line(
                "book-back",
                17,
                "DEVOLUCIÓN LIBRERÍA PÁGINAS FICTICIAS",
                book,
            )
        },
        Planned {
            case: Link::Known(Case::CardPayment { recorded: None }),
            ..line(
                "extra-payment",
                25,
                "ABONO RECIBIDO TARJETA FICTICIA",
                amounts.next(),
            )
        },
    ];

    let planned = [
        (CHECKING, "checking", OPENING, checking),
        (SAVINGS, "savings", OPENING, savings),
        (CARD, "card", OPENING, card),
        (OVERLAP, "checking", overlap_opening, overlap),
    ];
    HouseholdMonth {
        files: files(planned),
        card: CardDays {
            statement_day: 10,
            due_day: 25,
        },
        recorded,
    }
}

fn november(day: i8) -> Date {
    Date::constant(2026, 11, day)
}

/// Each file's name, account, opening balance and lines in order of date.
fn files(planned: [(&'static str, &'static str, i64, Vec<Planned>); 4]) -> Vec<MonthFile> {
    let mut tables: Vec<(&'static StatementLayout, Table)> = planned
        .iter()
        .map(|(name, _, opening, lines)| {
            let layout = match *name {
                SAVINGS => &layouts::ACCOUNT_CARGO_ABONO,
                CARD => &layouts::CARD_XLSX,
                _ => &layouts::ACCOUNT,
            };
            (layout, Table::new(layout, &movements(*opening, lines)))
        })
        .collect();
    let row_of = |file: &str, key: &str, tables: &[(&'static StatementLayout, Table)]| {
        let index = planned.iter().position(|(name, ..)| *name == file);
        let index = index.expect("a file of the month");
        let line = planned[index].3.iter().position(|p| p.key == key);
        tables[index].1.rows[line.expect("a line of the file")].row
    };
    let cases: Vec<Vec<Option<Case>>> = planned
        .iter()
        .map(|(.., lines)| {
            let case = |line: &Planned| match line.case.clone() {
                Link::None => None,
                Link::Known(case) => Some(case),
                Link::TransferTo { file, key } => {
                    let row = row_of(file, key, &tables);
                    Some(Case::Transfer { file, row })
                }
                Link::SameAs { file, key } => {
                    let row = row_of(file, key, &tables);
                    Some(Case::AlreadyImported { file, row })
                }
            };
            lines.iter().map(case).collect()
        })
        .collect();
    let mut files = Vec::new();
    for (((name, account, ..), (layout, table)), cases) in
        planned.iter().zip(&mut tables).zip(cases)
    {
        for (row, case) in table.rows.iter_mut().zip(cases) {
            row.case = case;
        }
        files.push(MonthFile {
            account,
            fixture: Fixture::statement(name, purpose(name), layout, table),
        });
    }
    files
}

fn movements(opening: i64, lines: &[Planned]) -> Vec<Movement> {
    let mut balance = opening;
    let movement = |line: &Planned| {
        balance += line.amount_minor;
        Movement {
            date: november(line.day),
            text: line.text.into(),
            amount_minor: line.amount_minor,
            balance_minor: balance,
            installment: line.installment,
            category: line.category.map(Into::into),
        }
    };
    lines.iter().map(movement).collect()
}

fn purpose(name: &str) -> &'static str {
    match name {
        CHECKING => {
            "The month, account: recorded, ambiguous, recurring and card payment lines, and one \
             side of a transfer"
        }
        SAVINGS => "The month, savings: the other side of the transfer",
        CARD => "The month, card: cuotas, payments and a refund",
        _ => "The month, account again: its first lines are already in the other statement",
    }
}
