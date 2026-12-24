//! Windowed text and hex views, so a file of any size opens at once.

use crate::error::{At, Result};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use serde::Serialize;
use std::fmt::Write;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct Page {
    pub text: String,
    pub offset: u64,
    /// Where the next page starts; equals `size` at the end.
    pub next: u64,
    pub size: u64,
    pub encoding: String,
}
#[derive(Debug, Serialize)]
pub struct Probe {
    pub binary: bool,
    pub encoding: String,
    pub size: u64,
}

const SAMPLE: usize = 8192;

fn read_at(path: &Path, offset: u64, len: usize) -> Result<(Vec<u8>, u64)> {
    let mut f = File::open(path).at(path)?;
    let size = f.metadata().at(path)?.len();
    f.seek(SeekFrom::Start(offset.min(size))).at(path)?;
    let mut buf = Vec::new();
    f.take(len as u64).read_to_end(&mut buf).at(path)?;
    Ok((buf, size))
}
fn sniff(head: &[u8]) -> (&'static Encoding, bool) {
    if let Some((e, _)) = Encoding::for_bom(head) {
        return (e, false);
    }
    let nuls = head.iter().filter(|b| **b == 0).count();
    if nuls > 0 {
        // Plain Latin text in UTF-16 without a mark has a zero in every pair.
        let odd = head.iter().skip(1).step_by(2).filter(|b| **b == 0).count();
        if nuls * 10 >= head.len() * 4 {
            if odd == nuls {
                return (UTF_16LE, false);
            }
            if odd == 0 {
                return (UTF_16BE, false);
            }
        }
        return (UTF_8, true);
    }
    match std::str::from_utf8(head) {
        Ok(_) => (UTF_8, false),
        // A multi-byte character may simply be cut off at the end of the sample.
        Err(e) if e.error_len().is_none() && head.len() == SAMPLE => (UTF_8, false),
        Err(_) => {
            let control = head.iter().filter(|b| **b < 32 && !matches!(b, 9 | 10 | 12 | 13 | 27)).count();
            (WINDOWS_1252, control * 20 > head.len())
        }
    }
}
pub fn probe(path: &Path) -> Result<Probe> {
    let (head, size) = read_at(path, 0, SAMPLE)?;
    let (e, binary) = sniff(&head);
    Ok(Probe { binary, encoding: e.name().into(), size })
}

pub fn text(path: &Path, offset: u64, max: usize, encoding: Option<&str>) -> Result<Page> {
    let enc = match encoding.and_then(|e| Encoding::for_label(e.as_bytes())) {
        Some(e) => e,
        None => sniff(&read_at(path, 0, SAMPLE)?.0).0,
    };
    let (mut buf, size) = read_at(path, offset, max)?;
    let offset = offset.min(size);
    // End on a line break where possible, and never inside a character.
    if offset + (buf.len() as u64) < size {
        let wide = enc == UTF_16LE || enc == UTF_16BE;
        let nl: &[u8] = if enc == UTF_16LE { &[10, 0] } else if enc == UTF_16BE { &[0, 10] } else { &[10] };
        let step = if wide { 2 } else { 1 };
        let cut = (0..buf.len().saturating_sub(step - 1)).step_by(step).rev().take(64 * 1024).find(|&i| buf[i..].starts_with(nl));
        let end = match cut {
            Some(i) => i + step,
            None if enc == UTF_8 => match std::str::from_utf8(&buf) {
                Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => e.valid_up_to(),
                _ => buf.len(),
            },
            None => buf.len() / step * step,
        };
        buf.truncate(end.max(1));
    }
    let next = offset + buf.len() as u64;
    let body = if offset == 0 { Encoding::for_bom(&buf).map_or(&buf[..], |(_, n)| &buf[n..]) } else { &buf[..] };
    let text = enc.decode_without_bom_handling(body).0.into_owned();
    Ok(Page { text, offset, next, size, encoding: enc.name().into() })
}

pub fn hex(path: &Path, offset: u64, rows: usize) -> Result<Page> {
    let offset = offset / 16 * 16;
    let (buf, size) = read_at(path, offset, rows * 16)?;
    let mut s = String::with_capacity(rows * 80);
    for (i, line) in buf.chunks(16).enumerate() {
        let _ = write!(s, "{:010X}  ", offset + i as u64 * 16);
        for k in 0..16 {
            match line.get(k) {
                Some(b) => _ = write!(s, "{b:02X} "),
                None => s.push_str("   "),
            }
            if k == 7 {
                s.push(' ');
            }
        }
        s.push(' ');
        s.extend(line.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '·' }));
        s.push('\n');
    }
    Ok(Page { text: s, offset: offset.min(size), next: (offset + buf.len() as u64).min(size), size, encoding: "hex".into() })
}
