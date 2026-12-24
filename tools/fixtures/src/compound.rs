//! The container of old Office files, and of new ones with a password: a small file system in
//! 512-byte sectors. Only what it takes to list empty streams.

const FREE: u32 = 0xFFFF_FFFF;
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const TABLE_SECTOR: u32 = 0xFFFF_FFFD;
const SECTOR: usize = 512;

/// At most three streams, in the order the format sorts them: shorter names first.
pub(crate) fn write(streams: &[&str]) -> Vec<u8> {
    let mut file = Vec::with_capacity(3 * SECTOR);
    file.extend([0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    file.extend([0; 16]);
    // Version 3.62, little endian, sectors of 2^9 bytes, small sectors of 2^6.
    for field in [0x3Eu16, 3, 0xFFFE, 9, 6, 0, 0, 0] {
        file.extend(field.to_le_bytes());
    }
    // No directory count (version 3), one table sector, the directory in sector 1, no
    // transactions, small streams under 4096 bytes, no small-stream table, no more table sectors;
    // then where the table is: sector 0.
    for field in [0, 1, 1, 0, 4096, END_OF_CHAIN, 0, END_OF_CHAIN, 0, 0] {
        file.extend(u32::to_le_bytes(field));
    }
    fill(&mut file, SECTOR);

    file.extend(TABLE_SECTOR.to_le_bytes());
    file.extend(END_OF_CHAIN.to_le_bytes());
    fill(&mut file, 2 * SECTOR);

    // The root points at the first stream, and each stream at the next.
    entry(&mut file, "Root Entry", 5, FREE, 1);
    for (index, name) in (2u32..).zip(streams) {
        let is_last = index as usize > streams.len();
        entry(&mut file, name, 2, if is_last { FREE } else { index }, FREE);
    }
    while file.len() < 3 * SECTOR {
        entry(&mut file, "", 0, FREE, FREE);
    }
    file
}

/// Pads with free-sector marks, which are all ones.
fn fill(file: &mut Vec<u8>, size: usize) {
    file.resize(size, 0xFF);
}

/// A directory entry of 128 bytes, for a stream with nothing in it.
fn entry(file: &mut Vec<u8>, name: &str, kind: u8, next: u32, child: u32) {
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
    let first_sector = if kind == 0 { 0 } else { END_OF_CHAIN };
    file.extend(first_sector.to_le_bytes());
    file.resize(start + 128, 0);
}
