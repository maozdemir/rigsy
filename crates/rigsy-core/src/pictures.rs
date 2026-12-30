//! Read one embedded picture without loading the assembly or running any vendor code.

mod colours;
mod metadata;
mod pe;

pub use colours::{for_model, PictureColour, PictureSet};

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

const MAX_INDEX: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: u64 = 100_000;
const MAX_PATH: u64 = 4096;
const MAX_PICTURE: u64 = 16 * 1024 * 1024;

pub fn installed_assembly() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        crate::engine::find::pictures()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

pub fn read_picture(assembly: &Path, name: &str) -> io::Result<Vec<u8>> {
    let mut file = File::open(assembly)?;
    let before = file.metadata()?;
    let whole = Region {
        start: 0,
        len: before.len(),
    };
    let (metadata, resources) = pe::directories(&mut file, whole)?;
    let offset = metadata::manifest_offset(&mut file, metadata)?;
    let size = u32::from_le_bytes(resources.read(&mut file, offset)?);
    let resource = resources.sub(offset + 4, u64::from(size))?;
    let picture = picture_region(&mut file, resource, name)?;
    let mut bytes = vec![0; picture.len as usize];
    picture.read_into(&mut file, 0, &mut bytes)?;
    let after = file.metadata()?;
    if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
        return Err(invalid());
    }
    Ok(bytes)
}

fn picture_region(file: &mut File, resource: Region, name: &str) -> io::Result<Region> {
    let index_len = u32::from_le_bytes(resource.read(file, 0)?) as usize;
    if !(8..=MAX_INDEX).contains(&index_len) {
        return Err(invalid());
    }
    let payload = resource.tail(4 + index_len as u64)?;
    let mut bytes = vec![0; index_len];
    resource.read_into(file, 4, &mut bytes)?;
    let mut index = bytes.as_slice();
    let version = take_uint(&mut index, 4)?;
    let count = take_uint(&mut index, 4)?;
    if version != 2 || count > MAX_ENTRIES || count > index.len() as u64 / 9 {
        return Err(invalid());
    }
    let mut found = None;
    for _ in 0..count {
        let len = string_length(&mut index)?;
        let (path, rest) = index.split_at_checked(len).ok_or_else(invalid)?;
        let path = std::str::from_utf8(path).map_err(|_| invalid())?;
        index = rest;
        let offset = take_uint(&mut index, 4)?;
        let size = take_uint(&mut index, 4)?;
        if offset > i32::MAX as u64 || size > i32::MAX as u64 {
            return Err(invalid());
        }
        let entry = payload.sub(offset, size)?;
        if path == name {
            if size == 0 || size > MAX_PICTURE || found.is_some() {
                return Err(invalid());
            }
            found = Some(entry);
        }
    }
    if !index.is_empty() {
        return Err(invalid());
    }
    found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Device picture not found."))
}

fn string_length(input: &mut &[u8]) -> io::Result<usize> {
    let first = take_uint(input, 1)?;
    // A valid path length needs at most two bytes under MAX_PATH.
    let len = if first < 128 {
        first
    } else {
        (first & 127) | (take_uint(input, 1)? << 7)
    };
    if len == 0 || len > MAX_PATH || (first >= 128 && len < 128) {
        return Err(invalid());
    }
    Ok(len as usize)
}

#[derive(Clone, Copy)]
struct Region {
    start: u64,
    len: u64,
}

impl Region {
    fn sub(self, offset: u64, len: u64) -> io::Result<Self> {
        if offset > self.len || len > self.len - offset {
            return Err(invalid());
        }
        Ok(Self {
            start: self.start + offset,
            len,
        })
    }

    fn tail(self, offset: u64) -> io::Result<Self> {
        self.sub(offset, self.len.saturating_sub(offset))
    }

    fn read<const N: usize>(self, file: &mut File, offset: u64) -> io::Result<[u8; N]> {
        let mut bytes = [0; N];
        self.read_into(file, offset, &mut bytes)?;
        Ok(bytes)
    }

    fn read_into(self, file: &mut File, offset: u64, bytes: &mut [u8]) -> io::Result<()> {
        let range = self.sub(offset, bytes.len() as u64)?;
        file.seek(SeekFrom::Start(range.start))?;
        file.read_exact(bytes)
    }
}

fn take_uint(input: &mut &[u8], width: usize) -> io::Result<u64> {
    let (value, rest) = input.split_at_checked(width).ok_or_else(invalid)?;
    let mut bytes = [0; 8];
    bytes[..width].copy_from_slice(value);
    *input = rest;
    Ok(u64::from_le_bytes(bytes))
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unsupported or damaged NGENUITY resources.",
    )
}
