//! What Housekeeper reads of an ELF program's layout: where its section header table ends (where a type 2 AppImage's
//! image starts) and one named section's bytes (an AppImage's update information, `.upd_info`). 32- and 64-bit, either
//! byte order.

use std::path::Path;

use housekeeper_core::{Host, SourceError};

/// The largest section read: an AppImage's `.upd_info` is 1024 bytes.
const SECTION_LIMIT: u64 = 64 * 1024;

/// The fields of an ELF header used here.
struct Header {
    little: bool,
    wide: bool,
    /// Where the section header table starts, the size of one entry and how many there are.
    table: u64,
    entry_size: u64,
    entries: u64,
    /// The entry of the section holding the sections' names.
    names: u64,
}

impl Header {
    /// `None` when `head` (the file's first 64 bytes or more) is no ELF header.
    fn read(head: &[u8]) -> Option<Self> {
        if !head.starts_with(b"\x7fELF") {
            return None;
        }
        let little = match head.get(5)? {
            1 => true,
            2 => false,
            _ => return None,
        };
        let wide = match head.get(4)? {
            1 => false,
            2 => true,
            _ => return None,
        };
        let int = |at: usize, len: usize| int(head, at, len, little);
        let (table, entry_size, entries, names) = if wide {
            (int(0x28, 8)?, int(0x3a, 2)?, int(0x3c, 2)?, int(0x3e, 2)?)
        } else {
            (int(0x20, 4)?, int(0x2e, 2)?, int(0x30, 2)?, int(0x32, 2)?)
        };
        Some(Self {
            little,
            wide,
            table,
            entry_size,
            entries,
            names,
        })
    }

    /// `(name offset, file offset, size)` of the section header `entry` (its bytes).
    fn section(&self, entry: &[u8]) -> Option<(u64, u64, u64)> {
        let int = |at: usize, len: usize| int(entry, at, len, self.little);
        if self.wide {
            Some((int(0, 4)?, int(0x18, 8)?, int(0x20, 8)?))
        } else {
            Some((int(0, 4)?, int(0x10, 4)?, int(0x14, 4)?))
        }
    }
}

/// The unsigned integer of `len` bytes at `at` in `bytes`.
fn int(bytes: &[u8], at: usize, len: usize, little: bool) -> Option<u64> {
    let bytes = bytes.get(at..at.checked_add(len)?)?;
    let fold = |value: u64, byte: &u8| (value << 8) | u64::from(*byte);
    Some(if little {
        bytes.iter().rev().fold(0, fold)
    } else {
        bytes.iter().fold(0, fold)
    })
}

/// Where the section header table ends (`e_shoff + e_shentsize × e_shnum`), which in a type 2 AppImage is where its
/// image starts. `None` when `head` (the file's first 64 bytes or more) is no ELF header.
pub(crate) fn end(head: &[u8]) -> Option<u64> {
    let header = Header::read(head)?;
    header.table.checked_add(header.entry_size.checked_mul(header.entries)?)
}

/// The bytes of the section named `name` in the ELF file at `path`; `None` when it is no ELF file or has no such
/// section.
pub(crate) fn section(host: &Host, path: &Path, name: &str) -> Result<Option<Vec<u8>>, SourceError> {
    let Some(header) = Header::read(&host.read_head(path, 64)?) else {
        return Ok(None);
    };
    let (Ok(entry_size), Ok(entries)) = (usize::try_from(header.entry_size), usize::try_from(header.entries)) else {
        return Ok(None);
    };
    let Some(table_len) = entry_size
        .checked_mul(entries)
        .filter(|len| *len > 0 && *len <= 1 << 20)
    else {
        return Ok(None);
    };
    let table = host.read_at(path, header.table, table_len)?;
    let entry = |index: u64| {
        let start = usize::try_from(index).ok()?.checked_mul(entry_size)?;
        header.section(table.get(start..start.checked_add(entry_size)?)?)
    };
    let Some((_, names_at, names_len)) = entry(header.names) else {
        return Ok(None);
    };
    let names = host.read_at(path, names_at, bounded(names_len)?)?;
    for index in 0..header.entries {
        let Some((name_at, at, len)) = entry(index) else {
            continue;
        };
        let start = usize::try_from(name_at).unwrap_or(usize::MAX);
        let found = names
            .get(start..)
            .and_then(|rest| rest.split(|byte| *byte == 0).next())
            .is_some_and(|section| section == name.as_bytes());
        if found {
            return Ok(Some(host.read_at(path, at, bounded(len)?)?));
        }
    }
    Ok(None)
}

/// `len` as a read length, refused above [`SECTION_LIMIT`].
fn bounded(len: u64) -> Result<usize, SourceError> {
    usize::try_from(len)
        .ok()
        .filter(|_| len <= SECTION_LIMIT)
        .ok_or_else(|| SourceError::parse("an ELF section", format!("{len} bytes, more than is read")))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use housekeeper_core::testing::{FakeRunner, Fixture};

    /// The first 64 bytes of an x86_64 AppImage whose section headers (64 × 30 bytes) start at 942712.
    fn header() -> Vec<u8> {
        let mut head = vec![0u8; 64];
        head[..4].copy_from_slice(b"\x7fELF");
        head[4] = 2;
        head[5] = 1;
        head[0x28..0x30].copy_from_slice(&942_712u64.to_le_bytes());
        head[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
        head[0x3c..0x3e].copy_from_slice(&30u16.to_le_bytes());
        head
    }

    #[test]
    fn the_image_starts_where_the_elf_section_headers_end() {
        assert_eq!(end(&header()), Some(942_712 + 64 * 30));
        let mut big_endian_32 = vec![0u8; 64];
        big_endian_32[..6].copy_from_slice(b"\x7fELF\x01\x02");
        big_endian_32[0x20..0x24].copy_from_slice(&1000u32.to_be_bytes());
        big_endian_32[0x2e..0x30].copy_from_slice(&40u16.to_be_bytes());
        big_endian_32[0x30..0x32].copy_from_slice(&3u16.to_be_bytes());
        assert_eq!(end(&big_endian_32), Some(1120));
        assert_eq!(end(&header()[..40]), None, "cut short");
        assert_eq!(end(b"#!/bin/sh\n"), None);
    }

    /// A 64-bit little-endian ELF file with the sections `sections` (name, contents), laid out as a linker does: the
    /// contents, then the names, then the section header table (entry 0 empty, the names section last).
    pub(crate) fn elf_with(sections: &[(&str, &[u8])]) -> Vec<u8> {
        let mut file = header();
        let mut placed = Vec::new();
        for (_, contents) in sections {
            placed.push((file.len() as u64, contents.len() as u64));
            file.extend_from_slice(contents);
        }
        let mut names = vec![0u8];
        let mut name_at = Vec::new();
        for (name, _) in sections.iter().chain([&(".shstrtab", &b""[..])]) {
            name_at.push(names.len() as u64);
            names.extend_from_slice(name.as_bytes());
            names.push(0);
        }
        let names_offset = file.len() as u64;
        file.extend_from_slice(&names);
        let table = file.len() as u64;
        let entry = |name: u64, offset: u64, size: u64| {
            let mut entry = vec![0u8; 64];
            entry[..4].copy_from_slice(&u32::try_from(name).unwrap().to_le_bytes());
            entry[0x18..0x20].copy_from_slice(&offset.to_le_bytes());
            entry[0x20..0x28].copy_from_slice(&size.to_le_bytes());
            entry
        };
        file.extend(vec![0u8; 64]);
        for (index, (offset, size)) in placed.iter().enumerate() {
            file.extend(entry(name_at[index], *offset, *size));
        }
        file.extend(entry(name_at[sections.len()], names_offset, names.len() as u64));
        let entries = u16::try_from(sections.len() + 2).unwrap();
        file[0x28..0x30].copy_from_slice(&table.to_le_bytes());
        file[0x3c..0x3e].copy_from_slice(&entries.to_le_bytes());
        file[0x3e..0x40].copy_from_slice(&(entries - 1).to_le_bytes());
        file
    }

    #[test]
    fn a_section_is_found_by_its_name() {
        let fixture = Fixture::new();
        let info = b"gh-releases-zsync|owner|app|latest|App-*x86_64.AppImage.zsync\0\0\0\0";
        fixture.file("/app.AppImage", elf_with(&[(".text", b"code"), (".upd_info", info)]));
        let host = fixture.host(FakeRunner::new());
        assert_eq!(
            section(&host, Path::new("/app.AppImage"), ".upd_info")
                .unwrap()
                .as_deref(),
            Some(&info[..])
        );
        assert_eq!(section(&host, Path::new("/app.AppImage"), ".sha256_sig").unwrap(), None);
        fixture.file("/script", "#!/bin/sh\n");
        assert_eq!(section(&host, Path::new("/script"), ".upd_info").unwrap(), None);
    }
}
