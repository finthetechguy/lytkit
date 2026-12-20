//! darc archives: a header, a table of 12-byte entries, UTF-16 names, then the file data.
//!
//! Entries are stored in pre-order. The first word of an entry is `is_dir << 24 | name_offset`. A
//! directory then holds its parent's index and the index just past its last descendant. A file holds
//! its data offset and size.

use alloc::string::String;
use alloc::vec::Vec;

use crate::{Context, Endian, Error, Reader, Result, lz11};

/// The four bytes at the start of a darc archive.
pub const MAGIC: [u8; 4] = *b"darc";

/// Size of the darc header.
pub const HEADER_SIZE: usize = 0x1c;

/// Size of one entry in the table.
pub const ENTRY_SIZE: usize = 12;

/// A darc archive as a tree of directories and files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Darc {
    /// Byte order of the archive.
    pub endian: Endian,
    /// Version field of the header.
    pub version: u32,
    /// The root directory. Its name is normally empty.
    pub root: Dir,
}

/// A directory in a darc archive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dir {
    /// Name of the directory.
    pub name: String,
    /// Files and directories inside it, in table order.
    pub children: Vec<Node>,
}

/// One entry inside a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// A directory.
    Dir(Dir),
    /// A file.
    File(File),
}

impl Node {
    /// Name of the entry.
    pub fn name(&self) -> &str {
        match self {
            Node::Dir(d) => &d.name,
            Node::File(f) => &f.name,
        }
    }
}

/// A file in a darc archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Name of the file.
    pub name: String,
    /// Contents of the file.
    pub data: Vec<u8>,
    // Where the data sat in the source archive, so a rewrite keeps the data order.
    pub(crate) order: u64,
}

impl File {
    /// Creates a file that is written after every file read from an archive.
    pub fn new(name: impl Into<String>, data: Vec<u8>) -> Self {
        File {
            name: name.into(),
            data,
            order: u64::MAX,
        }
    }
}

/// How an archive file was stored on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    /// A plain darc.
    None,
    /// A darc inside LZ11 data.
    Lz11,
}

/// True if `data` starts with the darc magic.
pub fn is_darc(data: &[u8]) -> bool {
    data.starts_with(&MAGIC)
}

// Directory names that only stand for "this directory" in paths.
fn is_dot(name: &str) -> bool {
    name.is_empty() || name == "."
}

fn split_path(path: &str) -> impl Iterator<Item = &str> {
    path.split(['/', '\\']).filter(|p| !is_dot(p))
}

impl Darc {
    /// Reads a darc archive.
    pub fn read(data: &[u8]) -> Result<Darc> {
        let mut r = Reader::new(data, Endian::Little);
        r.expect_magic(MAGIC)?;
        let bom = r.array::<2>()?;
        let endian = Endian::from_bom(bom).ok_or_else(|| r.invalid_at(4, "bad byte order mark"))?;
        r.set_endian(endian);
        let header_size = usize::from(r.u16()?);
        if header_size != HEADER_SIZE {
            return Err(r.invalid_at(6, "header size is not 0x1c"));
        }
        let version = r.u32()?;
        let file_size = r.u32_usize()?;
        if file_size > data.len() {
            return Err(r.invalid_at(0xc, "file size is larger than the data"));
        }
        let table_offset = r.u32_usize()?;
        let table_len = r.u32_usize()?;
        let r = r.sub(0, file_size)?;
        let table = r.sub(table_offset, table_len).context("table")?;
        let count = table.peek_u32(8).context("table")? as usize;
        let count = table.check_count(count, ENTRY_SIZE).context("table")?;
        if count == 0 {
            return Err(table.invalid_at(8, "the table has no root entry"));
        }
        let names = table.sub(count * ENTRY_SIZE, table_len - count * ENTRY_SIZE)?;

        let read_entry = |i: usize| -> Result<(bool, String, u32, u32)> {
            let mut e = table.at(i * ENTRY_SIZE)?;
            let word = e.u32()?;
            let is_dir = match word >> 24 {
                0 => false,
                1 => true,
                _ => return Err(e.invalid_at(i * ENTRY_SIZE, "entry kind is not 0 or 1")),
            };
            let name = read_name(&names, (word & 0xff_ffff) as usize)?;
            Ok((is_dir, name, e.u32()?, e.u32()?))
        };

        let (root_is_dir, root_name, _, _) = read_entry(0).context(("entry", 0))?;
        if !root_is_dir {
            return Err(table.invalid_at(0, "the root entry is not a directory"));
        }
        let root = Dir {
            name: root_name,
            children: Vec::new(),
        };
        let mut stack = alloc::vec![(root, count)];
        for i in 1..count {
            close_dirs(&mut stack, i);
            let (is_dir, name, a, b) = read_entry(i).context(("entry", i))?;
            let parent_end = stack.last().map_or(count, |(_, end)| *end);
            if is_dir {
                let end = b as usize;
                if end <= i || end > parent_end {
                    return Err(table
                        .invalid_at(i * ENTRY_SIZE + 8, "directory end is out of range")
                        .context(("entry", i)));
                }
                stack.push((
                    Dir {
                        name,
                        children: Vec::new(),
                    },
                    end,
                ));
            } else {
                let bytes = r.slice(a as usize, b as usize).context(("entry", i))?;
                let file = File {
                    name,
                    data: bytes.to_vec(),
                    order: u64::from(a),
                };
                if let Some((dir, _)) = stack.last_mut() {
                    dir.children.push(Node::File(file));
                }
            }
        }
        close_dirs(&mut stack, count);
        let (root, _) = stack
            .pop()
            .ok_or_else(|| Error::invalid("the table has no root entry", table_offset))?;
        Ok(Darc {
            endian,
            version,
            root,
        })
    }

    /// Reads a darc archive that may be wrapped in LZ11 data.
    pub fn read_container(data: &[u8]) -> Result<(Darc, Compression)> {
        if lz11::is_lz11(data) {
            let raw = lz11::decode(data).context("lz11")?;
            Ok((Darc::read(&raw)?, Compression::Lz11))
        } else {
            Ok((Darc::read(data)?, Compression::None))
        }
    }

    /// Every file with its path, in table order. Paths use `/` and leave out `.` directories.
    pub fn files(&self) -> Vec<(String, &File)> {
        let mut out = Vec::new();
        walk(&self.root, &mut String::new(), &mut out);
        out
    }

    /// The file at `path`, if there is one.
    pub fn file(&self, path: &str) -> Option<&File> {
        let mut dir = &self.root;
        let mut parts = split_path(path).peekable();
        while let Some(part) = parts.next() {
            let last = parts.peek().is_none();
            dir = match find_child(dir, part, last)? {
                Node::Dir(d) => d,
                Node::File(f) => return last.then_some(f),
            };
        }
        None
    }

    /// The file at `path` for changing, if there is one.
    pub fn file_mut(&mut self, path: &str) -> Option<&mut File> {
        let mut dir = &mut self.root;
        let mut parts = split_path(path).peekable();
        while let Some(part) = parts.next() {
            let last = parts.peek().is_none();
            dir = match find_child_mut(dir, part, last)? {
                Node::Dir(d) => d,
                Node::File(f) => return last.then_some(f),
            };
        }
        None
    }
}

fn close_dirs(stack: &mut Vec<(Dir, usize)>, index: usize) {
    while stack.len() > 1 && stack.last().is_some_and(|(_, end)| *end <= index) {
        let Some((dir, _)) = stack.pop() else { return };
        if let Some((parent, _)) = stack.last_mut() {
            parent.children.push(Node::Dir(dir));
        }
    }
}

fn read_name(names: &Reader<'_>, offset: usize) -> Result<String> {
    let mut r = names.at(offset)?;
    let raw = r.cstr16()?;
    let endian = r.endian();
    let units = raw.chunks_exact(2).map(|u| match endian {
        Endian::Little => u16::from_le_bytes([u[0], u[1]]),
        Endian::Big => u16::from_be_bytes([u[0], u[1]]),
    });
    char::decode_utf16(units)
        .collect::<core::result::Result<String, _>>()
        .map_err(|_| names.invalid_at(offset, "name is not valid UTF-16"))
}

// Finds a child by name, looking through `.` directories on the way.
fn find_child<'a>(dir: &'a Dir, name: &str, last: bool) -> Option<&'a Node> {
    for child in &dir.children {
        match child {
            Node::Dir(d) if is_dot(&d.name) => {
                if let Some(hit) = find_child(d, name, last) {
                    return Some(hit);
                }
            }
            Node::Dir(d) if !last && d.name == name => return Some(child),
            Node::File(f) if last && f.name == name => return Some(child),
            _ => {}
        }
    }
    None
}

fn find_child_mut<'a>(dir: &'a mut Dir, name: &str, last: bool) -> Option<&'a mut Node> {
    let index = dir.children.iter().position(|child| match child {
        Node::Dir(d) if is_dot(&d.name) => find_child(d, name, last).is_some(),
        Node::Dir(d) => !last && d.name == name,
        Node::File(f) => last && f.name == name,
    })?;
    let through = matches!(&dir.children[index], Node::Dir(d) if is_dot(&d.name));
    if !through {
        return dir.children.get_mut(index);
    }
    match &mut dir.children[index] {
        Node::Dir(d) => find_child_mut(d, name, last),
        Node::File(_) => None,
    }
}

fn walk<'a>(dir: &'a Dir, prefix: &mut String, out: &mut Vec<(String, &'a File)>) {
    for child in &dir.children {
        match child {
            Node::Dir(d) => {
                let len = prefix.len();
                if !is_dot(&d.name) {
                    prefix.push_str(&d.name);
                    prefix.push('/');
                }
                walk(d, prefix, out);
                prefix.truncate(len);
            }
            Node::File(f) => {
                let mut path = prefix.clone();
                path.push_str(&f.name);
                out.push((path, f));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    // Builds a small archive by hand: root, ".", "blyt" with "a.bclyt", then "b.bin" in ".".
    fn sample() -> Vec<u8> {
        let names: Vec<&str> = vec!["", ".", "blyt", "a.bclyt", "b.bin"];
        let mut name_table = Vec::new();
        let mut name_offsets = Vec::new();
        for n in &names {
            name_offsets.push(name_table.len() as u32);
            for u in n.encode_utf16() {
                name_table.extend_from_slice(&u.to_le_bytes());
            }
            name_table.extend_from_slice(&[0, 0]);
        }
        let table_len = names.len() * ENTRY_SIZE + name_table.len();
        let data_start = (HEADER_SIZE + table_len).next_multiple_of(0x20);
        let a = b"CLYT-ish";
        let b_off = (data_start + a.len()).next_multiple_of(0x20);
        let b = b"bin";
        let total = b_off + b.len();
        let mut out = Vec::new();
        out.extend_from_slice(b"darc\xff\xfe\x1c\x00");
        for v in [
            0x0100_0000,
            total as u32,
            HEADER_SIZE as u32,
            table_len as u32,
            data_start as u32,
        ] {
            out.extend_from_slice(&u32::to_le_bytes(v));
        }
        let entries: [(u32, u32, u32); 5] = [
            (1, 0, 5),
            (1, 0, 5),
            (1, 1, 4),
            (0, data_start as u32, a.len() as u32),
            (0, b_off as u32, b.len() as u32),
        ];
        for (i, (dir, x, y)) in entries.iter().enumerate() {
            for v in [dir << 24 | name_offsets[i], *x, *y] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out.extend_from_slice(&name_table);
        out.resize(data_start, 0);
        out.extend_from_slice(a);
        out.resize(b_off, 0);
        out.extend_from_slice(b);
        out
    }

    #[test]
    fn reads_tree_and_paths() {
        let darc = Darc::read(&sample()).unwrap();
        assert_eq!(darc.endian, Endian::Little);
        assert_eq!(darc.version, 0x0100_0000);
        let files: Vec<_> = darc
            .files()
            .into_iter()
            .map(|(p, f)| (p, f.data.clone()))
            .collect();
        assert_eq!(
            files,
            [
                ("blyt/a.bclyt".into(), b"CLYT-ish".to_vec()),
                ("b.bin".into(), b"bin".to_vec())
            ]
        );
        assert_eq!(darc.file("blyt/a.bclyt").unwrap().data, b"CLYT-ish");
        assert_eq!(darc.file("./blyt/a.bclyt").unwrap().data, b"CLYT-ish");
        assert_eq!(darc.file("b.bin").unwrap().data, b"bin");
        assert!(darc.file("blyt").is_none());
        assert!(darc.file("blyt/missing").is_none());
        assert!(darc.file("b.bin/x").is_none());
        darc.clone().file_mut("blyt/a.bclyt").unwrap().data.clear();
    }

    #[test]
    fn reads_lz11_container() {
        let raw = sample();
        let mut lz = vec![lz11::MAGIC];
        lz.extend_from_slice(&(raw.len() as u32).to_le_bytes()[..3]);
        for chunk in raw.chunks(8) {
            lz.push(0);
            lz.extend_from_slice(chunk);
        }
        let (darc, how) = Darc::read_container(&lz).unwrap();
        assert_eq!(how, Compression::Lz11);
        assert_eq!(darc, Darc::read(&raw).unwrap());
        assert_eq!(Darc::read_container(&raw).unwrap().1, Compression::None);
    }

    #[test]
    fn bad_tables_are_errors() {
        let good = sample();
        let patch = |at: usize, v: u32| {
            let mut b = good.clone();
            b[at..at + 4].copy_from_slice(&v.to_le_bytes());
            b
        };
        let entry = |i: usize, field: usize| HEADER_SIZE + i * ENTRY_SIZE + field * 4;
        // Directory end before itself, and past its parent.
        assert!(Darc::read(&patch(entry(2, 2), 2)).is_err());
        assert!(Darc::read(&patch(entry(2, 2), 6)).is_err());
        // Root count larger than the table.
        assert!(Darc::read(&patch(entry(0, 2), 0xffff_ffff)).is_err());
        assert!(Darc::read(&patch(entry(0, 2), 0)).is_err());
        // File data out of range, and a name offset past the names.
        assert!(Darc::read(&patch(entry(3, 1), 0xffff_fff0)).is_err());
        assert!(Darc::read(&patch(entry(3, 0), 0x00ff_ffff)).is_err());
        // Root that is a file, and an unknown entry kind.
        assert!(Darc::read(&patch(entry(0, 0), 0)).is_err());
        assert!(Darc::read(&patch(entry(1, 0), 0x0200_0000)).is_err());
        // Bad header fields.
        assert!(Darc::read(&patch(0xc, 0xffff_ffff)).is_err());
        assert!(Darc::read(&patch(0x10, 0xffff_0000)).is_err());
        assert!(Darc::read(&good[..0x10]).is_err());
        assert!(Darc::read(b"darc\x00\x00").is_err());
    }

    #[test]
    fn truncations_never_panic() {
        let good = sample();
        for len in 0..good.len() {
            let _ = Darc::read(&good[..len]);
        }
        for i in 0..good.len() {
            for v in [0, 1, 0x7f, 0xff] {
                let mut b = good.clone();
                b[i] = v;
                let _ = Darc::read(&b);
            }
        }
    }
}
