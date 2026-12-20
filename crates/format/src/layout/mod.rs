//! Layout files (`CLYT`): screen settings, textures, fonts, materials, the pane tree and groups.

mod info;
mod material;
mod names;

pub use info::LayoutInfo;
pub use material::{
    AlphaCompare, BlendMode, Filter, Material, Materials, TevCombiner, TevStage, TexCoordGen,
    TexMap, TexSrt, Wrap,
};
pub use names::NameList;

use alloc::vec::Vec;

use crate::common::FileKind;
use crate::error::Result;
use crate::section::SectionFile;

/// A layout with every section kept as raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawLayout {
    /// The header and sections.
    pub file: SectionFile,
}

impl RawLayout {
    /// Reads a layout without looking inside its sections.
    pub fn read(data: &[u8]) -> Result<RawLayout> {
        Ok(RawLayout {
            file: SectionFile::read(data, FileKind::Layout)?,
        })
    }

    /// Writes the layout from its raw sections.
    pub fn write(&self) -> Result<Vec<u8>> {
        self.file.write()
    }
}
