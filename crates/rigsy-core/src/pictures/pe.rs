use super::{invalid, Region};
use std::{fs::File, io};

pub(super) fn directories(file: &mut File, whole: Region) -> io::Result<(Region, Region)> {
    if &whole.read::<2>(file, 0)? != b"MZ" {
        return Err(invalid());
    }
    let pe = u64::from(u32::from_le_bytes(whole.read(file, 0x3c)?));
    if &whole.read::<4>(file, pe)? != b"PE\0\0" {
        return Err(invalid());
    }
    let count = u16::from_le_bytes(whole.read(file, pe + 6)?);
    if !(1..=96).contains(&count) {
        return Err(invalid());
    }
    let opt_size = u64::from(u16::from_le_bytes(whole.read(file, pe + 20)?));
    let optional = whole.sub(pe + 24, opt_size)?;
    let directories = match u16::from_le_bytes(optional.read(file, 0)?) {
        0x10b => 96,  // PE32
        0x20b => 112, // PE32+
        _ => return Err(invalid()),
    };
    if u32::from_le_bytes(optional.read(file, directories - 4)?) <= 14 {
        return Err(invalid());
    }

    let table = whole.sub(pe + 24 + opt_size, u64::from(count) * 40)?;
    let mut sections = Vec::with_capacity(usize::from(count));
    for i in 0..u64::from(count) {
        let [virtual_size, rva, raw_size, raw_start] = words(&table.read::<16>(file, i * 40 + 8)?);
        if raw_size != 0 {
            let raw = whole.sub(raw_start, raw_size)?;
            sections.push((rva, virtual_size.max(raw_size), raw));
        }
    }
    let map = |[rva, size]: [u64; 2]| {
        if rva == 0 || size == 0 || rva + size > (1 << 32) {
            return Err(invalid());
        }
        let mut hits = sections.iter().filter_map(|&(base, span, raw)| {
            let offset = rva.checked_sub(base)?;
            (offset + size <= span).then(|| raw.sub(offset, size))
        });
        let found = hits.next().ok_or_else(invalid)?;
        if hits.next().is_some() {
            return Err(invalid());
        }
        found
    };

    let cli = map(words(&optional.read::<8>(file, directories + 14 * 8)?))?;
    let header_size = u64::from(u32::from_le_bytes(cli.read(file, 0)?));
    if !(72..=cli.len).contains(&header_size) {
        return Err(invalid());
    }
    let metadata = map(words(&cli.read::<8>(file, 8)?))?;
    let resources = map(words(&cli.read::<8>(file, 24)?))?;
    Ok((metadata, resources))
}

fn words<const N: usize>(bytes: &[u8]) -> [u64; N] {
    let mut out = [0; N];
    for (word, bytes) in out.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *word = u64::from(u32::from_le_bytes(*bytes));
    }
    out
}
