// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! Zip files, as APKs are. This writes entries without compression, and reads only their names.

/// A native library begins a page, on devices with 16 KiB pages too.
const PAGE: usize = 16384;
const DOS_DATE: u16 = 1 << 5 | 1; // 1 January 1980, so that a build gives the same bytes each time

pub struct Entry {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A zip in the three parts that a signature hashes.
pub struct Parts {
    pub entries: Vec<u8>,
    pub directory: Vec<u8>,
    pub end: Vec<u8>,
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        *slot = (0..8).fold(index as u32, |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 });
    }
    !bytes.iter().fold(!0, |crc, byte| crc >> 8 ^ table[(crc as u8 ^ byte) as usize])
}

pub fn write(entries: &[Entry]) -> Parts {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for entry in entries {
        let start = out.len();
        let align = if entry.name.ends_with(".so") { PAGE } else { 4 };
        // An extra field takes four bytes and its padding. Its kind is the one that zipalign writes.
        let padding = (align - (start + 30 + entry.name.len() + 6) % align) % align;
        let size = (entry.bytes.len() as u32).to_le_bytes();
        let mut common = Vec::new();
        for field in [10, 0, 0, 0, DOS_DATE] {
            common.extend(u16::to_le_bytes(field));
        }
        common.extend(crc32(&entry.bytes).to_le_bytes());
        common.extend(size);
        common.extend(size);
        common.extend((entry.name.len() as u16).to_le_bytes());

        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend((6 + padding as u16).to_le_bytes());
        out.extend(entry.name.as_bytes());
        out.extend(0xd935u16.to_le_bytes());
        out.extend((2 + padding as u16).to_le_bytes());
        out.extend((align as u16).to_le_bytes());
        out.resize(out.len() + padding, 0);
        out.extend(&entry.bytes);

        directory.extend(b"PK\x01\x02");
        directory.extend(10u16.to_le_bytes());
        directory.extend(&common);
        directory.extend([0; 12]);
        directory.extend((start as u32).to_le_bytes());
        directory.extend(entry.name.as_bytes());
    }
    let mut end = b"PK\x05\x06\0\0\0\0".to_vec();
    end.extend((entries.len() as u16).to_le_bytes());
    end.extend((entries.len() as u16).to_le_bytes());
    end.extend((directory.len() as u32).to_le_bytes());
    end.extend((out.len() as u32).to_le_bytes());
    end.extend([0; 2]);
    Parts { entries: out, directory, end }
}

fn number(bytes: &[u8], at: usize, count: usize) -> Option<usize> {
    let field = bytes.get(at..at.checked_add(count)?)?;
    Some(field.iter().rev().fold(0, |sum, byte| sum << 8 | *byte as usize))
}

/// The names of a zip's entries, or `None` if it isn't one.
pub fn names(file: &[u8]) -> Option<Vec<String>> {
    // A comment of up to 64 KiB may follow the end's record.
    let lowest = file.len().saturating_sub(22 + 0xffff);
    let end = (lowest..=file.len().checked_sub(22)?).rev().find(|at| file[*at..].starts_with(b"PK\x05\x06"))?;
    let mut at = number(file, end + 16, 4)?;
    let mut found = Vec::new();
    for _ in 0..number(file, end + 10, 2)? {
        if !file.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let length = number(file, at + 28, 2)?;
        found.push(String::from_utf8_lossy(file.get(at + 46..at + 46 + length)?).into_owned());
        at += 46 + length + number(file, at + 30, 2)? + number(file, at + 32, 2)?;
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_usual_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn aligns_libraries_and_reads_names_back() {
        let entry = |name: &str, bytes: &[u8]| Entry { name: name.into(), bytes: bytes.into() };
        let parts = write(&[entry("a.xml", b"abc"), entry("lib/x.so", b"\x7fELF"), entry("lib/y.so", b"\x7fELF")]);
        let at: Vec<usize> = (0..parts.entries.len()).filter(|i| parts.entries[*i..].starts_with(b"\x7fELF")).collect();
        assert_eq!(at.len(), 2);
        assert!(at.iter().all(|it| it % PAGE == 0));
        let file = [parts.entries, parts.directory, parts.end].concat();
        assert_eq!(names(&file).unwrap(), ["a.xml", "lib/x.so", "lib/y.so"]);
        assert!(names(&file[..file.len() - 1]).is_none());
        assert!(names(b"PK").is_none());
    }
}
