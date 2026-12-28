//! The container of old Office files, and of new ones with a password: a small file system in
//! 512-byte sectors. Only what it takes to hold a few streams, empty or of over 4 KB.

const FREE: u32 = 0xFFFF_FFFF;
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const TABLE_SECTOR: u32 = 0xFFFF_FFFD;
const SECTOR: usize = 512;
/// Smaller streams go in a place of their own, which this writer doesn't have.
const SMALLEST_STREAM: usize = 4096;
const LINKS_IN_SECTOR: usize = SECTOR / 4;

/// At most three streams, in the order the format sorts them: shorter names first. A stream that
/// is not empty is filled with zeros up to 4 KB.
pub(crate) fn write(streams: &[(&str, &[u8])]) -> Vec<u8> {
    let contents: Vec<Vec<u8>> = streams
        .iter()
        .map(|(_, content)| {
            let mut content = content.to_vec();
            if !content.is_empty() {
                content.resize(content.len().max(SMALLEST_STREAM), 0);
            }
            content
        })
        .collect();
    let sectors: Vec<usize> = contents.iter().map(|c| c.len().div_ceil(SECTOR)).collect();
    let data: usize = sectors.iter().sum();
    let mut tables = 1;
    while tables * LINKS_IN_SECTOR < tables + 1 + data {
        tables += 1;
    }
    assert!(tables <= 109, "under 7 MB");
    let sector = |n: usize| u32::try_from(n).expect("a sector");

    let mut file = Vec::with_capacity((2 + tables + data) * SECTOR);
    file.extend([0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    file.extend([0; 16]);
    // Version 3.62, little endian, sectors of 2^9 bytes, small sectors of 2^6.
    for field in [0x3Eu16, 3, 0xFFFE, 9, 6, 0, 0, 0] {
        file.extend(field.to_le_bytes());
    }
    // No directory count (version 3), the table sectors, the directory right after them, no
    // transactions, small streams under 4096 bytes, no small-stream table, no more table sectors;
    // then where the table is: from sector 0.
    let tables_and_directory = [sector(tables), sector(tables)];
    file.extend(u32::to_le_bytes(0));
    for field in tables_and_directory {
        file.extend(field.to_le_bytes());
    }
    for field in [0, 4096, END_OF_CHAIN, 0, END_OF_CHAIN, 0] {
        file.extend(u32::to_le_bytes(field));
    }
    for table in 0..tables {
        file.extend(sector(table).to_le_bytes());
    }
    fill(&mut file, SECTOR);

    for _ in 0..tables {
        file.extend(TABLE_SECTOR.to_le_bytes());
    }
    file.extend(END_OF_CHAIN.to_le_bytes());
    let mut next = tables + 1;
    let mut starts = Vec::new();
    for count in &sectors {
        starts.push(if *count == 0 {
            END_OF_CHAIN
        } else {
            sector(next)
        });
        for index in 1..=*count {
            let is_last = index == *count;
            let link = if is_last {
                END_OF_CHAIN
            } else {
                sector(next + index)
            };
            file.extend(link.to_le_bytes());
        }
        next += count;
    }
    fill(&mut file, (1 + tables) * SECTOR);

    // The root points at the first stream, and each stream at the next.
    entry(&mut file, "Root Entry", 5, FREE, 1, (END_OF_CHAIN, 0));
    for (index, (name, _)) in streams.iter().enumerate() {
        let is_last = index + 1 == streams.len();
        let next = if is_last { FREE } else { sector(index + 2) };
        let content = (starts[index], contents[index].len());
        entry(&mut file, name, 2, next, FREE, content);
    }
    while file.len() < (2 + tables) * SECTOR {
        entry(&mut file, "", 0, FREE, FREE, (0, 0));
    }
    for content in contents {
        file.extend(&content);
        file.resize(file.len().next_multiple_of(SECTOR), 0);
    }
    file
}

/// Pads with free-sector marks, which are all ones.
fn fill(file: &mut Vec<u8>, size: usize) {
    file.resize(size, 0xFF);
}

/// A directory entry of 128 bytes. `content` is its first sector and its size.
fn entry(
    file: &mut Vec<u8>,
    name: &str,
    kind: u8,
    next: u32,
    child: u32,
    (first_sector, size): (u32, usize),
) {
    let start = file.len();
    file.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
    file.resize(start + 64, 0);
    let name_bytes = match name.len() {
        0 => 0,
        length => u16::try_from(2 * (length + 1)).expect("a short name"),
    };
    file.extend(name_bytes.to_le_bytes());
    file.extend([kind, 1]);
    for link in [FREE, next, child] {
        file.extend(link.to_le_bytes());
    }
    file.resize(start + 116, 0);
    file.extend(first_sector.to_le_bytes());
    file.extend(u32::try_from(size).expect("under 4 GB").to_le_bytes());
    file.resize(start + 128, 0);
}

/// Damage, for a container whose table fits in one sector: at most 63 KB.
pub(crate) mod spoil {
    use super::{END_OF_CHAIN, SECTOR};

    /// The first stream's second sector leads back to its first one.
    pub(crate) fn loop_sectors(file: &mut [u8]) {
        // Sector 0 is the table and 1 the directory, so the stream is in 2, 3, …
        let link = SECTOR + 3 * 4;
        assert_ne!(file[link..link + 4], END_OF_CHAIN.to_le_bytes());
        file[link..link + 4].copy_from_slice(&2u32.to_le_bytes());
    }

    /// The first stream says it holds `size` bytes.
    pub(crate) fn declare_size(file: &mut [u8], size: u32) {
        let at = 2 * SECTOR + 128 + 120;
        file[at..at + 4].copy_from_slice(&size.to_le_bytes());
    }
}
