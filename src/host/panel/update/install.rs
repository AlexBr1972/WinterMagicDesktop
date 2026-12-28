use super::*;
use std::{
    fs,
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    ptr,
};
use windows::Win32::Storage::FileSystem::*;

fn verify_version(path: &Path, [major, minor, patch]: Version) -> Result<()> {
    let path = HSTRING::from(path.as_os_str());
    // SAFETY: GetFileVersionInfoW fills the sized allocation. The root block
    // returned by VerQueryValueW is borrowed only while this allocation lives.
    unsafe {
        let n = GetFileVersionInfoSizeW(&path, None);
        if n == 0 || n > 1024 * 1024 {
            return Err(invalid());
        }
        let mut data = vec![0u32; (n as usize).div_ceil(4)];
        GetFileVersionInfoW(&path, None, n, data.as_mut_ptr().cast())?;
        let mut root = ptr::null_mut();
        let mut len = 0;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut root, &mut len).as_bool()
            || root.is_null()
            || len as usize != size_of::<VS_FIXEDFILEINFO>()
        {
            return Err(invalid());
        }
        let info = root.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if info.dwSignature != 0xfeef04bd
            || info.dwFileVersionMS != (u32::from(major) << 16 | u32::from(minor))
            || info.dwFileVersionLS != u32::from(patch) << 16
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn move_new(src: &Path, dst: &Path) -> Result<()> {
    // SAFETY: Both strings live through this call. MoveFileW never overwrites
    // the destination. All paths are siblings, including the rollback path.
    unsafe {
        MoveFileW(
            &HSTRING::from(src.as_os_str()),
            &HSTRING::from(dst.as_os_str()),
        )
    }
}

fn swap(exe: &Path, staged: &Path, backup: &Path) -> Result<()> {
    move_new(exe, backup)?;
    if let Err(error) = move_new(staged, exe) {
        move_new(backup, exe)?;
        return Err(error);
    }
    Ok(())
}

pub(super) fn replace(exe: &Path, package: &Package) -> Result<()> {
    if !exe
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err(invalid());
    }
    let staged = exe.with_extension(format!("{}.tmp", std::process::id()));
    let backup = exe.with_extension(format!("{}.bak", env!("CARGO_PKG_VERSION")));
    let mut file = fs::File::create_new(&staged)?;
    let result = (|| {
        file.write_all(&package.data)?;
        file.sync_all()?;
        drop(file);
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
            .open(&staged)?;
        let mut data = Vec::with_capacity(package.data.len());
        (&file).take(MAX_BYTES as u64 + 1).read_to_end(&mut data)?;
        if digest(&data)? != package.sha {
            return Err(invalid());
        }
        verify_version(&staged, version(&package.tag).ok_or_else(invalid)?)?;
        swap(exe, &staged, &backup)
    })();
    if result.is_err() {
        let _ = fs::remove_file(staged);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replace_only_an_isolated_running_test_copy() -> Result<()> {
        // Run this same test in a private copy. Never rename Cargo's binary,
        // the published app or any paths supplied on the command line.
        let exe = env::current_exe()?;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        let name = "update-fixture.exe";
        if exe.file_name().unwrap() == name {
            assert_eq!(exe.parent().unwrap().parent(), Some(root.as_path()));
            assert!(
                exe.parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("update-test-")
            );
            let data = fs::read(&exe)?;
            let [a, b, c] = current();
            let package = Package::verify(
                format!("v{a}.{b}.{c}"),
                Asset {
                    sha: digest(&data)?,
                    size: data.len(),
                },
                data,
            )?;
            replace(&exe, &package)?;
            return Ok(());
        }
        let folder = root.join(format!("update-test-{}", std::process::id()));
        fs::create_dir(&folder)?;
        let copy = folder.join(name);
        fs::copy(&exe, &copy)?;
        let ini = folder.join("WinterMagicDesktop.ini");
        fs::write(&ini, b"Snow=37")?;
        let child = std::process::Command::new(&copy)
            .arg("replace_only_an_isolated_running_test_copy")
            .arg("--nocapture")
            .output()?;
        assert!(
            child.status.success(),
            "{} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        let backup = copy.with_extension(format!("{}.bak", env!("CARGO_PKG_VERSION")));
        assert_eq!(fs::metadata(backup)?.len(), fs::metadata(&copy)?.len());
        assert_eq!(fs::read(ini)?, b"Snow=37");
        fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn backup_and_rollback_never_overwrite_an_existing_file() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/замена {}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("current");
        let staged = dir.join("new");
        let backup = dir.join("previous");
        fs::write(&exe, b"old").unwrap();
        assert!(swap(&exe, &staged, &backup).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        fs::write(&staged, b"new").unwrap();
        swap(&exe, &staged, &backup).unwrap();
        assert!(swap(&exe, &staged, &backup).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        fs::remove_dir_all(dir).unwrap();
    }
}
