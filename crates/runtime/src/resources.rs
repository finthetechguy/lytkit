//! Finding files by name, and sharing the layouts, animations, textures and fonts parsed from them.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt;

use lytkit_archive::Darc;
use lytkit_format::{Animation, Font, Layout, Texture};

use crate::Error;

/// Finds the bytes of a file by name.
pub trait Accessor {
    /// The contents of the file called `name`, or `None` if there is none.
    fn find(&self, name: &str) -> Option<Arc<[u8]>>;
}

/// The files of a darc or SARC archive, found by path or by file name, ignoring ASCII case.
#[derive(Debug, Default, Clone)]
pub struct DarcAccessor {
    by_path: BTreeMap<String, Arc<[u8]>>,
    by_name: BTreeMap<String, Arc<[u8]>>,
}

impl DarcAccessor {
    /// Takes the files of an archive. The first file with a given name answers to that name.
    pub fn new(darc: &Darc) -> Self {
        let mut out = DarcAccessor::default();
        for (path, file) in darc.files() {
            let data: Arc<[u8]> = Arc::from(file.data.as_slice());
            let name = path.rsplit('/').next().unwrap_or(&path);
            out.by_name
                .entry(name.to_ascii_lowercase())
                .or_insert_with(|| data.clone());
            out.by_path.insert(path.to_ascii_lowercase(), data);
        }
        out
    }

    /// Reads a plain or compressed darc or SARC archive.
    pub fn read(data: &[u8]) -> Result<Self, Error> {
        let darc = lytkit_archive::Compression::detect(data)
            .decode(data)
            .and_then(|raw| lytkit_archive::read_files(&raw))
            .map_err(|error| Error::Parse {
                name: String::new(),
                error,
            })?;
        Ok(DarcAccessor::new(&darc))
    }
}

impl Accessor for DarcAccessor {
    fn find(&self, name: &str) -> Option<Arc<[u8]>> {
        let key = name.trim_start_matches("./").to_ascii_lowercase();
        self.by_path
            .get(&key)
            .or_else(|| self.by_name.get(&key))
            .cloned()
    }
}

/// Several accessors, asked in the order they were added.
#[derive(Default)]
pub struct MultiAccessor {
    list: Vec<Box<dyn Accessor>>,
}

impl MultiAccessor {
    /// An empty list.
    pub fn new() -> Self {
        MultiAccessor::default()
    }

    /// Adds an accessor after the ones already in the list.
    pub fn push(&mut self, accessor: impl Accessor + 'static) {
        self.list.push(Box::new(accessor));
    }
}

impl fmt::Debug for MultiAccessor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MultiAccessor")
            .field("len", &self.list.len())
            .finish()
    }
}

impl Accessor for MultiAccessor {
    fn find(&self, name: &str) -> Option<Arc<[u8]>> {
        self.list.iter().find_map(|a| a.find(name))
    }
}

/// Loose files in a folder, also looked for in its `blyt`, `timg`, `anim` and `font` folders.
#[cfg(feature = "std")]
#[derive(Debug)]
pub struct FolderAccessor {
    root: std::path::PathBuf,
    cache: RefCell<BTreeMap<String, Option<Arc<[u8]>>>>,
}

#[cfg(feature = "std")]
impl FolderAccessor {
    /// Folders below the root that are searched after it.
    pub const SUBFOLDERS: [&'static str; 4] = ["blyt", "timg", "anim", "font"];

    /// Finds files in `root`.
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        FolderAccessor {
            root: root.into(),
            cache: RefCell::default(),
        }
    }
}

#[cfg(feature = "std")]
impl Accessor for FolderAccessor {
    fn find(&self, name: &str) -> Option<Arc<[u8]>> {
        use std::path::{Component, Path};
        // Names come from files, so a name must not leave the folder.
        let rel = Path::new(name);
        if !rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return None;
        }
        if let Some(hit) = self.cache.borrow().get(name) {
            return hit.clone();
        }
        let found = core::iter::once("")
            .chain(Self::SUBFOLDERS)
            .find_map(|sub| std::fs::read(self.root.join(sub).join(rel)).ok())
            .map(Arc::from);
        self.cache
            .borrow_mut()
            .insert(name.to_string(), found.clone());
        found
    }
}

/// Parses files from an accessor once and shares them.
///
/// Names are matched ignoring ASCII case. Files that fail to parse are not kept, so a later call reports
/// the error again.
pub struct Resources {
    accessor: Box<dyn Accessor>,
    layouts: RefCell<BTreeMap<String, Arc<Layout>>>,
    animations: RefCell<BTreeMap<String, Arc<Animation>>>,
    textures: RefCell<BTreeMap<String, Arc<Texture>>>,
    fonts: RefCell<BTreeMap<String, Option<Arc<Font>>>>,
    registered: RefCell<BTreeMap<String, Arc<Font>>>,
    system_font: RefCell<Option<Arc<Font>>>,
}

impl fmt::Debug for Resources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Resources")
            .field("layouts", &self.layouts.borrow().keys())
            .field("animations", &self.animations.borrow().keys())
            .field("textures", &self.textures.borrow().keys())
            .field("fonts", &self.fonts.borrow().keys())
            .field("registered", &self.registered.borrow().keys())
            .finish()
    }
}

impl Resources {
    /// Shares the files `accessor` finds.
    pub fn new(accessor: impl Accessor + 'static) -> Self {
        Resources {
            accessor: Box::new(accessor),
            layouts: RefCell::default(),
            animations: RefCell::default(),
            textures: RefCell::default(),
            fonts: RefCell::default(),
            registered: RefCell::default(),
            system_font: RefCell::default(),
        }
    }

    /// The bytes of a file.
    pub fn find(&self, name: &str) -> Option<Arc<[u8]>> {
        self.accessor.find(name)
    }

    /// A parsed layout.
    pub fn layout(&self, name: &str) -> Result<Arc<Layout>, Error> {
        self.parsed(&self.layouts, name, Layout::read)
    }

    /// A parsed animation.
    pub fn animation(&self, name: &str) -> Result<Arc<Animation>, Error> {
        self.parsed(&self.animations, name, Animation::read)
    }

    /// A parsed texture.
    pub fn texture(&self, name: &str) -> Result<Arc<Texture>, Error> {
        self.parsed(&self.textures, name, Texture::read)
    }

    /// The font a layout names: a registered font, then a file the accessor finds, then the system font
    /// for names that start with `cbf_`.
    pub fn font(&self, name: &str) -> Option<Arc<Font>> {
        let key = name.to_ascii_lowercase();
        if let Some(font) = self.registered.borrow().get(&key) {
            return Some(font.clone());
        }
        let cached = self.fonts.borrow().get(&key).cloned();
        let found = match cached {
            Some(found) => found,
            None => {
                let found = self
                    .find(name)
                    .and_then(|data| Font::read(&data).ok())
                    .map(Arc::new);
                self.fonts.borrow_mut().insert(key.clone(), found.clone());
                found
            }
        };
        found.or_else(|| {
            key.starts_with("cbf_")
                .then(|| self.system_font.borrow().clone())
                .flatten()
        })
    }

    /// Makes `font` answer to `name`, before any file of that name.
    pub fn register_font(&self, name: &str, font: Arc<Font>) {
        self.registered
            .borrow_mut()
            .insert(name.to_ascii_lowercase(), font);
    }

    /// Sets the font used for `cbf_*` names that no file answers to. The host supplies it.
    pub fn set_system_font(&self, font: Option<Arc<Font>>) {
        *self.system_font.borrow_mut() = font;
    }

    /// Drops parsed files that nothing else holds.
    pub fn release_unused(&self) {
        fn unused<T>(map: &RefCell<BTreeMap<String, Arc<T>>>) {
            map.borrow_mut().retain(|_, v| Arc::strong_count(v) > 1);
        }
        unused(&self.layouts);
        unused(&self.animations);
        unused(&self.textures);
        self.fonts
            .borrow_mut()
            .retain(|_, v| v.as_ref().is_some_and(|f| Arc::strong_count(f) > 1));
    }

    fn parsed<T>(
        &self,
        cache: &RefCell<BTreeMap<String, Arc<T>>>,
        name: &str,
        read: fn(&[u8]) -> lytkit_format::Result<T>,
    ) -> Result<Arc<T>, Error> {
        let key = name.to_ascii_lowercase();
        if let Some(v) = cache.borrow().get(&key) {
            return Ok(v.clone());
        }
        let data = self
            .find(name)
            .ok_or_else(|| Error::NotFound(name.to_string()))?;
        let value = Arc::new(read(&data).map_err(|error| Error::Parse {
            name: name.to_string(),
            error,
        })?);
        cache.borrow_mut().insert(key, value.clone());
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_testkit::fixtures;

    fn fixture(name: &str) -> Vec<u8> {
        fixtures::all()
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, d)| d)
            .unwrap()
    }

    fn archive() -> DarcAccessor {
        DarcAccessor::read(&fixture("archive_LZ.bin")).unwrap()
    }

    #[test]
    fn sarc_lookup() {
        let mut s = lytkit_archive::Sarc::new(lytkit_archive::Endian::Little);
        s.add("blyt/a.bflyt", alloc::vec![42]).unwrap();
        let data = lytkit_archive::yaz0::encode(&s.write().unwrap()).unwrap();
        let files = DarcAccessor::read(&data).unwrap();
        assert_eq!(&*files.find("A.BFLYT").unwrap(), &[42]);
        assert!(files.find("blyt/a.bflyt").is_some());
    }

    #[test]
    fn darc_finds_by_path_and_name() {
        let darc = archive();
        let by_name = darc.find("layout.bclyt").unwrap();
        assert_eq!(&*by_name, fixture("layout.bclyt").as_slice());
        assert!(darc.find("blyt/layout.bclyt").is_some());
        assert!(darc.find("./BLYT/Layout.BCLYT").is_some());
        assert!(darc.find("missing.bclyt").is_none());
        let plain = DarcAccessor::read(&fixture("archive.arc")).unwrap();
        assert!(plain.find("texture_00.bclim").is_some());
        assert!(DarcAccessor::read(b"not an archive").is_err());
    }

    #[test]
    fn shares_parsed_files() {
        let res = Resources::new(archive());
        let a = res.layout("layout.bclyt").unwrap();
        let b = res.layout("LAYOUT.bclyt").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        let anim = res.animation("animation.bclan").unwrap();
        assert!(res.texture("texture_09.bclim").is_ok());
        assert!(matches!(res.layout("nope.bclyt"), Err(Error::NotFound(_))));
        assert!(matches!(
            res.layout("animation.bclan"),
            Err(Error::Parse { .. })
        ));
        drop(b);
        res.release_unused();
        let c = res.layout("layout.bclyt").unwrap();
        assert!(Arc::ptr_eq(&a, &c), "still held, so kept");
        drop((a, c, anim));
        res.release_unused();
        assert!(res.layouts.borrow().is_empty());
        assert!(res.animations.borrow().is_empty());
        assert!(res.textures.borrow().is_empty());
    }

    #[test]
    fn font_lookup_order() {
        let res = Resources::new(archive());
        let file = res.font("font.bcfnt").unwrap();
        assert!(Arc::ptr_eq(&file, &res.font("FONT.bcfnt").unwrap()));
        assert!(res.font("cbf_std.bcfnt").is_none());

        let system = Arc::new(fixtures::font());
        res.set_system_font(Some(system.clone()));
        assert!(Arc::ptr_eq(&res.font("cbf_std.bcfnt").unwrap(), &system));
        assert!(res.font("other.bcfnt").is_none(), "only cbf_ names");

        let registered = Arc::new(fixtures::font());
        res.register_font("font.bcfnt", registered.clone());
        assert!(Arc::ptr_eq(&res.font("font.bcfnt").unwrap(), &registered));
        assert!(!Arc::ptr_eq(&registered, &file));
    }

    #[test]
    fn multi_asks_in_order() {
        struct One(&'static str, &'static [u8]);
        impl Accessor for One {
            fn find(&self, name: &str) -> Option<Arc<[u8]>> {
                (name == self.0).then(|| Arc::from(self.1))
            }
        }
        let mut multi = MultiAccessor::new();
        multi.push(One("a", b"first"));
        multi.push(One("a", b"second"));
        multi.push(One("b", b"third"));
        assert_eq!(&*multi.find("a").unwrap(), b"first");
        assert_eq!(&*multi.find("b").unwrap(), b"third");
        assert!(multi.find("c").is_none());
    }

    #[cfg(feature = "std")]
    #[test]
    fn folder_searches_subfolders() {
        let dir = std::env::temp_dir().join(alloc::format!("lytkit-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("timg")).unwrap();
        std::fs::write(dir.join("top.bclyt"), b"top").unwrap();
        std::fs::write(dir.join("timg/a.bclim"), b"tex").unwrap();
        let folder = FolderAccessor::new(&dir);
        assert_eq!(&*folder.find("top.bclyt").unwrap(), b"top");
        assert_eq!(&*folder.find("a.bclim").unwrap(), b"tex");
        assert!(folder.find("missing.bclim").is_none());
        assert!(folder.find("../timg/a.bclim").is_none());
        assert!(folder.find("/etc/hostname").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
