use anyhow::{Context, Result, bail, ensure};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const GAME: &str = "steamapps/common/Path of Exile 2/Bundles2";
const BUNDLE: &str = "Folders/metadata/ui.bundle.bin";
const BACKUP_SUFFIX: &str = ".poe2-font-original";
const PATCHED_SUFFIX: &str = ".poe2-font-patched";

fn steam_roots(home: &Path, xdg_data_home: Option<&Path>) -> Result<Vec<PathBuf>> {
    let mut roots = vec![
        home.join(".steam/steam"),
        home.join(".steam/root"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    if let Some(data_home) = xdg_data_home {
        ensure!(data_home.is_absolute(), "XDG_DATA_HOME must be absolute");
        roots.push(data_home.join("Steam"));
    }
    Ok(roots)
}

fn library_paths(contents: &str) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for (number, line) in contents.lines().enumerate() {
        let line = line.trim();
        let Some(value) = line.strip_prefix("\"path\"") else {
            continue;
        };
        let value = value.trim_start();
        let Some(value) = value.strip_prefix('"') else {
            bail!("invalid Steam library path on line {}", number + 1);
        };
        let mut path = String::new();
        let mut chars = value.chars();
        let mut closed = false;
        while let Some(ch) = chars.next() {
            match ch {
                '"' => {
                    closed = true;
                    break;
                }
                '\\' => match chars.next() {
                    Some('\\') => path.push('\\'),
                    Some('"') => path.push('"'),
                    _ => bail!("invalid Steam library path escape on line {}", number + 1),
                },
                _ => path.push(ch),
            }
        }
        ensure!(
            closed,
            "unterminated Steam library path on line {}",
            number + 1
        );
        let rest = chars.as_str().trim();
        ensure!(
            rest.is_empty() || rest.starts_with("//"),
            "unexpected Steam library path contents on line {}",
            number + 1
        );
        let path = PathBuf::from(path);
        ensure!(path.is_absolute(), "Steam library path must be absolute");
        paths.push(path);
    }
    Ok(paths)
}

fn discover(roots: &[PathBuf]) -> Result<PathBuf> {
    let mut libraries = roots.to_vec();
    for root in roots {
        let config = root.join("steamapps/libraryfolders.vdf");
        match fs::read_to_string(&config) {
            Ok(contents) => libraries.extend(library_paths(&contents).with_context(|| {
                format!("reading Steam library paths from {}", config.display())
            })?),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("reading {}", config.display()));
            }
        }
    }
    let mut installations = Vec::new();
    for library in libraries {
        let dir = library.join(GAME);
        if !dir
            .join(BUNDLE)
            .try_exists()
            .with_context(|| format!("checking {}", dir.display()))?
        {
            continue;
        }
        ensure!(
            dir.join("_.index.bin").try_exists()?,
            "game bundle index missing in {}",
            dir.display()
        );
        let canonical =
            fs::canonicalize(&dir).with_context(|| format!("resolving {}", dir.display()))?;
        if !installations.contains(&canonical) {
            installations.push(canonical);
        }
    }
    match installations.as_slice() {
        [dir] => Ok(dir.clone()),
        [] => bail!(
            "no Path of Exile 2 installation found in standard Steam locations or configured libraries"
        ),
        _ => {
            let paths = installations
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join("\n  ");
            bail!(
                "multiple installations found; use explicit-output mode to choose one:\n  {paths}"
            )
        }
    }
}

fn companion(bundle: &Path, suffix: &str) -> PathBuf {
    let mut name = bundle.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn create_or_verify(path: &Path, contents: &[u8]) -> Result<()> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            ensure!(
                fs::symlink_metadata(path)?.file_type().is_file(),
                "backup must be a regular file, not a symlink: {}",
                path.display()
            );
            ensure!(
                fs::read(path).with_context(|| format!("reading {}", path.display()))? == contents,
                "existing backup differs: {}; move the old backup pair to a safe location before retrying",
                path.display()
            );
            return Ok(());
        }
        Err(error) => return Err(error).with_context(|| format!("creating {}", path.display())),
    };
    if let Err(error) = file.write_all(contents).and_then(|_| file.sync_all()) {
        drop(file);
        fs::remove_file(path).with_context(|| format!("removing incomplete {}", path.display()))?;
        return Err(error).with_context(|| format!("writing {}", path.display()));
    }
    Ok(())
}

fn install(bundle: &Path, original: &[u8], patched: &[u8]) -> Result<()> {
    let metadata =
        fs::symlink_metadata(bundle).with_context(|| format!("checking {}", bundle.display()))?;
    ensure!(
        metadata.file_type().is_file(),
        "UI bundle must be a regular file, not a symlink"
    );
    let backup = companion(bundle, BACKUP_SUFFIX);
    let patched_backup = companion(bundle, PATCHED_SUFFIX);
    create_or_verify(&backup, original)?;
    create_or_verify(&patched_backup, patched)?;

    let temporary = companion(bundle, &format!(".poe2-font-tmp-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .with_context(|| format!("creating {}", temporary.display()))?;
    let result = (|| -> Result<()> {
        file.set_permissions(metadata.permissions())?;
        file.write_all(patched)?;
        file.sync_all()?;
        ensure!(
            fs::read(bundle)? == original,
            "UI bundle changed while preparing; not installing"
        );
        fs::rename(&temporary, bundle).context("installing patched UI bundle")?;
        Ok(())
    })();
    drop(file);
    if result.is_err() {
        fs::remove_file(&temporary)
            .with_context(|| format!("removing temporary file {}", temporary.display()))?;
    }
    result?;
    println!("Installed Kanit. Original backup: {}", backup.display());
    println!(
        "Patched copy for rollback verification: {}",
        patched_backup.display()
    );
    Ok(())
}

fn patch(dir: &Path) -> Result<()> {
    let bundle = dir.join(BUNDLE);
    let original = fs::read(&bundle).with_context(|| format!("reading {}", bundle.display()))?;
    let patched_backup = companion(&bundle, PATCHED_SUFFIX);
    if patched_backup.try_exists()? && fs::read(&patched_backup)? == original {
        let backup = companion(&bundle, BACKUP_SUFFIX);
        ensure!(
            fs::symlink_metadata(&patched_backup)?.file_type().is_file()
                && fs::symlink_metadata(&backup)
                    .with_context(|| format!("original backup missing: {}", backup.display()))?
                    .file_type()
                    .is_file(),
            "backup files must be regular files, not symlinks"
        );
        println!("Kanit is already installed; no changes made.");
        return Ok(());
    }
    let patched = match crate::prepare(dir) {
        Ok(patched) => patched,
        Err(error) if error.is::<crate::AppearsPatched>() => {
            eprintln!("{error}; no changes or backups were made.");
            return Ok(());
        }
        Err(error) => return Err(error),
    };
    ensure!(
        fs::read(&bundle)? == original,
        "UI bundle changed while preparing; not installing"
    );
    install(&bundle, &original, &patched)
}

pub fn run() -> Result<()> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    let xdg = std::env::var_os("XDG_DATA_HOME");
    let roots = steam_roots(Path::new(&home), xdg.as_deref().map(Path::new))?;
    let dir = discover(&roots)?;
    println!("Found game bundles: {}", dir.display());
    eprintln!(
        "Ensure the game is closed and Steam is not updating it; this is not checked automatically."
    );
    patch(&dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "poe2-font-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn game(library: &Path) -> PathBuf {
        let dir = library.join(GAME);
        fs::create_dir_all(dir.join("Folders/metadata")).unwrap();
        fs::write(dir.join(BUNDLE), b"original").unwrap();
        fs::write(dir.join("_.index.bin"), b"index").unwrap();
        dir
    }

    #[test]
    fn discovers_custom_library_and_rejects_multiple_installs() {
        let temp = TempDir::new();
        let root = temp.0.join("steam");
        let library = temp.0.join("other library");
        fs::create_dir_all(root.join("steamapps")).unwrap();
        let dir = game(&library);
        fs::write(
            root.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n \"path\" \"{}\"\n}}\n",
                library.display()
            ),
        )
        .unwrap();
        assert_eq!(
            discover(&[root.clone(), root.clone()]).unwrap(),
            fs::canonicalize(dir).unwrap()
        );
        game(&root);
        assert!(
            discover(&[root])
                .unwrap_err()
                .to_string()
                .contains("multiple installations")
        );
    }

    #[test]
    fn validates_library_path_escapes() {
        let paths = library_paths("\"path\" \"/a\\\\b\\\"c\" // comment\n").unwrap();
        assert_eq!(paths, [PathBuf::from("/a\\b\"c")]);
        assert!(library_paths("\"path\" \"/unterminated").is_err());
        assert!(library_paths("\"path\" \"relative\"").is_err());
        assert!(library_paths("\"path\" \"/bad\\n\"").is_err());
    }

    #[test]
    fn installs_with_backups_and_recognizes_repeated_run() {
        let temp = TempDir::new();
        let dir = game(&temp.0);
        let bundle = dir.join(BUNDLE);
        install(&bundle, b"original", b"patched").unwrap();
        assert_eq!(fs::read(&bundle).unwrap(), b"patched");
        assert_eq!(
            fs::read(companion(&bundle, BACKUP_SUFFIX)).unwrap(),
            b"original"
        );
        assert_eq!(
            fs::read(companion(&bundle, PATCHED_SUFFIX)).unwrap(),
            b"patched"
        );
        patch(&dir).unwrap();
        assert_eq!(fs::read(&bundle).unwrap(), b"patched");
    }

    #[test]
    fn refuses_conflicting_backups_or_changed_bundle() {
        let temp = TempDir::new();
        let dir = game(&temp.0);
        let bundle = dir.join(BUNDLE);
        let backup = companion(&bundle, BACKUP_SUFFIX);
        fs::write(&backup, b"older version").unwrap();
        assert!(install(&bundle, b"original", b"patched").is_err());
        assert_eq!(fs::read(&bundle).unwrap(), b"original");
        assert_eq!(fs::read(&backup).unwrap(), b"older version");

        fs::remove_file(&backup).unwrap();
        assert!(install(&bundle, b"different original", b"patched").is_err());
        assert_eq!(fs::read(&bundle).unwrap(), b"original");
        assert!(!companion(&bundle, &format!(".poe2-font-tmp-{}", std::process::id())).exists());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_bundle_and_backups() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new();
        let dir = game(&temp.0);
        let bundle = dir.join(BUNDLE);
        let backup = companion(&bundle, BACKUP_SUFFIX);
        symlink(&bundle, &backup).unwrap();
        assert!(install(&bundle, b"original", b"patched").is_err());
        fs::remove_file(&backup).unwrap();
        let real = dir.join("real-bundle");
        fs::rename(&bundle, &real).unwrap();
        symlink(&real, &bundle).unwrap();
        assert!(install(&bundle, b"original", b"patched").is_err());
        assert_eq!(fs::read(real).unwrap(), b"original");
    }
}
