//! Records to CSV bytes.

use crate::Encoding;

pub(crate) fn write(records: &[Vec<String>], separator: char, encoding: Encoding) -> Vec<u8> {
    let text: String = records.iter().map(|r| line(r, separator)).collect();
    encode(&text, encoding)
}

/// One record with its line break; quoted only where it has to be.
pub(crate) fn line(record: &[String], separator: char) -> String {
    let fields: Vec<String> = record
        .iter()
        .map(|field| {
            if field.contains([separator, '"', '\n', '\r']) {
                format!("\"{}\"", field.replace('"', "\"\""))
            } else {
                field.clone()
            }
        })
        .collect();
    fields.join(&separator.to_string()) + "\r\n"
}

pub(crate) fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [b"\xEF\xBB\xBF", text.as_bytes()].concat(),
        Encoding::Windows1252 => text.chars().map(to_windows_1252).collect(),
    }
}

/// Written here, not taken from a library, so that the reader's decoder is checked by something
/// other than itself.
fn to_windows_1252(c: char) -> u8 {
    match c {
        '€' => 0x80,
        '–' => 0x96,
        '\u{80}'..='\u{9F}' => panic!("{c:?} is not in Windows-1252"),
        _ => u8::try_from(c).unwrap_or_else(|_| panic!("{c:?} is not in Windows-1252")),
    }
}
