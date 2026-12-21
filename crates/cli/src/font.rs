//! `font`: export glyph sheets as PNG and write a character list with widths.

use std::fs;
use std::path::Path;

use lytkit_convert::{bcfnt_to_pngs, format_char_list};

use crate::Input;

pub(crate) fn run(file: &Path, out: &Path) -> Result<(), String> {
    let loaded = Input::load(file)?;
    let export = bcfnt_to_pngs(&loaded.data).map_err(|e| format!("{}: {e}", file.display()))?;
    fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    for (i, png) in export.sheets.iter().enumerate() {
        let dest = out.join(format!("sheet_{i:02}.png"));
        fs::write(&dest, png).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    let list_path = out.join("chars.tsv");
    let table = format_char_list(&export.chars);
    fs::write(&list_path, table).map_err(|e| format!("{}: {e}", list_path.display()))?;
    println!(
        "wrote {} sheets and {} characters to {}",
        export.sheets.len(),
        export.chars.len(),
        out.display()
    );
    Ok(())
}
