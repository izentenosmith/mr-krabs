//! What a statement holds reaches no log, error, `Debug` text or panic message (DEC-504 Q12).
//! The logger and the panic hook are the whole process's: panics are told apart by their thread.

use std::io::Write;
use std::ops::ControlFlow;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::ThreadId;

use crate::support::*;
use mrk_fixtures::{self as files, Expected, Fixture, Layout};
use mrk_import::statement::*;
use mrk_money::Currency;

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        lock(&self.0).extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the process says while a test runs: its log, as both shells start it but at its loudest,
/// and every panic message.
struct Heard {
    log: Sink,
    panics: Arc<Mutex<Vec<(ThreadId, String)>>>,
}

static HEARD: LazyLock<Heard> = LazyLock::new(|| {
    let (log, panics) = (Sink::default(), Arc::default());
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();
    let heard: Arc<Mutex<Vec<(ThreadId, String)>>> = Arc::clone(&panics);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        lock(&heard).push((std::thread::current().id(), info.to_string()));
    }));
    Heard { log, panics }
});

/// Before the first reading, or this hook would hold the reader's instead of the other way round.
pub fn listen() {
    LazyLock::force(&HEARD);
}

/// One test at a time.
static TURN: Mutex<()> = Mutex::new(());

impl Heard {
    fn log(&self) -> String {
        String::from_utf8_lossy(&lock(&self.log.0)).into_owned()
    }
    fn panics_on(&self, thread: ThreadId) -> Vec<String> {
        let panics = lock(&self.panics);
        let mine = panics.iter().filter(|(id, _)| *id == thread);
        mine.map(|(_, message)| message.clone()).collect()
    }
}

/// Opens, suggests and reads `file`, and gives back everything that can be printed about it.
fn printed(file: &Fixture) -> String {
    let mut spent = Spent::default();
    let mut said = String::new();
    let source = match open_bytes(&file.bytes(), extension(file), &mut spent) {
        Ok(source) => source,
        Err(reason) => return format!("{reason} {reason:?} {spent:?}"),
    };
    let suggested = source.suggest();
    said += &format!("{source:?} {suggested:?}");
    let mapping = match file.layout {
        Layout::Statement(layout) => Some(mapping(layout)),
        _ => suggested.and_then(usual),
    };
    if let Some(mapping) = mapping {
        said += &format!("{mapping:?}");
        let read = source.read(&mapping, Currency::CLP, &mut spent, &mut |_| {
            ControlFlow::Continue(())
        });
        match read {
            Ok(statement) => {
                said += &format!("{statement:?}{:?}", statement.rows);
                let issues = statement.rows.iter().flat_map(|r| &r.issues);
                said += &issues.map(|i| format!("{i:?}")).collect::<String>();
            }
            Err(error) => said += &format!("{error} {error:?}"),
        }
    }
    said + &format!("{spent:?}")
}

#[test]
fn ac23_nothing_of_a_file_is_ever_said() {
    let _turn = lock(&TURN);
    let heard = &*HEARD;
    let me = std::thread::current().id();
    let before = heard.panics_on(me).len();
    let mut read = 0;
    let mut said = String::new();
    for file in files::catalogue(SEED) {
        said += &printed(&file);
        read += usize::from(!matches!(file.expected, Expected::Refused(_)));
    }
    assert!(read > 40);
    assert_eq!(heard.panics_on(me).len(), before, "a panic was heard");
    // Every shop and person is one of these, and so are the sheets' and the titles' names.
    let said = (said + &heard.log()).to_lowercase();
    for word in [
        "fictici",
        "inventad",
        "imaginari",
        "movimientos",
        "hoja1",
        "descripci",
        "sum(",
        ".xml",
        "equipo-",
        "tres/doce",
        "12.34.56",
    ] {
        assert!(!said.contains(word), "{word}");
    }
}

#[test]
fn ac24_the_library_is_not_logged_whatever_the_filter() {
    let _turn = lock(&TURN);
    let heard = &*HEARD;
    for name in ["account-xls", "formulas-xlsx", "missing-sheet-xlsx"] {
        printed(&fixture(name));
    }
    assert!(!heard.log().contains("calamine"), "the library was logged");
    // The log does hear that library outside a reading.
    log::debug!(target: "calamine::control", "heard");
    assert!(heard.log().contains("calamine::control"));
}

#[test]
fn ac23_only_the_reading_thread_is_silent_and_only_while_it_reads() {
    let _turn = lock(&TURN);
    let heard = &*HEARD;
    let me = std::thread::current().id();
    // Its merged areas make the library read past the end of a record.
    let file = fixture("false-merge-xls");
    let bytes = file.bytes();
    let before = heard.panics_on(me).len();
    std::thread::scope(|scope| {
        let other = scope.spawn(|| {
            for _ in 0..50 {
                let _ = std::panic::catch_unwind(|| panic!("another thread"));
            }
            std::thread::current().id()
        });
        for _ in 0..50 {
            assert_eq!(refusal(&bytes, "xls", None), Some(Refusal::Damaged));
        }
        let other = other.join().unwrap();
        assert_eq!(heard.panics_on(other).len(), 50);
    });
    assert_eq!(heard.panics_on(me).len(), before);
    let _ = std::panic::catch_unwind(|| panic!("after reading"));
    assert_eq!(heard.panics_on(me).len(), before + 1);
}

#[test]
fn workbook_ac16_nothing_of_a_workbook_is_ever_said() {
    let _turn = lock(&TURN);
    let heard = &*HEARD;
    let me = std::thread::current().id();
    let before = heard.panics_on(me).len();
    let (files, words) = crate::workbook::with_secrets();
    let (mut rows, mut refused, mut said) = (0, 0, String::new());
    for file in files {
        let mut spent = Spent::default();
        let read = open_bytes(&file, "xlsx", &mut spent).map_err(ReadError::from);
        let read = read.and_then(|source| {
            said += &format!("{source:?} {:?}", source.month_sheets());
            let (list, answers) = crate::workbook::answered(&source, 2026, &mut spent)?;
            said += &format!("{list:?}{:?}{:?}", list.headings, list.unused);
            let go_on = &mut |_| ControlFlow::Continue(());
            source.read_workbook(2026, Currency::CLP, &answers, &mut spent, go_on)
        });
        match read {
            Ok(read) => {
                said += &format!("{read:?}{:?}{:?}{:?}", read.labels, read.rows, read.counts);
                let issues = read.rows.iter().flat_map(|r| &r.issues);
                said += &issues.map(|i| format!("{i:?}")).collect::<String>();
                rows += read.rows.len();
            }
            Err(error) => {
                said += &format!("{error} {error:?}");
                refused += 1;
            }
        }
        said += &format!("{spent:?}");
    }
    assert!(rows > 5 && refused > 0, "{rows} rows, {refused} refused");
    assert_eq!(heard.panics_on(me).len(), before, "a panic was heard");
    let said = (said + &heard.log()).to_lowercase();
    for word in words {
        assert!(!said.contains(word), "{word}");
    }
}
