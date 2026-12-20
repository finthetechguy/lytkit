//! Layout files (`CLYT`): screen settings, textures, fonts, materials, the pane tree and groups.

mod group;
mod info;
mod material;
mod names;
mod pane;
mod user_data;

pub use group::{GROUP, GROUP_CHILDREN_END, GROUP_CHILDREN_START, Group, GroupNode};
pub use info::LayoutInfo;
pub use material::{
    AlphaCompare, BlendMode, Filter, Material, Materials, TevCombiner, TevStage, TexCoordGen,
    TexMap, TexSrt, Wrap,
};
pub use names::NameList;
pub use pane::{
    CHILDREN_END, CHILDREN_START, MAX_DEPTH, PANE_HEADER_SIZE, Pane, PaneKind, PaneNode, Picture,
    TextBox, Window, WindowContent, WindowFrame, is_pane,
};
pub use user_data::{UserData, UserDataEntry, UserDataValue};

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
