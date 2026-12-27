//! darc archives: a header, a table of 12-byte entries, UTF-16 names, then the file data.
//!
//! Entries are stored in pre-order. The first word of an entry is `is_dir << 24 | name_offset`. A
//! directory then holds its parent's index and the index just past its last descendant. A file holds
//! its data offset and size.
//!
//! Writing keeps the source layout: names in entry order, then the data in the order it had, each file
//! with the alignment it had. A new file is aligned to 0x80 if it is a `.bclim` texture and to 0x20
//! otherwise.

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{Context, Endian, Error, Reader, Result, Writer, blz, lz10, lz11};

/// The four bytes at the start of a darc archive.
pub const MAGIC: [u8; 4] = *b"darc";

/// Size of the darc header.
pub const HEADER_SIZE: usize = 0x1c;

/// Size of one entry in the table.
pub const ENTRY_SIZE: usize = 12;

// Largest alignment taken from a source archive.
const MAX_ALIGN: u32 = 0x1000;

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
    /// Data alignment to write with. [`Darc::read`] sets it from the source archive, and `None` picks
    /// it from the name.
    pub align: Option<u32>,
    // Where the data sat in the source archive, so a rewrite keeps the data order.
    pub(crate) order: u64,
    // The source data offset was right after the table, before the first file.
    pub(crate) early_align: Option<usize>,
}

impl File {
    /// Creates a file that is written after every file read from an archive.
    pub fn new(name: impl Into<String>, data: Vec<u8>) -> Self {
        File {
            name: name.into(),
            data,
            align: None,
            order: u64::MAX,
            early_align: None,
        }
    }
}

/// How an archive file was stored on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Compression {
    /// A plain darc.
    None,
    /// A darc inside LZ11 data.
    Lz11,
    /// A darc inside LZ10 data.
    Lz10,
    /// A darc inside backward LZ data.
    Blz,
    /// Yaz0 data.
    Yaz0,
}

impl Compression {
    /// Detects the compression from the header or footer.
    pub fn detect(data: &[u8]) -> Compression {
        if data.starts_with(b"Yaz0") {
            Compression::Yaz0
        } else if data.starts_with(b"SARC") {
            Compression::None
        } else if is_blz_container(data) {
            Compression::Blz
        } else if lz11::is_lz11(data) {
            Compression::Lz11
        } else if lz10::is_lz10(data) {
            Compression::Lz10
        } else {
            Compression::None
        }
    }

    /// Removes the compression from `data`.
    pub fn decode(self, data: &[u8]) -> Result<Cow<'_, [u8]>> {
        Ok(match self {
            Compression::Yaz0 => Cow::Owned(crate::yaz0::decode(data).context("Yaz0")?),
            Compression::Blz => Cow::Owned(blz::decode(data).context("blz")?),
            Compression::None => Cow::Borrowed(data),
            Compression::Lz11 => Cow::Owned(lz11::decode(data).context("lz11")?),
            Compression::Lz10 => Cow::Owned(lz10::decode(data).context("lz10")?),
        })
    }

    /// Compresses `data`.
    pub fn encode(self, data: Vec<u8>) -> Result<Vec<u8>> {
        match self {
            Compression::None => Ok(data),
            Compression::Yaz0 => crate::yaz0::encode(&data),
            Compression::Blz => blz::encode(&data),
            Compression::Lz11 => lz11::encode(&data),
            Compression::Lz10 => lz10::encode(&data),
        }
    }

    /// Compresses `data` and keeps the Yaz0 alignment of the file `original`.
    pub fn encode_like(self, data: Vec<u8>, original: &[u8]) -> Result<Vec<u8>> {
        match self {
            Compression::Yaz0 => crate::yaz0::encode_like(&data, original),
            _ => self.encode(data),
        }
    }
}

/// True if `data` starts with the darc magic outside a BLZ stream.
pub fn is_darc(data: &[u8]) -> bool {
    data.starts_with(&MAGIC) && !is_blz_container(data)
}

fn is_blz_container(data: &[u8]) -> bool {
    // A plain darc can end with a BLZ file.
    if data.starts_with(&MAGIC)
        && data.len() >= HEADER_SIZE
        && let Some(endian) = Endian::from_bom([data[4], data[5]])
    {
        let r = Reader::new(data, endian);
        if r.peek_u16(6).ok() == Some(HEADER_SIZE as u16)
            && r.peek_u32(12).is_ok_and(|size| size as usize == data.len())
        {
            return false;
        }
    }
    blz::is_blz(data)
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
        let data_offset = r.u32_usize()?;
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
                    align: None,
                    order: u64::from(a),
                    early_align: None,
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
        let mut darc = Darc {
            endian,
            version,
            root,
        };
        let table_end = table_offset.saturating_add(table_len);
        keep_layout(&mut darc.root, table_end, data_offset);
        Ok(darc)
    }

    /// Reads a darc archive that may be wrapped in BLZ, LZ10 or LZ11 data.
    pub fn read_container(data: &[u8]) -> Result<(Darc, Compression)> {
        let compression = Compression::detect(data);
        Ok((Darc::read(&compression.decode(data)?)?, compression))
    }

    /// Every file with its path, in table order. Paths use `/` and leave out `.` directories.
    pub fn files(&self) -> Vec<(String, &File)> {
        let mut out = Vec::new();
        walk(&self.root, &mut String::new(), &mut out);
        out
    }

    /// The file at `path`, if there is one.
    pub fn file(&self, path: &str) -> Option<&File> {
        let route = self.route(path)?;
        let (last, dirs) = route.split_last()?;
        let mut dir = &self.root;
        for &i in dirs {
            dir = match &dir.children[i] {
                Node::Dir(d) => d,
                Node::File(_) => return None,
            };
        }
        match &dir.children[*last] {
            Node::File(f) => Some(f),
            Node::Dir(_) => None,
        }
    }

    /// The file at `path` for changing, if there is one.
    pub fn file_mut(&mut self, path: &str) -> Option<&mut File> {
        let route = self.route(path)?;
        let (last, dirs) = route.split_last()?;
        match &mut parent_mut(&mut self.root, dirs)?.children[*last] {
            Node::File(f) => Some(f),
            Node::Dir(_) => None,
        }
    }

    // Child indices from the root to the first file that `path` names.
    fn route(&self, path: &str) -> Option<Vec<usize>> {
        let parts: Vec<&str> = split_path(path).collect();
        let mut route = Vec::new();
        find_route(&self.root, &parts, &mut route).then_some(route)
    }

    /// Creates an empty little-endian archive.
    pub fn new() -> Darc {
        Darc {
            endian: Endian::Little,
            version: 0x0100_0000,
            root: Dir::default(),
        }
    }

    /// Writes the archive.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut entries = alloc::vec![Entry {
            name: &self.root.name,
            kind: EntryKind::Dir { parent: 0, end: 0 },
        }];
        flatten(&self.root, 0, &mut entries);
        let count = entries.len();
        if let EntryKind::Dir { end, .. } = &mut entries[0].kind {
            *end = count;
        }

        let mut names = Writer::new(self.endian);
        let mut name_offsets = Vec::with_capacity(count);
        for e in &entries {
            name_offsets.push(names.pos());
            e.name.encode_utf16().for_each(|u| names.u16(u));
            names.u16(0);
        }
        let names = names.into_inner();
        let table_len = count * ENTRY_SIZE + names.len();
        let table_end = HEADER_SIZE + table_len;

        // Files keep the data order they had when read; new files go last, in table order.
        let mut files: Vec<(usize, &File)> = entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e.kind {
                EntryKind::File(f) => Some((i, f)),
                EntryKind::Dir { .. } => None,
            })
            .collect();
        // An empty file sits where the next file starts, so it sorts first and takes no alignment.
        files.sort_by_key(|(i, f)| (f.order, !f.data.is_empty(), *i));
        let mut offsets = alloc::vec![0usize; count];
        let mut pos = table_end;
        for &(i, f) in &files {
            if !f.data.is_empty() {
                let align = f.align.map_or(data_align(&f.name), |a| a.max(1) as usize);
                pos = pos.next_multiple_of(align);
            }
            offsets[i] = pos;
            pos += f.data.len();
        }
        let first_data = files.iter().find(|(_, f)| !f.data.is_empty());
        let data_offset = match files.first() {
            Some(&(i, f)) => f
                .early_align
                .map(|align| table_end.next_multiple_of(align))
                .filter(|&early| first_data.is_none_or(|&(d, _)| early < offsets[d]))
                .unwrap_or(offsets[i]),
            None => table_end.next_multiple_of(0x20),
        };

        let mut w = Writer::new(self.endian);
        w.bytes(&MAGIC);
        w.u16(0xfeff);
        w.u16(HEADER_SIZE as u16);
        w.u32(self.version);
        w.u32_usize(pos)?;
        w.u32_usize(HEADER_SIZE)?;
        w.u32_usize(table_len)?;
        w.u32_usize(data_offset)?;
        for (i, e) in entries.iter().enumerate() {
            let name = name_offsets[i];
            if name > 0xff_ffff {
                return Err(Error::invalid("name table is too large", w.pos()));
            }
            let (kind, a, b) = match e.kind {
                EntryKind::Dir { parent, end } => (1, parent, end),
                EntryKind::File(f) => (0, offsets[i], f.data.len()),
            };
            w.u32((kind << 24) | name as u32);
            w.u32_usize(a)?;
            w.u32_usize(b)?;
        }
        w.bytes(&names);
        for &(i, f) in &files {
            w.pad_to(offsets[i])?;
            w.bytes(&f.data);
        }
        Ok(w.into_inner())
    }

    /// Writes the archive, then compresses it if asked.
    pub fn write_container(&self, compression: Compression) -> Result<Vec<u8>> {
        compression.encode(self.write()?)
    }

    /// Adds a file, making any missing directories. Errors if the path is taken.
    pub fn add(&mut self, path: &str, data: Vec<u8>) -> Result<()> {
        let parts: Vec<&str> = split_path(path).collect();
        let Some((name, dirs)) = parts.split_last() else {
            return Err(Error::invalid("path has no file name", 0));
        };
        if self.file(path).is_some() {
            return Err(Error::invalid("a file with this path exists", 0));
        }
        let mut dir = home_mut(&mut self.root);
        for part in dirs {
            let index = match dir.children.iter().position(|c| is_named_dir(c, part)) {
                Some(index) => index,
                None => {
                    dir.children.push(Node::Dir(Dir {
                        name: (*part).into(),
                        children: Vec::new(),
                    }));
                    dir.children.len() - 1
                }
            };
            dir = match &mut dir.children[index] {
                Node::Dir(d) => d,
                Node::File(_) => return Err(Error::invalid("path goes through a file", 0)),
            };
        }
        dir.children.push(Node::File(File::new(*name, data)));
        Ok(())
    }

    /// Replaces the contents of a file, keeping its place in the data order.
    pub fn replace(&mut self, path: &str, data: Vec<u8>) -> Result<()> {
        let file = self
            .file_mut(path)
            .ok_or_else(|| Error::invalid("no file with this path", 0))?;
        file.data = data;
        Ok(())
    }

    /// Renames a file inside its directory.
    pub fn rename(&mut self, path: &str, new_name: &str) -> Result<()> {
        if new_name.is_empty() || new_name.contains(['/', '\\']) || is_dot(new_name) {
            return Err(Error::invalid("new name is not a plain file name", 0));
        }
        let mut target: Vec<&str> = split_path(path).collect();
        target.pop();
        target.push(new_name);
        if self.file(&target.join("/")).is_some() {
            return Err(Error::invalid("a file with the new name exists", 0));
        }
        let file = self
            .file_mut(path)
            .ok_or_else(|| Error::invalid("no file with this path", 0))?;
        file.name = new_name.into();
        Ok(())
    }

    /// Removes a file and returns it. Directories left empty are kept.
    pub fn remove(&mut self, path: &str) -> Result<File> {
        let missing = || Error::invalid("no file with this path", 0);
        let route = self.route(path).ok_or_else(missing)?;
        let (last, dirs) = route.split_last().ok_or_else(missing)?;
        let dir = parent_mut(&mut self.root, dirs).ok_or_else(missing)?;
        match dir.children.remove(*last) {
            Node::File(f) => Ok(f),
            Node::Dir(_) => Err(missing()),
        }
    }
}

impl Default for Darc {
    fn default() -> Self {
        Darc::new()
    }
}

struct Entry<'a> {
    name: &'a str,
    kind: EntryKind<'a>,
}

enum EntryKind<'a> {
    Dir { parent: usize, end: usize },
    File(&'a File),
}

fn flatten<'a>(dir: &'a Dir, index: usize, out: &mut Vec<Entry<'a>>) {
    for child in &dir.children {
        match child {
            Node::Dir(d) => {
                let at = out.len();
                out.push(Entry {
                    name: &d.name,
                    kind: EntryKind::Dir {
                        parent: index,
                        end: 0,
                    },
                });
                flatten(d, at, out);
                let len = out.len();
                if let EntryKind::Dir { end, .. } = &mut out[at].kind {
                    *end = len;
                }
            }
            Node::File(f) => out.push(Entry {
                name: &f.name,
                kind: EntryKind::File(f),
            }),
        }
    }
}

fn extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, e)| e)
}

fn data_align(name: &str) -> usize {
    let ext = extension(name);
    if ext.eq_ignore_ascii_case("bclim") {
        0x80
    } else {
        0x20
    }
}

// Records the alignment of each file type, and where the header said the data starts.
fn keep_layout(root: &mut Dir, table_end: usize, data_offset: usize) {
    let mut aligns = BTreeMap::new();
    let mut first = u64::MAX;
    visit_files(root, &mut |f| {
        if !f.data.is_empty() {
            let align = 1 << f.order.trailing_zeros().min(MAX_ALIGN.trailing_zeros());
            let kept = aligns
                .entry(extension(&f.name).to_ascii_lowercase())
                .or_insert(align);
            *kept = align.min(*kept);
            first = first.min(f.order);
        }
    });
    let early_align = [0x20, 4].into_iter().find(|&align| {
        (data_offset as u64) < first && data_offset == table_end.next_multiple_of(align)
    });
    visit_files(root, &mut |f| {
        f.align = aligns
            .get(&extension(&f.name).to_ascii_lowercase())
            .copied();
        f.early_align = early_align;
    });
}

fn visit_files(dir: &mut Dir, visit: &mut impl FnMut(&mut File)) {
    for child in &mut dir.children {
        match child {
            Node::Dir(d) => visit_files(d, visit),
            Node::File(f) => visit(f),
        }
    }
}

fn is_named_dir(node: &Node, name: &str) -> bool {
    matches!(node, Node::Dir(d) if d.name == name)
}

// The directory that top-level paths live in: the root's `.` directory when it has one.
fn home_mut(root: &mut Dir) -> &mut Dir {
    let Some(index) = root
        .children
        .iter()
        .position(|c| matches!(c, Node::Dir(d) if is_dot(&d.name)))
    else {
        return root;
    };
    match &mut root.children[index] {
        Node::Dir(d) => home_mut(d),
        Node::File(_) => unreachable!(),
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
    let units = raw.as_chunks::<2>().0.iter().map(|u| match endian {
        Endian::Little => u16::from_le_bytes([u[0], u[1]]),
        Endian::Big => u16::from_be_bytes([u[0], u[1]]),
    });
    char::decode_utf16(units)
        .collect::<core::result::Result<String, _>>()
        .map_err(|_| names.invalid_at(offset, "name is not valid UTF-16"))
}

// Finds the first file that `parts` names, looking through `.` directories and trying every match.
fn find_route(dir: &Dir, parts: &[&str], route: &mut Vec<usize>) -> bool {
    let Some((first, rest)) = parts.split_first() else {
        return false;
    };
    for (i, child) in dir.children.iter().enumerate() {
        route.push(i);
        let found = match child {
            Node::Dir(d) if is_dot(&d.name) => find_route(d, parts, route),
            Node::Dir(d) => !rest.is_empty() && d.name == *first && find_route(d, rest, route),
            Node::File(f) => split_path(&f.name).eq(parts.iter().copied()),
        };
        if found {
            return true;
        }
        route.pop();
    }
    false
}

fn parent_mut<'a>(root: &'a mut Dir, dirs: &[usize]) -> Option<&'a mut Dir> {
    let mut dir = root;
    for &i in dirs {
        dir = match dir.children.get_mut(i)? {
            Node::Dir(d) => d,
            Node::File(_) => return None,
        };
    }
    Some(dir)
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
    fn plain_darc_ending_in_blz() {
        let packed = blz::encode(&[0; 256]).unwrap();
        let mut darc = Darc::new();
        darc.add("last.blz", packed).unwrap();
        let raw = darc.write().unwrap();
        assert!(is_darc(&raw));
        assert_eq!(Compression::detect(&raw), Compression::None);
    }

    #[test]
    fn blz_with_a_darc_prefix() {
        let packed = b"darc\xff\xfe\x1c\x00\xf0abc\x10\xff\xff\xff\x11\0\0\x0b\x04\0\0\0";
        assert!(!is_darc(packed));
        assert_eq!(Compression::detect(packed), Compression::Blz);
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
    fn writes_lz10_container() {
        let darc = Darc::read(&sample()).unwrap();
        let lz = darc.write_container(Compression::Lz10).unwrap();
        assert_eq!(lz[0], lz10::MAGIC);
        assert_eq!(
            Darc::read_container(&lz).unwrap(),
            (darc, Compression::Lz10)
        );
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
    fn writes_the_same_bytes() {
        let raw = sample();
        let darc = Darc::read(&raw).unwrap();
        assert_eq!(darc.write().unwrap(), raw);
        let lz = darc.write_container(Compression::Lz11).unwrap();
        assert_eq!(
            Darc::read_container(&lz).unwrap(),
            (darc, Compression::Lz11)
        );
    }

    #[test]
    fn big_endian_round_trip() {
        let mut darc = Darc::read(&sample()).unwrap();
        darc.endian = Endian::Big;
        let bytes = darc.write().unwrap();
        assert_eq!(&bytes[4..6], [0xfe, 0xff]);
        let back = Darc::read(&bytes).unwrap();
        assert_eq!(back.files().len(), 2);
        assert_eq!(back.write().unwrap(), bytes);
    }

    #[test]
    fn edits_round_trip() {
        let mut darc = Darc::read(&sample()).unwrap();
        darc.add("timg/t.bclim", vec![1; 5]).unwrap();
        darc.add("c.bin", vec![2; 3]).unwrap();
        assert!(darc.add("b.bin", vec![]).is_err());
        assert!(darc.add("", vec![]).is_err());
        darc.rename("blyt/a.bclyt", "z.bclyt").unwrap();
        assert!(darc.rename("b.bin", "c.bin").is_err());
        assert!(darc.rename("b.bin", "x/y").is_err());
        darc.replace("b.bin", b"new".to_vec()).unwrap();
        assert!(darc.replace("missing", vec![]).is_err());
        assert_eq!(darc.remove("c.bin").unwrap().data, [2; 3]);
        assert!(darc.remove("c.bin").is_err());

        let bytes = darc.write().unwrap();
        let back = Darc::read(&bytes).unwrap();
        let paths: Vec<_> = back.files().into_iter().map(|(p, _)| p).collect();
        assert_eq!(paths, ["blyt/z.bclyt", "b.bin", "timg/t.bclim"]);
        assert_eq!(back.file("b.bin").unwrap().data, b"new");
        // New files go inside the "." directory, after the old data, with textures on 0x80.
        let at = |name: &str| {
            let f = back.file(name).unwrap();
            bytes
                .windows(f.data.len())
                .position(|w| w == f.data)
                .unwrap()
        };
        assert_eq!(at("timg/t.bclim") % 0x80, 0);
        assert!(at("timg/t.bclim") > at("b.bin"));
        assert_eq!(back.write().unwrap(), bytes);
    }

    #[test]
    fn lookup_tries_every_matching_route() {
        let mut darc = Darc::new();
        darc.root.children.push(Node::Dir(Dir {
            name: "blyt".into(),
            children: Vec::new(),
        }));
        darc.root.children.push(Node::Dir(Dir {
            name: ".".into(),
            children: Vec::new(),
        }));
        // The new file goes in "./blyt", behind the empty "blyt" that comes first.
        darc.add("blyt/a.bin", vec![1]).unwrap();
        assert_eq!(darc.file("blyt/a.bin").unwrap().data, [1]);
        darc.file_mut("blyt/a.bin").unwrap().data.push(2);
        assert_eq!(darc.remove("blyt/a.bin").unwrap().data, [1, 2]);
        assert!(darc.file("blyt/a.bin").is_none());
    }

    #[test]
    fn empty_files_keep_their_place() {
        let mut darc = Darc::new();
        darc.add("b.bin", vec![1; 3]).unwrap();
        darc.add("a.bclim", Vec::new()).unwrap();
        darc.add("c.bin", Vec::new()).unwrap();
        let once = Darc::read(&darc.write().unwrap()).unwrap().write().unwrap();
        let twice = Darc::read(&once).unwrap().write().unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn a_set_alignment_replaces_the_default() {
        let mut darc = Darc::new();
        darc.add("a.bin", vec![1]).unwrap();
        darc.add("b.bin", vec![2; 4]).unwrap();
        darc.file_mut("b.bin").unwrap().align = Some(0x100);
        let bytes = darc.write().unwrap();
        let at = bytes.windows(4).position(|w| w == [2; 4]).unwrap();
        assert_eq!(at % 0x100, 0);
    }

    #[test]
    fn keeps_the_source_alignment() {
        let mut darc = Darc::new();
        for (name, align) in [("a.bclyt", 4), ("b.bclim", 0x100), ("c.BCLYT", 8)] {
            darc.add(name, vec![1; 3]).unwrap();
            darc.file_mut(name).unwrap().align = Some(align);
        }
        let bytes = darc.write().unwrap();
        let back = Darc::read(&bytes).unwrap();
        assert_eq!(back.write().unwrap(), bytes);
        let align = |name: &str| back.file(name).unwrap().align.unwrap();
        assert_eq!(align("a.bclyt"), align("c.BCLYT"));
        assert!(align("a.bclyt") < 0x20);
        assert!(align("b.bclim") >= 0x100);
    }

    #[test]
    fn rewrites_the_same_after_data_moves_before_an_early_offset() {
        let mut darc = Darc::new();
        darc.add("a.bin", vec![1; 3]).unwrap();
        darc.file_mut("a.bin").unwrap().align = Some(4);
        let mut bytes = darc.write().unwrap();
        let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let table_end = HEADER_SIZE + word(&bytes, 0x14) as usize;
        let early = table_end.next_multiple_of(0x20) as u32;
        // The file moves far past the table, further than its alignment explains.
        let entry = HEADER_SIZE + ENTRY_SIZE + 4;
        bytes.resize(0x104, 0);
        bytes.extend_from_slice(&[1; 3]);
        bytes[entry..entry + 4].copy_from_slice(&0x104u32.to_le_bytes());
        bytes[0x0c..0x10].copy_from_slice(&0x107u32.to_le_bytes());
        bytes[0x18..0x1c].copy_from_slice(&early.to_le_bytes());
        let once = Darc::read(&bytes).unwrap().write().unwrap();
        let twice = Darc::read(&once).unwrap().write().unwrap();
        assert_eq!(once, twice);
    }

    #[test]
    fn keeps_an_early_data_offset() {
        let mut darc = Darc::new();
        darc.add("a.bin", vec![1; 3]).unwrap();
        darc.file_mut("a.bin").unwrap().align = Some(0x100);
        let mut bytes = darc.write().unwrap();
        let table_len = u32::from_le_bytes(bytes[0x14..0x18].try_into().unwrap()) as usize;
        for align in [4, 0x20] {
            let early = (HEADER_SIZE + table_len).next_multiple_of(align) as u32;
            bytes[0x18..0x1c].copy_from_slice(&early.to_le_bytes());
            assert_eq!(Darc::read(&bytes).unwrap().write().unwrap(), bytes);
        }
    }

    #[test]
    fn empty_archive() {
        let bytes = Darc::new().write().unwrap();
        // Header, one root entry, one empty name; the data offset still points past the table.
        assert_eq!(bytes.len(), HEADER_SIZE + ENTRY_SIZE + 2);
        assert_eq!(&bytes[0x18..0x1c], 0x40u32.to_le_bytes());
        assert_eq!(Darc::read(&bytes).unwrap(), Darc::new());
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
