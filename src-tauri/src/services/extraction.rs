use std::fs;
use std::io::{self, Cursor};
use std::path::Path;
use uuid::Uuid;
use walkdir::WalkDir;
use zip::ZipArchive;

const SINGLE_FILE: &str = "__SYNC_SINGLE_FILE__";

pub fn restore_zip(bytes: &[u8], target: &Path) -> io::Result<()> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    let single_file = archive.len() == 1 && archive.by_name(SINGLE_FILE).is_ok();
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if target.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid save path",
        ));
    }

    let had_original = match fs::symlink_metadata(target) {
        Ok(metadata) if single_file && metadata.is_file() => true,
        Ok(metadata) if !single_file && metadata.is_dir() && !metadata.file_type().is_symlink() => {
            true
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "The backup type does not match the configured save path",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };

    fs::create_dir_all(parent)?;
    let workspace = parent.join(format!(".sync-saves-restore-{}", Uuid::new_v4()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&workspace)?;
    }
    #[cfg(not(unix))]
    fs::create_dir(&workspace)?;
    let staged = workspace.join("staged");
    let original = workspace.join("original");

    let prepare = (|| {
        if single_file {
            let mut entry = archive.by_name(SINGLE_FILE)?;
            let mut output = fs::File::create(&staged)?;
            io::copy(&mut entry, &mut output)?;
            if had_original {
                fs::set_permissions(&staged, fs::metadata(target)?.permissions())?;
            }
            return Ok(());
        }

        fs::create_dir(&staged)?;
        if had_original {
            copy_save_directory(target, &staged)?;
        }
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index)?;
            let path = entry.enclosed_name().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Invalid path in backup")
            })?;
            if entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Backup contains a symbolic link",
                ));
            }

            let output = staged.join(path);
            if entry.is_dir() {
                fs::create_dir_all(output)?;
            } else {
                if let Some(parent) = output.parent() {
                    fs::create_dir_all(parent)?;
                }
                io::copy(&mut entry, &mut fs::File::create(output)?)?;
            }
        }
        if had_original {
            fs::set_permissions(&staged, fs::metadata(target)?.permissions())?;
        }
        Ok(())
    })();

    if let Err(error) = prepare {
        let _ = fs::remove_dir_all(&workspace);
        return Err(error);
    }

    if had_original {
        if let Err(error) = fs::rename(target, &original) {
            let _ = fs::remove_dir_all(&workspace);
            return Err(error);
        }
    }
    if let Err(error) = fs::rename(&staged, target) {
        if had_original {
            if let Err(rollback) = fs::rename(&original, target) {
                return Err(io::Error::new(
                    rollback.kind(),
                    format!(
                        "Restore failed ({error}); original save retained at {} ({rollback})",
                        original.display()
                    ),
                ));
            }
        }
        let _ = fs::remove_dir_all(&workspace);
        return Err(error);
    }

    if let Err(error) = fs::remove_dir_all(&workspace) {
        log::warn!(
            "Could not remove restore workspace {}: {error}",
            workspace.display()
        );
    }
    Ok(())
}

fn copy_save_directory(source: &Path, destination: &Path) -> io::Result<()> {
    for entry in WalkDir::new(source).min_depth(1) {
        let entry = entry?;
        let relative = entry
            .path()
            .strip_prefix(source)
            .map_err(io::Error::other)?;
        let output = destination.join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir(output)?;
        } else if entry.file_type().is_file() {
            fs::copy(entry.path(), output)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Unsupported save entry: {}", entry.path().display()),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use zip::{write::SimpleFileOptions, ZipWriter};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("sync-saves-test-{}", Uuid::new_v4()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;

        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, contents) in entries {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(contents).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn failed_extraction_leaves_the_entire_local_save_untouched() {
        let root = TestDirectory::new();
        let target = root.0.join("saves");
        fs::create_dir_all(target.join("blocked")).unwrap();
        fs::write(target.join("slot"), b"local").unwrap();
        let bytes = archive(&[("slot", b"cloud"), ("blocked", b"conflicting file")]);

        assert!(restore_zip(&bytes, &target).is_err());
        assert_eq!(fs::read(target.join("slot")).unwrap(), b"local");
        assert!(target.join("blocked").is_dir());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn restores_folder_and_keeps_local_files_missing_from_the_archive() {
        let root = TestDirectory::new();
        let target = root.0.join("saves");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("slot"), b"local").unwrap();
        fs::write(target.join("settings"), b"keep").unwrap();

        restore_zip(&archive(&[("slot", b"cloud")]), &target).unwrap();

        assert_eq!(fs::read(target.join("slot")).unwrap(), b"cloud");
        assert_eq!(fs::read(target.join("settings")).unwrap(), b"keep");
    }

    #[test]
    fn restores_a_legacy_single_file_archive() {
        let root = TestDirectory::new();
        let target = root.0.join("slot.dat");
        fs::write(&target, b"local").unwrap();

        restore_zip(&archive(&[(SINGLE_FILE, b"cloud")]), &target).unwrap();

        assert_eq!(fs::read(target).unwrap(), b"cloud");
    }
}
