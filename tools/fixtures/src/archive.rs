//! A minimal ZIP writer. Its own, because the damaged files need a wrong checksum or a false size,
//! which a good ZIP library refuses to write.

use miniz_oxide::deflate::core::{CompressorOxide, create_comp_flags_from_zip_params};
use miniz_oxide::deflate::stream::deflate;
use miniz_oxide::{MZFlush, MZStatus};

pub(crate) struct Entry {
    name: String,
    compressed: Vec<u8>,
    /// What the archive says about the content; the damaged files change these.
    pub(crate) checksum: u32,
    pub(crate) declared_size: u32,
}

impl Entry {
    pub(crate) fn new(name: &str, content: &[u8]) -> Self {
        Self::padded(name, content, 0, b"")
    }

    /// `start`, then `spaces` spaces, then `end`, compressed as it is made: the content is never
    /// whole in memory.
    pub(crate) fn padded(name: &str, start: &[u8], spaces: u64, end: &[u8]) -> Self {
        static BLOCK: [u8; 64 * 1024] = [b' '; 64 * 1024];
        let mut deflater = Deflater::new();
        deflater.push(start);
        let mut left = spaces;
        while left > 0 {
            let block = usize::try_from(left).map_or(BLOCK.len(), |n| n.min(BLOCK.len()));
            deflater.push(&BLOCK[..block]);
            left -= block as u64;
        }
        deflater.push(end);
        deflater.finish(name)
    }
}

struct Deflater {
    compressor: Box<CompressorOxide>,
    compressed: Vec<u8>,
    checksum: crc32fast::Hasher,
    size: u64,
}

impl Deflater {
    fn new() -> Self {
        // Level 6, raw deflate (no zlib header), default strategy.
        let flags = create_comp_flags_from_zip_params(6, 0, 0);
        Self {
            compressor: Box::new(CompressorOxide::new(flags)),
            compressed: Vec::new(),
            checksum: crc32fast::Hasher::new(),
            size: 0,
        }
    }

    fn push(&mut self, content: &[u8]) {
        self.checksum.update(content);
        self.size += content.len() as u64;
        self.run(content, MZFlush::None);
    }

    fn run(&mut self, mut input: &[u8], flush: MZFlush) {
        let mut buffer = [0; 16 * 1024];
        loop {
            if input.is_empty() && flush == MZFlush::None {
                return;
            }
            let step = deflate(&mut self.compressor, input, &mut buffer, flush);
            input = &input[step.bytes_consumed..];
            self.compressed
                .extend_from_slice(&buffer[..step.bytes_written]);
            if step.status.expect("deflate goes on") == MZStatus::StreamEnd {
                return;
            }
        }
    }

    fn finish(mut self, name: &str) -> Entry {
        self.run(&[], MZFlush::Finish);
        Entry {
            name: name.into(),
            compressed: self.compressed,
            checksum: self.checksum.finalize(),
            declared_size: u32::try_from(self.size).expect("under 4 GB"),
        }
    }
}

/// The archive. Every date is 1 January 1980, the format's first day.
pub(crate) fn write(entries: &[Entry]) -> Vec<u8> {
    let size = |bytes: &[u8]| u32::try_from(bytes.len()).expect("under 4 GB");
    let mut file = Vec::new();
    let mut directory = Vec::new();
    for entry in entries {
        // Version 2.0, no flags, deflate, time, date.
        let mut about = Vec::new();
        for field in [20u16, 0, 8, 0, 0x21] {
            about.extend(field.to_le_bytes());
        }
        for field in [entry.checksum, size(&entry.compressed), entry.declared_size] {
            about.extend(field.to_le_bytes());
        }
        let name_length = u16::try_from(entry.name.len()).expect("a short name");
        about.extend(name_length.to_le_bytes());
        about.extend([0; 2]); // no extra field

        directory.extend(b"PK\x01\x02\x14\x00");
        directory.extend(&about);
        directory.extend([0; 10]); // no comment, first disk, no attributes
        directory.extend(size(&file).to_le_bytes());
        directory.extend(entry.name.bytes());

        file.extend(b"PK\x03\x04");
        file.extend(&about);
        file.extend(entry.name.bytes());
        file.extend(&entry.compressed);
    }
    let start = size(&file);
    let count = u16::try_from(entries.len()).expect("few entries");
    file.extend(&directory);
    file.extend(b"PK\x05\x06\0\0\0\0");
    file.extend(count.to_le_bytes());
    file.extend(count.to_le_bytes());
    file.extend(size(&directory).to_le_bytes());
    file.extend(start.to_le_bytes());
    file.extend([0; 2]); // no comment
    file
}
