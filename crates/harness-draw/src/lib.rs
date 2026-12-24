//! Drawing helpers: takes the backend-neutral [`harness_core::drawing::Sheet`] IR
//! and writes vector previews (SVG). DXF/PDF/PNG output is produced by the
//! CADCraft backend in `harness-cadcraft`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub use harness_core::drawing::{self, Entity, Layer, Sheet, TableOptions, TextAnchor};
pub use harness_core::svg;

/// Render one sheet as a standalone SVG document (millimetre page size).
pub fn svg_for(sheet: &Sheet) -> String {
    svg::sheet_to_svg(sheet)
}

pub fn write_svg(sheet: &Sheet, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, svg_for(sheet))
}

/// Write every sheet as `<sheet name>.svg` in `out_dir`.
pub fn write_svg_files(sheets: &[Sheet], out_dir: &Path) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(out_dir)?;
    let mut paths = Vec::with_capacity(sheets.len());
    for sheet in sheets {
        let path = out_dir.join(format!("{}.svg", sheet.name));
        write_svg(sheet, &path)?;
        paths.push(path);
    }
    Ok(paths)
}
