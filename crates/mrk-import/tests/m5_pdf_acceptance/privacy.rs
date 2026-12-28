//! Neither a password nor what a PDF holds reaches a log, an error or a `Debug` text (DEC-504 Q12,
//! DEC-548).

use std::io::Write;
use std::ops::ControlFlow;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use mrk_fixtures::{PdfLock, PdfOptions, pdf_statement};
use mrk_import::statement::*;

use crate::support::*;

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut log = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        log.extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The process's log at its loudest, whatever the test that writes to it.
static LOG: LazyLock<Sink> = LazyLock::new(|| {
    let log = Sink::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();
    log
});

/// Before the first reading.
pub fn listen() {
    LazyLock::force(&LOG);
}

/// Opens and reads a file, and gives back everything that can be printed about it, and whether it
/// was read.
fn printed(bytes: &[u8], key: Option<&Password>) -> (String, bool) {
    let mut spent = Spent::default();
    let mut said = format!("{key:?}");
    let file = match open_pdf(bytes, key, &mut spent) {
        Ok(file) => file,
        Err(reason) => return (said + &format!("{reason} {reason:?} {spent:?}"), false),
    };
    said += &format!("{file:?} {:?}", file.layout());
    let read = file.read_pdf(&mut spent, &mut |_| ControlFlow::Continue(()));
    let is_read = read.is_ok();
    match read {
        Ok(statement) => {
            said += &format!("{statement:?}{:?}{:?}", statement.rows, statement.totals);
            let issues = statement.rows.iter().flat_map(|r| &r.issues);
            said += &issues.map(|i| format!("{i:?}")).collect::<String>();
            if let Totals::Compared(checks) = &statement.totals {
                said += &format!("{checks:?}");
            }
        }
        Err(error) => said += &format!("{error} {error:?}"),
    }
    (said + &format!("{spent:?}"), is_read)
}

#[test]
fn ac27_neither_the_password_nor_the_file_is_ever_said() {
    let (mut said, mut read) = (String::new(), 0);
    let right = password(PASSWORD);
    let wrong = password("clave-mala-352");
    for (written, _) in LAYOUTS {
        let locked = locked(PdfOptions::default());
        let newest = PdfOptions {
            password: Some((PdfLock::Aes256, PASSWORD)),
            ..PdfOptions::default()
        };
        let other = PdfOptions {
            password: Some((PdfLock::SaysV4, PASSWORD)),
            ..PdfOptions::default()
        };
        for (options, key) in [
            (&PdfOptions::default(), None),
            (&locked, None),
            (&locked, Some(&right)),
            (&locked, Some(&wrong)),
            (&newest, None),
            (&newest, Some(&right)),
            (&newest, Some(&wrong)),
            (&other, Some(&right)),
        ] {
            let bytes = pdf_statement(written, options).bytes;
            let (text, is_read) = printed(&bytes, key);
            said += &text;
            read += usize::from(is_read);
            // Cut in the middle, for what a reader says of damage.
            said += &printed(&bytes[..bytes.len() / 2], key).0;
        }
    }
    assert_eq!(
        read, 12,
        "the open ones, and those of both locks with their password"
    );
    let log = LOG.0.lock().unwrap_or_else(PoisonError::into_inner);
    let said = (said + &String::from_utf8_lossy(&log)).to_lowercase();
    // Every shop and person is one of the first three; then the titles, a sum and the passwords.
    for word in [
        "fictici",
        "inventad",
        "imaginari",
        "saldo",
        "cartola",
        "descripci",
        "1386386",
        "1.386.386",
        "158835",
        PASSWORD,
        "clave-mala",
        // The start of the newest lock's key, "llave ficticia", as bytes and as hexadecimal; then the
        // password's.
        "108, 108, 97, 118",
        "6c6c6176",
        "99, 108, 97, 118",
        "636c6176",
    ] {
        assert!(!said.contains(word), "{word}");
    }
}
