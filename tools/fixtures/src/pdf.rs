//! A minimal PDF writer, built the ways the banks' files are: text placed glyph by glyph, object
//! and index streams, and two password locks: the oldest (V1 R2) and the newest (V5 R6, in
//! [`pdf_aes`]). Lengths are hundredths of a point.
//!
//! It has its own MD5 and RC4, so the app's reader isn't checked against its own code.

use miniz_oxide::deflate::compress_to_vec_zlib;

use crate::pdf_aes;

/// One object: what it says, and its stream's content if it has one.
#[derive(Clone, Debug)]
pub struct PdfObject {
    pub(crate) head: String,
    pub(crate) stream: Option<Vec<u8>>,
    is_compressed: bool,
}

impl PdfObject {
    /// Any object without a stream, as written in the file.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            head: text.into(),
            stream: None,
            is_compressed: false,
        }
    }

    /// A stream, compressed when written. `keys` are its dictionary's, without `<<` and `>>`.
    pub fn stream(keys: impl Into<String>, content: impl Into<Vec<u8>>) -> Self {
        Self {
            head: keys.into(),
            stream: Some(content.into()),
            is_compressed: true,
        }
    }

    /// A stream written as it is, but for the file's lock.
    pub fn uncompressed(keys: impl Into<String>, content: impl Into<Vec<u8>>) -> Self {
        Self {
            is_compressed: false,
            ..Self::stream(keys, content)
        }
    }
}

/// How a file is locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfLock {
    /// V1 R2: RC4 with a key of 40 bits.
    Rc4With40Bits,
    /// V5 R6: AES with 256 bits.
    Aes256,
    /// Only says it is V4 R4, which the app doesn't open.
    SaysV4,
}

/// Writes a file whose first object is its catalogue; objects count from 1.
pub fn pdf_of(objects: &[PdfObject], lock: Option<(PdfLock, &str)>) -> Vec<u8> {
    let mut file = b"%PDF-1.4\n".to_vec();
    let lock = lock.map(|(kind, password)| Lock::new(kind, password));
    let key = lock.as_ref().map(|lock| &lock.key);
    let mut offsets = Vec::new();
    for (number, object) in (1..).zip(objects) {
        offsets.push(file.len());
        write_object(&mut file, number, object, key);
    }
    let mut size = objects.len() + 1;
    let mut trailer = format!("/Root 1 0 R /ID [<{0}> <{0}>]", hex(&FILE_ID));
    if let Some(lock) = &lock {
        offsets.push(file.len());
        write_object(&mut file, size, &PdfObject::plain(&*lock.says), None);
        trailer += &format!(" /Encrypt {size} 0 R");
        size += 1;
    }
    let start = file.len();
    file.extend(format!("xref\n0 {size}\n0000000000 65535 f \n").bytes());
    for offset in offsets {
        file.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    file.extend(
        format!("trailer\n<</Size {size} {trailer}>>\nstartxref\n{start}\n%%EOF\n").bytes(),
    );
    file
}

/// The same file with every object but the streams packed in one, and its index as a stream whose
/// rows are written as differences (predictor 15). Neither that index nor what says how the file is
/// locked is ever packed or locked.
pub(crate) fn packed_pdf_of(objects: &[PdfObject], lock: Option<(PdfLock, &str)>) -> Vec<u8> {
    let mut file = b"%PDF-1.5\n".to_vec();
    let lock = lock.map(|(kind, password)| Lock::new(kind, password));
    let key = lock.as_ref().map(|lock| &lock.key);
    let pack = objects.len() + 1;
    let index = pack + 1 + usize::from(lock.is_some());
    let mut entries = vec![[0_u8; 5]; index + 1];
    let entry = |kind: u8, place: usize, last: usize| {
        let place = u32::try_from(place).expect("a small file").to_be_bytes();
        let last = u8::try_from(last).expect("few objects in the pack");
        [kind, place[1], place[2], place[3], last]
    };
    let (mut heads, mut bodies, mut count) = (String::new(), String::new(), 0);
    for (number, object) in (1..).zip(objects) {
        if object.stream.is_some() {
            entries[number] = entry(1, file.len(), 0);
            write_object(&mut file, number, object, key);
        } else {
            entries[number] = entry(2, pack, count);
            heads += &format!("{number} {} ", bodies.len());
            bodies += &format!("{} ", object.head);
            count += 1;
        }
    }
    entries[pack] = entry(1, file.len(), 0);
    let keys = format!("/Type /ObjStm /N {count} /First {}", heads.len());
    let content = PdfObject::stream(keys, heads + &bodies);
    write_object(&mut file, pack, &content, key);
    let mut trailer = format!("/Root 1 0 R /ID [<{0}> <{0}>]", hex(&FILE_ID));
    if let Some(lock) = &lock {
        entries[pack + 1] = entry(1, file.len(), 0);
        write_object(&mut file, pack + 1, &PdfObject::plain(&*lock.says), None);
        trailer += &format!(" /Encrypt {} 0 R", pack + 1);
    }

    let start = file.len();
    entries[index] = entry(1, start, 0);
    let mut rows = Vec::new();
    let mut above = [0; 5];
    for row in &entries {
        rows.push(2); // each byte is what it adds to the one above
        rows.extend(
            row.iter()
                .zip(above)
                .map(|(new, old)| new.wrapping_sub(old)),
        );
        above = *row;
    }
    let keys = format!(
        "/Type /XRef /Size {} /W [1 3 1] {trailer} /DecodeParms <</Predictor 15 /Columns 5>>",
        index + 1
    );
    write_object(&mut file, index, &PdfObject::stream(keys, rows), None);
    file.extend(format!("startxref\n{start}\n%%EOF\n").bytes());
    file
}

fn write_object(file: &mut Vec<u8>, number: usize, object: &PdfObject, key: Option<&Key>) {
    file.extend(format!("{number} 0 obj\n").bytes());
    let head = match &key {
        Some(key) => locked_strings(&object.head, key, number),
        None => object.head.clone(),
    };
    match &object.stream {
        None => file.extend(head.bytes()),
        Some(content) => {
            let (mut content, filter) = if object.is_compressed {
                (compress_to_vec_zlib(content, 6), " /Filter /FlateDecode")
            } else {
                (content.clone(), "")
            };
            if let Some(key) = &key {
                content = key.lock(number, &content);
            }
            let length = content.len();
            file.extend(format!("<<{head}{filter} /Length {length}>>\nstream\n").bytes());
            file.extend(content);
            file.extend(b"\nendstream");
        }
    }
    file.extend(b"\nendobj\n");
}

/// Every `(text)` of a locked file is locked too. None here holds a parenthesis.
fn locked_strings(head: &str, key: &Key, number: usize) -> String {
    let mut pieces = head.split(['(', ')']);
    let mut locked = pieces.next().unwrap_or_default().to_owned();
    while let (Some(text), Some(rest)) = (pieces.next(), pieces.next()) {
        locked += &format!("<{}>{rest}", hex(&key.lock(number, text.as_bytes())));
    }
    locked
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

// --- Text ----------------------------------------------------------------------------------

/// How a file writes its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// Two bytes a glyph, one `bfrange` a glyph run, `Tj` placed by `Tm` or `Td` in a moved page.
    Moved,
    /// Two bytes a glyph, `bfchar`, and whole lines in one `TJ`, on a page drawn at half size.
    Runs,
    /// As `Moved`, with extra space between letters in some texts, and some cut in pieces.
    Spaced,
    /// Two standard fonts that the file gives no widths for, one byte a glyph.
    Standard,
}

/// Texts of one line, each with where it starts.
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub(crate) y: i64,
    /// Titles and totals, which only `Standard` draws in another font.
    pub(crate) is_bold: bool,
    pub(crate) parts: Vec<(i64, String)>,
}

pub(crate) const FONT_SIZE: i64 = 6;

impl Style {
    pub(crate) fn font_size(self, is_bold: bool) -> i64 {
        match (self, is_bold) {
            (Self::Standard, false) => 7,
            (Self::Standard, true) => 8,
            _ => FONT_SIZE,
        }
    }
}

/// Helvetica's width of a letter, in thousandths of its size.
fn letter_width(letter: char) -> i64 {
    let plain = match letter {
        'Á' => 'A',
        'É' => 'E',
        'Í' => 'I',
        'Ó' => 'O',
        'Ú' => 'U',
        'Ñ' => 'N',
        other => other,
    };
    match plain {
        ' ' | '.' | ',' | ':' | '/' | 'I' => 278,
        '-' | '(' | ')' => 333,
        '*' => 389,
        'º' => 365,
        '%' => 889,
        'J' => 500,
        '0'..='9' | '$' | 'L' => 556,
        'F' | 'T' | 'Z' => 611,
        'A' | 'B' | 'E' | 'K' | 'P' | 'S' | 'V' | 'X' | 'Y' => 667,
        'C' | 'D' | 'H' | 'N' | 'R' | 'U' => 722,
        'G' | 'O' | 'Q' => 778,
        'M' => 833,
        'W' => 944,
        other => panic!("no width for {other:?}"),
    }
}

/// How long `text` is on the page.
pub(crate) fn length(text: &str) -> i64 {
    text.chars().map(letter_width).sum::<i64>() * FONT_SIZE / 10
}

/// Where `text` starts if it ends at `end`.
pub(crate) fn ending_at(end: i64, text: &str) -> i64 {
    end - length(text)
}

/// The same, for a style and font. Bold figures and points are as wide as the others; bold letters
/// are not, so only an amount can end somewhere.
pub(crate) fn amount_ending_at(end: i64, amount: &str, style: Style, is_bold: bool) -> i64 {
    end - length(amount) * style.font_size(is_bold) / FONT_SIZE
}

/// The letters of the two-byte fonts, in glyph order from 3, not in the order of any alphabet.
const GLYPHS: &str = " ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ÁÉÍÓÚÑº$%()*,-./:";

fn glyphs(text: &str) -> String {
    let glyph = |letter| {
        let index = GLYPHS.chars().position(|l| l == letter);
        format!("{:04X}", index.expect("a letter with a glyph") + 3)
    };
    text.chars().map(glyph).collect()
}

fn points(hundredths: i64) -> String {
    let sign = if hundredths < 0 { "-" } else { "" };
    let size = hundredths.abs();
    format!("{sign}{}.{:02}", size / 100, size % 100)
}

/// What draws `lines` on a page.
pub(crate) fn drawn(style: Style, lines: &[Line]) -> String {
    let mut page = String::from("q\n");
    page += match style {
        Style::Moved | Style::Spaced => "1 0 0 1 10 20 cm\n",
        Style::Runs => "0.5 0 0 0.5 0 0 cm\n",
        Style::Standard => "1 0 0 1 0 0 cm\n",
    };
    page += "BT\n";
    if style != Style::Standard {
        let size = if style == Style::Runs { 2 } else { 1 } * FONT_SIZE;
        page += &format!("/F1 {size} Tf\n");
    }
    let mut count = 0;
    for line in lines {
        if style == Style::Standard {
            let font = if line.is_bold { "F2" } else { "F1" };
            page += &format!("/{font} {} Tf\n", style.font_size(line.is_bold));
        }
        if style == Style::Runs {
            page += &run(line);
            continue;
        }
        for (x, text) in &line.parts {
            count += 1;
            page += &piece(style, count, *x, line.y, text);
        }
    }
    page + "ET\nQ\n"
}

/// A whole line at once: a number moves back what follows it, in thousandths of the size.
fn run(line: &Line) -> String {
    let mut at = line.parts[0].0;
    let mut shown = String::new();
    for (x, text) in &line.parts {
        let back = -(x - at) * 10 / FONT_SIZE;
        if back != 0 {
            shown += &format!("{back} ");
            at -= back * FONT_SIZE / 10;
        }
        shown += &format!("<{}> ", glyphs(text));
        at += length(text);
    }
    let (x, y) = (points(line.parts[0].0 * 2), points(line.y * 2));
    format!("1 0 0 1 {x} {y} Tm [{shown}] TJ\n")
}

fn piece(style: Style, count: usize, x: i64, y: i64, text: &str) -> String {
    let (x, y) = match style {
        Style::Standard => (x, y),
        _ => (x - 1000, y - 2000),
    };
    let place = if count.is_multiple_of(3) {
        let (x, y) = (points(x - 500), points(y + 700));
        format!("1 0 0 1 {x} {y} Tm 5 -7 Td")
    } else {
        format!("1 0 0 1 {} {} Tm", points(x), points(y))
    };
    if style == Style::Standard {
        // Latin-1 is WinAnsi for every letter used here.
        let bytes = text.chars().map(|l| match u32::from(l) {
            code @ 0..=126 => String::from(char::from_u32(code).expect("ASCII")),
            code => format!("\\{code:03o}"),
        });
        return format!("{place} ({}) Tj\n", bytes.collect::<String>());
    }
    let is_words = text.contains(' ') && !text.contains('$');
    if style == Style::Spaced && is_words && count.is_multiple_of(5) {
        // Space between words does nothing with two bytes a glyph.
        return format!("0.2 Tc 3 Tw {place} <{}> Tj 0 Tc 0 Tw\n", glyphs(text));
    }
    if style == Style::Spaced && is_words && count.is_multiple_of(2) {
        let middle = text.char_indices().nth(3).map_or(0, |(at, _)| at);
        let (start, end) = text.split_at(middle);
        // Moves the letters a little apart: it is still one word.
        return format!("{place} [<{}> -40 <{}>] TJ\n", glyphs(start), glyphs(end));
    }
    format!("{place} <{}> Tj\n", glyphs(text))
}

/// The font's objects, the first of which is number `first`; `Standard` has two fonts.
pub(crate) fn font(style: Style, first: usize) -> Vec<PdfObject> {
    if style == Style::Standard {
        let font = |name| {
            PdfObject::plain(format!(
                "<</Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding>>"
            ))
        };
        return vec![font("Helvetica"), font("Helvetica-Bold")];
    }
    let widths: Vec<String> = GLYPHS
        .chars()
        .map(|l| letter_width(l).to_string())
        .collect();
    let codes: Vec<String> = (3..)
        .zip(GLYPHS.chars())
        .map(|(glyph, letter): (u32, char)| match style {
            Style::Runs => format!("<{glyph:04X}> <{:04X}>", u32::from(letter)),
            _ => format!("<{glyph:04X}> <{glyph:04X}> <{:04X}>", u32::from(letter)),
        })
        .collect();
    let kind = if style == Style::Runs {
        "bfchar"
    } else {
        "bfrange"
    };
    let map = format!(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n\
         {} begin{kind}\n{}\nend{kind}\nendcmap\nend\nend\n",
        codes.len(),
        codes.join("\n"),
    );
    vec![
        PdfObject::plain(format!(
            "<</Type /Font /Subtype /Type0 /BaseFont /INVENTADA /Encoding /Identity-H \
             /DescendantFonts [{} 0 R] /ToUnicode {} 0 R>>",
            first + 1,
            first + 2
        )),
        PdfObject::plain(format!(
            "<</Type /Font /Subtype /CIDFontType2 /BaseFont /INVENTADA /CIDSystemInfo \
             <</Registry (Adobe) /Ordering (Identity) /Supplement 0>> /DW 1000 /W [3 [{}]]>>",
            widths.join(" ")
        )),
        PdfObject::stream("", map),
    ]
}

// --- The lock ------------------------------------------------------------------------------

const FILE_ID: [u8; 16] = *b"archivo ficticio";
const PERMISSIONS: i32 = -44;
/// What the format completes a short password with.
const PADDING: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// The password that also opens every locked file, as its owner.
pub const PDF_OWNER: &str = "DUENO-FICTICIO";

struct Lock {
    key: Key,
    /// Its dictionary.
    says: String,
}

enum Key {
    Rc4(Vec<u8>),
    /// Always the same one.
    Aes256,
}

impl Key {
    fn lock(&self, number: usize, content: &[u8]) -> Vec<u8> {
        match self {
            Self::Rc4(key) => rc4(&object_key(key, number), content),
            Self::Aes256 => pdf_aes::locked(number, content),
        }
    }
}

impl Lock {
    /// `password` is in ASCII, but for the newest lock.
    fn new(kind: PdfLock, password: &str) -> Self {
        let version = match kind {
            PdfLock::Rc4With40Bits => "/V 1 /R 2",
            PdfLock::SaysV4 => "/V 4 /R 4 /Length 128",
            PdfLock::Aes256 => return Self::newest(password),
        };
        let padded = |text: &str| -> Vec<u8> { text.bytes().chain(PADDING).take(32).collect() };
        let owner = rc4(&md5(&padded(PDF_OWNER))[..5], &padded(password));
        let mut parts = padded(password);
        parts.extend(&owner);
        parts.extend(PERMISSIONS.to_le_bytes());
        parts.extend(FILE_ID);
        let key = md5(&parts)[..5].to_vec();
        let (owner, user) = (hex(&owner), hex(&rc4(&key, &PADDING)));
        let says =
            format!("<</Filter /Standard {version} /O <{owner}> /U <{user}> /P {PERMISSIONS}>>");
        Self {
            key: Key::Rc4(key),
            says,
        }
    }

    fn newest(password: &str) -> Self {
        let entries = pdf_aes::entries(password, PDF_OWNER, PERMISSIONS);
        let says = format!(
            "<</Filter /Standard /V 5 /R 6 /Length 256 /P {PERMISSIONS} /EncryptMetadata true \
             /CF <</StdCF <</CFM /AESV3 /AuthEvent /DocOpen /Length 32>>>> \
             /StmF /StdCF /StrF /StdCF /O <{}> /U <{}> /OE <{}> /UE <{}> /Perms <{}>>>",
            hex(&entries.owner),
            hex(&entries.user),
            hex(&entries.owner_key),
            hex(&entries.user_key),
            hex(&entries.permissions),
        );
        Self {
            key: Key::Aes256,
            says,
        }
    }
}

fn object_key(key: &[u8], number: usize) -> Vec<u8> {
    let number = u32::try_from(number).expect("few objects").to_le_bytes();
    let parts = [key, &number[..3], &[0, 0]].concat();
    md5(&parts)[..key.len() + 5].to_vec()
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut state: Vec<u8> = (0..=255).collect();
    let mut j = 0_u8;
    for i in 0..256 {
        j = j.wrapping_add(state[i]).wrapping_add(key[i % key.len()]);
        state.swap(i, usize::from(j));
    }
    let (mut i, mut j) = (0_u8, 0_u8);
    let mut next = |byte: &u8| {
        i = i.wrapping_add(1);
        j = j.wrapping_add(state[usize::from(i)]);
        state.swap(usize::from(i), usize::from(j));
        let at = state[usize::from(i)].wrapping_add(state[usize::from(j)]);
        byte ^ state[usize::from(at)]
    };
    data.iter().map(&mut next).collect()
}

/// RFC 1321.
#[rustfmt::skip]
const SINES: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];
const TURNS: [[u32; 4]; 4] = [
    [7, 12, 17, 22],
    [5, 9, 14, 20],
    [4, 11, 16, 23],
    [6, 10, 15, 21],
];

fn md5(data: &[u8]) -> [u8; 16] {
    let mut message = data.to_vec();
    message.push(0x80);
    message.resize(message.len().next_multiple_of(64), 0);
    if message.len() - data.len() < 9 {
        message.resize(message.len() + 64, 0);
    }
    let end = message.len() - 8;
    message[end..].copy_from_slice(&(data.len() as u64 * 8).to_le_bytes());

    let mut sum = [0x67452301_u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in message.as_chunks::<64>().0 {
        let word = |i: usize| {
            let bytes = [
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ];
            u32::from_le_bytes(bytes)
        };
        let [mut a, mut b, mut c, mut d] = sum;
        for i in 0..64 {
            let (mixed, at) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let added = a
                .wrapping_add(mixed)
                .wrapping_add(SINES[i])
                .wrapping_add(word(at));
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(added.rotate_left(TURNS[i / 16][i % 4]));
        }
        for (total, part) in sum.iter_mut().zip([a, b, c, d]) {
            *total = total.wrapping_add(part);
        }
    }
    let mut result = [0; 16];
    for (bytes, part) in result.as_chunks_mut::<4>().0.iter_mut().zip(sum) {
        bytes.copy_from_slice(&part.to_le_bytes());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_gives_the_sums_of_its_standard() {
        assert_eq!(hex(&md5(b"")), "D41D8CD98F00B204E9800998ECF8427E");
        assert_eq!(hex(&md5(b"abc")), "900150983CD24FB0D6963F7D28E17F72");
        let long =
            b"12345678901234567890123456789012345678901234567890123456789012345678901234567890";
        assert_eq!(hex(&md5(long)), "57EDF4A22BE3C955AC49DA2E2107B67A");
    }

    #[test]
    fn rc4_gives_a_known_text() {
        assert_eq!(hex(&rc4(b"Key", b"Plaintext")), "BBF316E8D940AF0AD3");
    }
}
