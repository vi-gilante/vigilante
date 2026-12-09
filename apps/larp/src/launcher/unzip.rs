//! Takes named files out of a zip, in this program: the NVIDIA, AMD and Microsoft packages `setup.rs`
//! downloads. Stored and deflated entries, with ZIP64. Paths in the zip are only matched against, never
//! written to: each file goes to `<dest>\<name>.part`, and its length and CRC-32 are checked.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};

struct Entry {
    /// The path in the zip, `/` separated, lower case.
    path: String,
    method: u16,
    crc: u32,
    packed: u64,
    size: u64,
    /// Where its local header is.
    at: u64,
}

fn u16_at(b: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(b.get(at..at + 2).context("the zip is cut short")?.try_into()?))
}

fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(b.get(at..at + 4).context("the zip is cut short")?.try_into()?))
}

fn u64_at(b: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(b.get(at..at + 8).context("the zip is cut short")?.try_into()?))
}

fn read_at(file: &mut File, at: u64, len: u64) -> Result<Vec<u8>> {
    if len > 256 << 20 {
        bail!("the zip's directory is larger than a zip's directory is");
    }
    let mut out = vec![0; len as usize];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut out).context("the zip is cut short")?;
    Ok(out)
}

/// The central directory.
fn entries(file: &mut File) -> Result<Vec<Entry>> {
    let len = file.seek(SeekFrom::End(0))?;
    let tail_len = len.min(65_557);
    let tail = read_at(file, len - tail_len, tail_len)?;
    let end = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| tail[i..i + 4] == [b'P', b'K', 5, 6])
        .context("not a zip")?;
    let mut count = u64::from(u16_at(&tail, end + 10)?);
    let mut size = u64::from(u32_at(&tail, end + 12)?);
    let mut start = u64::from(u32_at(&tail, end + 16)?);
    if end >= 20 && tail[end - 20..end - 16] == [b'P', b'K', 6, 7] {
        let record = read_at(file, u64_at(&tail, end - 12)?, 56)?;
        count = u64_at(&record, 32)?;
        size = u64_at(&record, 40)?;
        start = u64_at(&record, 48)?;
    }
    let directory = read_at(file, start, size)?;
    let mut out = Vec::new();
    let mut at = 0usize;
    for _ in 0..count {
        if u32_at(&directory, at)? != 0x0201_4b50 {
            bail!("the zip's directory is damaged");
        }
        let name_len = usize::from(u16_at(&directory, at + 28)?);
        let extra_len = usize::from(u16_at(&directory, at + 30)?);
        let comment_len = usize::from(u16_at(&directory, at + 32)?);
        let name = directory.get(at + 46..at + 46 + name_len).context("the zip is cut short")?;
        let mut entry = Entry {
            path: String::from_utf8_lossy(name).replace('\\', "/").to_lowercase(),
            method: u16_at(&directory, at + 10)?,
            crc: u32_at(&directory, at + 16)?,
            packed: u64::from(u32_at(&directory, at + 20)?),
            size: u64::from(u32_at(&directory, at + 24)?),
            at: u64::from(u32_at(&directory, at + 42)?),
        };
        // ZIP64: what does not fit in 32 bits is in an extra field, in this order.
        let mut extra = directory.get(at + 46 + name_len..at + 46 + name_len + extra_len).context("the zip is cut short")?;
        while extra.len() >= 4 {
            let (id, n) = (u16_at(extra, 0)?, usize::from(u16_at(extra, 2)?));
            let body = extra.get(4..4 + n).context("the zip is cut short")?;
            if id == 1 {
                let mut next = 0;
                for field in [&mut entry.size, &mut entry.packed, &mut entry.at] {
                    if *field == u64::from(u32::MAX) {
                        *field = u64_at(body, next)?;
                        next += 8;
                    }
                }
            }
            extra = &extra[4 + n..];
        }
        out.push(entry);
        at += 46 + name_len + extra_len + comment_len;
    }
    Ok(out)
}

fn crc_table() -> [u32; 256] {
    std::array::from_fn(|n| (0..8).fold(n as u32, |c, _| (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())))
}

/// One entry written to `to`.
fn write_entry(file: &mut File, entry: &Entry, to: &Path) -> Result<()> {
    let header = read_at(file, entry.at, 30)?;
    if u32_at(&header, 0)? != 0x0403_4b50 {
        bail!("the zip is damaged");
    }
    let data = entry.at + 30 + u64::from(u16_at(&header, 26)?) + u64::from(u16_at(&header, 28)?);
    file.seek(SeekFrom::Start(data))?;
    let mut source = Read::by_ref(file).take(entry.packed);
    let mut out = File::create(to).with_context(|| format!("{} not made", to.display()))?;
    let table = crc_table();
    let (mut crc, mut written) = (u32::MAX, 0u64);
    let mut keep = |bytes: &[u8]| -> Result<()> {
        for &b in bytes {
            crc = table[usize::from(crc as u8 ^ b)] ^ (crc >> 8);
        }
        written += bytes.len() as u64;
        if written > entry.size {
            bail!("a file in the zip is longer than the zip says");
        }
        Ok(out.write_all(bytes)?)
    };
    let mut input = vec![0u8; 1 << 16];
    match entry.method {
        0 => loop {
            let n = source.read(&mut input)?;
            if n == 0 {
                break;
            }
            keep(&input[..n])?;
        },
        8 => {
            let mut state = zlib_rs::Inflate::new(false, 15);
            let mut output = vec![0u8; 1 << 17];
            let (mut at, mut end) = (0usize, 0usize);
            loop {
                if at == end {
                    end = source.read(&mut input)?;
                    at = 0;
                }
                let (before_in, before_out) = (state.total_in(), state.total_out());
                let status = state
                    .decompress(&input[at..end], &mut output, zlib_rs::InflateFlush::NoFlush)
                    .ok()
                    .context("a file in the zip is damaged")?;
                let (used, made) = ((state.total_in() - before_in) as usize, (state.total_out() - before_out) as usize);
                at += used;
                keep(&output[..made])?;
                if status == zlib_rs::Status::StreamEnd {
                    break;
                }
                if used == 0 && made == 0 {
                    bail!("a file in the zip is cut short");
                }
            }
        }
        other => bail!("a way of packing this program does not read ({other})"),
    }
    if written != entry.size || !crc != entry.crc {
        bail!("a file in the zip did not come out as it went in");
    }
    Ok(())
}

/// Every file's path in the zip (lower case, `/` between folders), folders left out. Nothing is read
/// but the zip's directory.
pub fn list(zip: &Path) -> Result<Vec<String>> {
    let mut file = File::open(zip).with_context(|| format!("{} not opened", zip.display()))?;
    Ok(entries(&mut file)?.into_iter().map(|e| e.path).filter(|p| !p.ends_with('/')).collect())
}

/// Writes the entry whose whole path (lower case) is `path` to the file `to`, checking its length and CRC-32.
/// The path in the zip only picks the entry: it is never used as a place to write.
pub fn extract_path(zip: &Path, path: &str, to: &Path) -> Result<()> {
    let mut file = File::open(zip).with_context(|| format!("{} not opened", zip.display()))?;
    let entries = entries(&mut file)?;
    let entry = entries.iter().find(|e| e.path == path).with_context(|| format!("{path} is not in the download"))?;
    write_entry(&mut file, entry, to)
}

/// Writes `<dest>\<name>.part` for each of `files`: the first entry of that name whose path has `need`
/// in it and none of `avoid`, whatever the case.
pub fn extract(zip: &Path, dest: &Path, need: &str, avoid: &[&str], files: &[&str]) -> Result<()> {
    let mut file = File::open(zip).with_context(|| format!("{} not opened", zip.display()))?;
    let entries = entries(&mut file)?;
    let need = need.to_lowercase();
    for name in files {
        let wanted = name.to_lowercase();
        let entry = entries
            .iter()
            .find(|e| {
                e.path.rsplit('/').next() == Some(wanted.as_str())
                    && e.path.contains(&need)
                    && !avoid.iter().any(|a| !a.is_empty() && e.path.contains(&a.to_lowercase()))
            })
            .with_context(|| format!("{name} is not in the download"))?;
        write_entry(&mut file, entry, &dest.join(format!("{name}.part")))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vig-unzip-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Text that deflates, and bytes that mostly do not.
    fn contents() -> Vec<u8> {
        let mut out = "VIgilante ".repeat(40_000).into_bytes();
        let mut x = 1u32;
        out.extend((0..400_000).map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (x >> 16) as u8
        }));
        out
    }

    #[test]
    fn a_deflated_zip_gives_the_wanted_files_and_only_those() {
        let d = folder("deflate");
        for sub in ["bin/x64", "bin/arm64", "out"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        std::fs::write(d.join("bin/x64/Thing.dll"), contents()).unwrap();
        std::fs::write(d.join("bin/arm64/thing.dll"), "the wrong one").unwrap();
        // Windows' own tar writes deflated zips, as the packages are.
        let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("tar.exe");
        let made = std::process::Command::new(tar).current_dir(&d).args(["-a", "-cf", "p.zip", "bin"]).status().unwrap();
        assert!(made.success());
        assert!(std::fs::metadata(d.join("p.zip")).unwrap().len() < contents().len() as u64, "it is deflated");
        let out = d.join("out");
        extract(&d.join("p.zip"), &out, "bin/x64", &["arm64"], &["thing.dll"]).unwrap();
        assert_eq!(std::fs::read(out.join("thing.dll.part")).unwrap(), contents());
        assert!(extract(&d.join("p.zip"), &out, "", &[], &["missing.dll"]).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stored_zip_is_read_and_a_damaged_one_refused() {
        let d = folder("stored");
        let zip = d.join("s.zip");
        crate::ziplogs::write_zip(&zip, &[("a/b.dll".to_owned(), b"stored bytes".to_vec())]).unwrap();
        extract(&zip, &d, "", &[], &["b.dll"]).unwrap();
        assert_eq!(std::fs::read(d.join("b.dll.part")).unwrap(), b"stored bytes");
        let mut bytes = std::fs::read(&zip).unwrap();
        let at = bytes.windows(6).position(|w| w == b"stored").unwrap();
        bytes[at] ^= 1;
        std::fs::write(&zip, &bytes).unwrap();
        assert!(extract(&zip, &d, "", &[], &["b.dll"]).is_err(), "the CRC");
        std::fs::write(&zip, &bytes[..bytes.len() / 2]).unwrap();
        assert!(extract(&zip, &d, "", &[], &["b.dll"]).is_err(), "half a zip");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Every entry of a real zip comes out with its CRC: `VIGILANTE_UNZIP_CHECK=<zip>`.
    #[test]
    #[ignore]
    fn every_entry_of_a_real_zip() {
        let zip = PathBuf::from(std::env::var_os("VIGILANTE_UNZIP_CHECK").expect("VIGILANTE_UNZIP_CHECK"));
        let d = folder("real");
        let mut file = File::open(&zip).unwrap();
        let all = entries(&mut file).unwrap();
        let files: Vec<&Entry> = all.iter().filter(|e| !e.path.ends_with('/')).collect();
        for entry in &files {
            write_entry(&mut file, entry, &d.join("entry.bin")).unwrap_or_else(|e| panic!("{}: {e}", entry.path));
        }
        println!("{} entries read", files.len());
        let _ = std::fs::remove_dir_all(&d);
    }
}
