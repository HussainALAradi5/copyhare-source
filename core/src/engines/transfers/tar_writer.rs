//! Writes a ustar archive straight into a stream, with no temporary file
//! (copyhare-docs: core/engines/transfers/tar-writer.md).

use crate::constants::transfers::{
    GATE_PIECE_BYTES, STREAM_BUFFER_BYTES, TAR_BLOCK_BYTES, TAR_OCTAL_SIZE_MAX, USTAR_NAME_MAX,
    USTAR_PREFIX_MAX,
};
use crate::errors::{AppError, AppResult, codes};
use std::collections::HashSet;
use std::io::{Read, Write};

const ZEROS: [u8; TAR_BLOCK_BYTES] = [0; TAR_BLOCK_BYTES];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    LongName,
}

impl EntryKind {
    fn flag(self) -> u8 {
        match self {
            Self::File => b'0',
            Self::Directory => b'5',
            Self::LongName => b'L',
        }
    }

    fn mode(self) -> u32 {
        match self {
            Self::Directory => 0o755,
            Self::File | Self::LongName => 0o644,
        }
    }
}

/// How a streamed file ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamedFile {
    Complete,
    /// The file got shorter while it was read; the rest was padded with zeros.
    Shortened,
}

pub struct TarWriter<W: Write> {
    out: W,
    folders: HashSet<String>,
    /// Bytes the stream accepted, headers and padding included.
    written: u64,
}

impl<W: Write> TarWriter<W> {
    pub fn new(out: W) -> Self {
        Self {
            out,
            folders: HashSet::new(),
            written: 0,
        }
    }

    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn into_inner(self) -> W {
        self.out
    }

    /// Writes a folder entry once per stream, parents first.
    pub fn write_directory(&mut self, relative: &str, modified: i64) -> AppResult<()> {
        let relative = relative.trim_matches('/');
        if relative.is_empty() || self.folders.contains(relative) {
            return Ok(());
        }
        if let Some((parent, _)) = relative.rsplit_once('/') {
            self.write_directory(parent, modified)?;
        }
        let blocks = encode_header(&format!("{relative}/"), 0, modified, EntryKind::Directory);
        self.put(&blocks)?;
        self.folders.insert(relative.to_string());
        Ok(())
    }

    /// Writes a buffered file: its parent folders, header, data, and padding.
    pub fn write_file(&mut self, relative: &str, data: &[u8], modified: i64) -> AppResult<()> {
        self.start_file(relative, data.len() as u64, modified)?;
        self.put(data)?;
        self.pad(data.len() as u64)
    }

    /// Streams a big file from `reader` in chunks. When the file ends early, pads with zeros so the
    /// archive stays valid and reports `Shortened`.
    pub fn write_file_from(
        &mut self,
        relative: &str,
        size: u64,
        modified: i64,
        reader: &mut impl Read,
        mut on_chunk: impl FnMut(u64),
    ) -> AppResult<StreamedFile> {
        self.start_file(relative, size, modified)?;
        let mut buffer = vec![0u8; STREAM_BUFFER_BYTES.min(size.max(1) as usize)];
        let mut left = size;
        while left > 0 {
            let want = buffer.len().min(left as usize);
            let read = match reader.read(&mut buffer[..want]) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            // Told in pieces, so the speed stays readable under a low limit.
            for piece in buffer[..read].chunks(GATE_PIECE_BYTES) {
                self.put(piece)?;
                left -= piece.len() as u64;
                on_chunk(piece.len() as u64);
            }
        }
        let ending = if left > 0 {
            while left > 0 {
                let n = left.min(ZEROS.len() as u64) as usize;
                self.put(&ZEROS[..n])?;
                left -= n as u64;
            }
            StreamedFile::Shortened
        } else {
            StreamedFile::Complete
        };
        self.pad(size)?;
        Ok(ending)
    }

    /// Writes the end of the archive (two zero blocks) and flushes, so the device's tar exits.
    pub fn finish(&mut self) -> AppResult<()> {
        self.put(&ZEROS)?;
        self.put(&ZEROS)?;
        self.out.flush().map_err(stream_failed)
    }

    fn start_file(&mut self, relative: &str, size: u64, modified: i64) -> AppResult<()> {
        if let Some((parent, _)) = relative.rsplit_once('/') {
            self.write_directory(parent, modified)?;
        }
        let blocks = encode_header(relative, size, modified, EntryKind::File);
        self.put(&blocks)
    }

    fn pad(&mut self, size: u64) -> AppResult<()> {
        let rest = (size % TAR_BLOCK_BYTES as u64) as usize;
        if rest > 0 {
            self.put(&ZEROS[..TAR_BLOCK_BYTES - rest])?;
        }
        Ok(())
    }

    fn put(&mut self, bytes: &[u8]) -> AppResult<()> {
        self.out.write_all(bytes).map_err(stream_failed)?;
        self.written += bytes.len() as u64;
        Ok(())
    }
}

fn stream_failed(error: std::io::Error) -> AppError {
    AppError::new(
        codes::STREAM_FAILED,
        format!("The stream to the device closed: {error}"),
    )
}

/// Builds the header blocks for one entry: a GNU long-name entry first when the path fits neither
/// the name field nor a prefix split.
pub fn encode_header(path: &str, size: u64, modified: i64, kind: EntryKind) -> Vec<u8> {
    let bytes = path.as_bytes();
    let (prefix, name, long) = split_path(bytes);
    let mut blocks = Vec::with_capacity(TAR_BLOCK_BYTES * 3);
    if long {
        let mut data = bytes.to_vec();
        data.push(0);
        blocks.extend(header(
            b"",
            b"././@LongLink",
            data.len() as u64,
            0,
            EntryKind::LongName,
        ));
        blocks.extend(&data);
        let rest = data.len() % TAR_BLOCK_BYTES;
        if rest > 0 {
            blocks.extend(&ZEROS[..TAR_BLOCK_BYTES - rest]);
        }
    }
    blocks.extend(header(prefix, name, size, modified, kind));
    blocks
}

/// (prefix, name, needs a long-name entry). Splits at a slash so the end fits 100 bytes and the start 155.
fn split_path(path: &[u8]) -> (&[u8], &[u8], bool) {
    if path.len() <= USTAR_NAME_MAX {
        return (b"", path, false);
    }
    // A trailing slash (folders) belongs to the name part.
    let body = path.strip_suffix(b"/").unwrap_or(path);
    for (at, _) in body.iter().enumerate().rev().filter(|(_, b)| **b == b'/') {
        let (prefix, name) = (&path[..at], &path[at + 1..]);
        if prefix.len() <= USTAR_PREFIX_MAX && !name.is_empty() && name.len() <= USTAR_NAME_MAX {
            return (prefix, name, false);
        }
        if name.len() > USTAR_NAME_MAX {
            break;
        }
    }
    (b"", &path[..USTAR_NAME_MAX], true)
}

fn header(prefix: &[u8], name: &[u8], size: u64, modified: i64, kind: EntryKind) -> [u8; 512] {
    let mut h = [0u8; TAR_BLOCK_BYTES];
    h[..name.len()].copy_from_slice(name);
    octal(&mut h[100..108], u64::from(kind.mode()));
    octal(&mut h[108..116], 0);
    octal(&mut h[116..124], 0);
    if size <= TAR_OCTAL_SIZE_MAX {
        octal(&mut h[124..136], size);
    } else {
        // Base-256: high bit set, the number big-endian in the rest.
        h[124] = 0x80;
        for (i, byte) in size.to_be_bytes().iter().enumerate() {
            h[128 + i] = *byte;
        }
    }
    octal(&mut h[136..148], modified.max(0) as u64);
    h[156] = kind.flag();
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[345..345 + prefix.len()].copy_from_slice(prefix);
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|b| u32::from(*b)).sum();
    let text = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(text.as_bytes());
    h
}

/// Zero-padded octal, ending with NUL.
fn octal(field: &mut [u8], value: u64) {
    let digits = field.len() - 1;
    let text = format!("{value:0digits$o}");
    let text = &text.as_bytes()[text.len().saturating_sub(digits)..];
    field[..digits].copy_from_slice(text);
    field[digits] = 0;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checksum_ok(h: &[u8]) -> bool {
        let stored = std::str::from_utf8(&h[148..154]).unwrap();
        let stored = u32::from_str_radix(stored, 8).unwrap();
        let sum: u32 = h
            .iter()
            .enumerate()
            .map(|(i, b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u32::from(*b)
                }
            })
            .sum();
        stored == sum
    }

    #[test]
    fn short_names_use_the_name_field() {
        let h = encode_header("Game/data.bin", 1234, 1_700_000_000, EntryKind::File);
        assert_eq!(h.len(), 512);
        assert_eq!(&h[..13], b"Game/data.bin");
        assert_eq!(&h[124..135], b"00000002322");
        assert_eq!(h[156], b'0');
        assert_eq!(&h[257..263], b"ustar\0");
        assert!(checksum_ok(&h));
    }

    #[test]
    fn long_paths_split_into_prefix_and_name() {
        let path = format!("{}/{}", "a".repeat(120), "b".repeat(90));
        let h = encode_header(&path, 1, 0, EntryKind::File);
        assert_eq!(h.len(), 512, "fits ustar, no long-name entry");
        assert_eq!(&h[345..465], "a".repeat(120).as_bytes());
        assert_eq!(&h[..90], "b".repeat(90).as_bytes());
    }

    #[test]
    fn paths_that_do_not_split_get_a_long_name_entry() {
        let path = format!("{}/{}", "a".repeat(50), "c".repeat(140));
        let h = encode_header(&path, 1, 0, EntryKind::File);
        assert_eq!(h[156], b'L');
        assert_eq!(&h[..13], b"././@LongLink");
        assert_eq!(&h[512..512 + path.len()], path.as_bytes());
        assert_eq!(h.len(), 512 * 3);
        assert!(checksum_ok(&h[1024..]));
    }

    #[test]
    fn sizes_over_8_gb_use_base_256() {
        let size = 9 * 1024 * 1024 * 1024u64;
        let h = encode_header("big.bin", size, 0, EntryKind::File);
        assert_eq!(h[124], 0x80);
        assert_eq!(u64::from_be_bytes(h[128..136].try_into().unwrap()), size);
    }

    #[test]
    fn folders_come_once_and_parents_first() {
        let mut writer = TarWriter::new(Vec::new());
        writer.write_file("A/B/one.txt", b"hello", 0).unwrap();
        writer.write_file("A/B/two.txt", b"", 0).unwrap();
        writer.finish().unwrap();
        let out = writer.into_inner();
        // A/, A/B/, one.txt (header + 1 data block), two.txt (header), 2 end blocks.
        assert_eq!(out.len(), 512 * 7);
        assert_eq!(&out[..2], b"A/");
        assert_eq!(&out[512..516], b"A/B/");
    }

    #[test]
    fn a_shortened_stream_is_padded() {
        let mut writer = TarWriter::new(Vec::new());
        let mut short: &[u8] = b"abc";
        let ending = writer
            .write_file_from("f.bin", 10, 0, &mut short, |_| {})
            .unwrap();
        assert_eq!(ending, StreamedFile::Shortened);
        assert_eq!(writer.written(), 1024);
    }

    /// Windows 10 and later ship bsdtar as `tar`; it must list what we write, long names included.
    #[test]
    fn system_tar_reads_the_archive() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("t.tar");
        let long = format!("{}/{}/file.txt", "x".repeat(150), "y".repeat(120));
        let names = [
            "Game/a.txt",
            "Game/Ünïcødé 名前 😀.txt",
            "Game/empty/",
            long.as_str(),
        ];
        let mut writer = TarWriter::new(std::fs::File::create(&archive).unwrap());
        writer.write_file(names[0], b"one", 1_700_000_000).unwrap();
        writer.write_file(names[1], b"two", 1_700_000_000).unwrap();
        writer.write_directory("Game/empty", 1_700_000_000).unwrap();
        writer
            .write_file(names[3], b"three", 1_700_000_000)
            .unwrap();
        writer.finish().unwrap();
        drop(writer);
        let Ok(output) = std::process::Command::new("tar")
            .arg("-tf")
            .arg(&archive)
            .output()
        else {
            eprintln!("no tar on this machine; skipped");
            return;
        };
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        // bsdtar prints names in the console code page, so the non-ASCII name is checked in the bytes.
        let listed = String::from_utf8_lossy(&output.stdout);
        assert_eq!(listed.lines().count(), 7, "{listed}");
        for name in [names[0], names[2], names[3]] {
            assert!(
                listed.lines().any(|l| l == name),
                "{name} missing in:\n{listed}"
            );
        }
        let bytes = std::fs::read(&archive).unwrap();
        assert!(
            bytes
                .windows(names[1].len())
                .any(|w| w == names[1].as_bytes())
        );
    }
}
