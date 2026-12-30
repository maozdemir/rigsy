use std::io;

use windows::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER},
};

pub(super) struct Listener {
    pub(super) port: u16,
    pub(super) pid: u32,
    pub(super) ipv4: bool,
}

pub(super) fn listeners() -> Result<Vec<Listener>, String> {
    let mut out = Vec::new();
    // AF_INET and AF_INET6 use the same count header and different row widths.
    for (family, width, port) in [(2, 6, 2), (23, 14, 5)] {
        let mut size = 0;
        let mut words = Vec::<u32>::new();
        for attempt in 0..4 {
            let data = (!words.is_empty()).then(|| words.as_mut_ptr().cast());
            let code = unsafe {
                GetExtendedTcpTable(
                    data,
                    &mut size,
                    false,
                    family,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if code == 0 {
                let Some((&count, rows)) = words.split_first() else {
                    break;
                };
                out.extend(
                    rows.chunks_exact(width)
                        .take(count as usize)
                        .map(|row| Listener {
                            port: u16::from_be(row[port] as u16),
                            pid: row[width - 1],
                            ipv4: family == 2,
                        }),
                );
                break;
            }
            if code != ERROR_INSUFFICIENT_BUFFER.0 || attempt == 3 {
                return Err(format!(
                    "Can't check sound engine ports. {}",
                    io::Error::from_raw_os_error(code as i32)
                ));
            }
            words.resize((size as usize).div_ceil(4), 0);
        }
    }
    Ok(out)
}
