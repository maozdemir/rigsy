//! The metadata streams and table widths used to locate a ManifestResource row.

use super::{invalid, take_uint, Region};
use std::{fs::File, io};

const RESOURCE_TABLE: usize = 40;
const TABLE_COUNT: usize = 45;
const RESOURCE_NAME: &[u8; 19] = b"!AvaloniaResources\0";

pub(super) fn manifest_offset(file: &mut File, root: Region) -> io::Result<u64> {
    let (tables, strings) = streams(file, root)?;
    let [.., heaps, _] = tables.read::<8>(file, 0)?;
    let valid = u64::from_le_bytes(tables.read(file, 8)?);
    if valid >> TABLE_COUNT != 0 || valid & (1 << RESOURCE_TABLE) == 0 {
        return Err(invalid());
    }
    let mut counts = [0; TABLE_COUNT];
    let mut offset = 24;
    for (i, count) in counts.iter_mut().enumerate() {
        if valid & (1 << i) != 0 {
            *count = u64::from(u32::from_le_bytes(tables.read(file, offset)?));
            offset += 4;
        }
    }
    if heaps & 0x40 != 0 {
        offset += 4;
    }
    let widths = row_widths(&counts, heaps);
    let mut manifest = None;
    for (id, (count, width)) in counts.into_iter().zip(widths).enumerate() {
        let table = tables.sub(offset, count * width)?;
        if id == RESOURCE_TABLE {
            manifest = Some(table);
        }
        offset += table.len;
    }
    let manifest = manifest.ok_or_else(invalid)?;
    let count = counts[RESOURCE_TABLE];
    if count > 16_384 {
        return Err(invalid());
    }
    let mut rows = vec![0; manifest.len as usize];
    manifest.read_into(file, 0, &mut rows)?;
    let mut found = None;
    for mut row in rows.chunks_exact(widths[RESOURCE_TABLE] as usize) {
        let offset = take_uint(&mut row, 4)?;
        let _flags = take_uint(&mut row, 4)?;
        let name = take_uint(&mut row, heap_width(heaps, 1) as usize)?;
        let implementation_width = row.len();
        let implementation = take_uint(&mut row, implementation_width)?;
        strings.sub(name, 1)?;
        let matches = strings.len - name >= RESOURCE_NAME.len() as u64
            && &strings.read::<19>(file, name)? == RESOURCE_NAME;
        if matches && (implementation != 0 || found.replace(offset).is_some()) {
            return Err(invalid());
        }
    }
    found.ok_or_else(invalid)
}

fn streams(file: &mut File, root: Region) -> io::Result<(Region, Region)> {
    if &root.read::<4>(file, 0)? != b"BSJB" {
        return Err(invalid());
    }
    let version_len = u64::from(u32::from_le_bytes(root.read(file, 12)?));
    if version_len == 0 || version_len > 1024 || !version_len.is_multiple_of(4) {
        return Err(invalid());
    }
    let count = u16::from_le_bytes(root.read(file, 18 + version_len)?);
    if !(1..=64).contains(&count) {
        return Err(invalid());
    }
    let mut offset = 20 + version_len;
    let mut streams = Vec::with_capacity(usize::from(count));
    let (mut tables, mut strings) = (None, None);
    for _ in 0..count {
        let start = u64::from(u32::from_le_bytes(root.read(file, offset)?));
        let len = u64::from(u32::from_le_bytes(root.read(file, offset + 4)?));
        let stream = root.sub(start, len)?;
        offset += 8;
        let mut name = [0; 32];
        let read_len = root.tail(offset)?.len.min(name.len() as u64) as usize;
        root.read_into(file, offset, &mut name[..read_len])?;
        let end = name[..read_len]
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(invalid)?;
        offset += (end + 1).next_multiple_of(4) as u64;
        let slot = match &name[..end] {
            b"#~" | b"#-" => Some(&mut tables),
            b"#Strings" => Some(&mut strings),
            _ => None,
        };
        if slot.is_some_and(|slot| slot.replace(stream).is_some()) {
            return Err(invalid());
        }
        if stream.len != 0 {
            streams.push(stream);
        }
    }
    streams.sort_unstable_by_key(|stream| (stream.start, stream.len));
    let mut end = root.sub(offset, 0)?.start;
    for stream in streams {
        if stream.start < end {
            return Err(invalid());
        }
        end = stream.start + stream.len;
    }
    Ok((tables.ok_or_else(invalid)?, strings.ok_or_else(invalid)?))
}

fn heap_width(flags: u8, mask: u8) -> u64 {
    if flags & mask == 0 {
        2
    } else {
        4
    }
}

fn row_widths(rows: &[u64; TABLE_COUNT], heaps: u8) -> [u64; TABLE_COUNT] {
    let s = heap_width(heaps, 1); // #Strings
    let g = heap_width(heaps, 2); // #GUID
    let b = heap_width(heaps, 4); // #Blob
    let table = |id: usize| if rows[id] < 65536 { 2 } else { 4 };
    // A coded index holds a table tag in its low bits, leaving fewer bits for the row.
    let coded = |bits, ids: &[usize]| {
        if ids.iter().any(|&id| rows[id] >= (65536u64 >> bits)) {
            4
        } else {
            2
        }
    };
    let type_def_or_ref = coded(2, &[2, 1, 27]);
    let method_def_or_ref = coded(1, &[6, 10]);
    let implementation = coded(2, &[38, 35, 39]);
    let type_or_method_def = coded(1, &[2, 6]);
    [
        2 + s + 3 * g,                                     // 0  Module
        coded(2, &[0, 26, 35, 1]) + 2 * s,                 // TypeRef
        4 + 2 * s + type_def_or_ref + table(4) + table(6), // TypeDef
        table(4),                                          // FieldPtr
        2 + s + b,                                         // Field
        table(6),                                          // MethodPtr
        8 + s + b + table(8),                              // MethodDef
        table(8),                                          // ParamPtr
        4 + s,                                             // Param
        table(2) + type_def_or_ref,                        // InterfaceImpl
        coded(3, &[2, 1, 26, 6, 27]) + s + b,              // 10 MemberRef
        2 + coded(2, &[4, 8, 23]) + b,                     // Constant
        coded(
            5,
            &[
                6, 4, 1, 2, 8, 9, 10, 0, 14, 23, 20, 17, 26, 27, 32, 35, 38, 39, 40, 42, 44, 43,
            ],
        ) + coded(3, &[6, 10])
            + b, // CustomAttribute
        coded(1, &[4, 8]) + b,                             // FieldMarshal
        2 + coded(2, &[2, 6, 32]) + b,                     // DeclSecurity
        6 + table(2),                                      // ClassLayout
        4 + table(4),                                      // FieldLayout
        b,                                                 // StandAloneSig
        table(2) + table(20),                              // EventMap
        table(20),                                         // EventPtr
        2 + s + type_def_or_ref,                           // 20 Event
        table(2) + table(23),                              // PropertyMap
        table(23),                                         // PropertyPtr
        2 + s + b,                                         // Property
        2 + table(6) + coded(1, &[20, 23]),                // MethodSemantics
        table(2) + 2 * method_def_or_ref,                  // MethodImpl
        s,                                                 // ModuleRef
        b,                                                 // TypeSpec
        2 + coded(1, &[4, 6]) + s + table(26),             // ImplMap
        4 + table(4),                                      // FieldRVA
        8,                                                 // 30 ENCLog
        4,                                                 // ENCMap
        16 + b + 2 * s,                                    // Assembly
        4,                                                 // AssemblyProcessor
        12,                                                // AssemblyOS
        12 + 2 * b + 2 * s,                                // AssemblyRef
        4 + table(35),                                     // AssemblyRefProcessor
        12 + table(35),                                    // AssemblyRefOS
        4 + s + b,                                         // File
        8 + 2 * s + implementation,                        // ExportedType
        8 + s + implementation,                            // 40 ManifestResource
        2 * table(2),                                      // NestedClass
        4 + type_or_method_def + s,                        // GenericParam
        method_def_or_ref + b,                             // MethodSpec
        table(42) + type_def_or_ref,                       // GenericParamConstraint
    ]
}
