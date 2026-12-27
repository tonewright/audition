use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

/// Hosts can supply immutable editor snapshots, archive entries or virtual files.
/// Requests use normalized slash-separated paths relative to a single mod.
/// Missing files must return NotFound. Refuse paths outside the mod.
pub trait Files {
    fn text(&self, path: &str) -> io::Result<String>;
    fn size(&self, path: &str) -> io::Result<u64>;
}

pub(crate) struct Disk(pub PathBuf);

impl Disk {
    pub fn new(root: &Path) -> io::Result<Self> {
        let dir = root.canonicalize()?;
        if !dir.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Self(dir))
    }

    fn file(&self, path: &str) -> io::Result<(PathBuf, u64)> {
        let mut current = self.0.clone();
        let mut len = 0;
        for part in path.split('/') {
            current.push(part);
            let meta = fs::symlink_metadata(&current)?;
            #[cfg(windows)]
            let link = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
            #[cfg(not(windows))]
            let link = meta.is_symlink();
            if link {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "links inside a mod are unsupported",
                ));
            }
            if !meta.is_dir() && !meta.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "expected a regular file",
                ));
            }
            len = meta.len();
        }
        if !current.is_file() {
            return Err(io::ErrorKind::IsADirectory.into());
        }
        Ok((current, len))
    }
}

pub(crate) const MAX_TEXT: usize = 16 * 1024 * 1024;
impl Files for Disk {
    fn text(&self, path: &str) -> io::Result<String> {
        let (file, _) = self.file(path)?;
        let mut text = String::new();
        fs::File::open(file)?
            .take((MAX_TEXT + 1) as u64)
            .read_to_string(&mut text)?;
        if text.len() > MAX_TEXT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "text exceeds 16 MiB",
            ));
        }
        Ok(text)
    }
    fn size(&self, path: &str) -> io::Result<u64> {
        self.file(path).map(|(_, size)| size)
    }
}

/// Resolve references lexically before any host lookup. A texture can use
/// ../ inside the mod, but a model is always named from the mod root.
pub(crate) fn resolve(base: &str, name: &str) -> Option<String> {
    if name.is_empty()
        || name.starts_with(['/', '\\'])
        || base.starts_with(['/', '\\'])
        || name.ends_with(['/', '\\'])
    {
        return None;
    }
    let joined = if base.is_empty() {
        name.to_owned()
    } else {
        format!("{base}/{name}")
    };
    contained::inside(&joined).ok()
}
