use std::fs::File;
use std::io::{self, Cursor};
use std::path::Path;
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

pub fn compress_path(src_path: &Path) -> io::Result<Vec<u8>> {
    if !src_path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Source path not found",
        ));
    }

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o755);

    if src_path.is_file() {
        // Single file mode: store as special marker
        zip.start_file("__SYNC_SINGLE_FILE__", options)?;
        let mut f = File::open(src_path)?;
        io::copy(&mut f, &mut zip)?;
    } else {
        // Folder mode (existing logic)
        for entry in WalkDir::new(src_path).sort_by_file_name().min_depth(1) {
            let entry = entry?;
            let path = entry.path();
            let name = path.strip_prefix(src_path).map_err(io::Error::other)?;

            if entry.file_type().is_file() {
                zip.start_file_from_path(name, options)?;
                let mut f = File::open(path)?;
                io::copy(&mut f, &mut zip)?;
            } else if entry.file_type().is_dir() {
                zip.add_directory_from_path(name, options)?;
            }
        }
    }

    Ok(zip.finish()?.into_inner())
}
