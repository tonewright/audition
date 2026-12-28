use std::{
    cell::RefCell,
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// Hosts can supply immutable editor snapshots, archive entries or virtual files.
/// Requests use normalized slash-separated paths relative to a single mod.
/// Missing files must return NotFound. Refuse paths outside the mod.
pub trait Files {
    fn text(&self, path: &str) -> io::Result<String>;
    fn size(&self, path: &str) -> io::Result<u64>;

    /// Whether a compiled stage named by the export is usable without its source.
    /// Return None when the host cannot establish availability.
    fn compiled_shader(&self, _key: &str, _stage: &str) -> Option<bool> {
        None
    }

    /// Supply the complete vocabulary for this exact snapshot when the host
    /// resolved the game and object externally. An explicit matching target takes precedence.
    fn figures(&self) -> Option<crate::Figures> {
        None
    }

    /// Opt in to shared asset references. Return the mod's location relative to a trusted library.
    fn library_prefix(&self) -> Option<&str> {
        None
    }

    /// The input is normalized and library-relative. The host must enforce confinement.
    fn library_size(&self, _path: &str) -> io::Result<u64> {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

pub(crate) struct Disk {
    root: PathBuf,
    library: Option<(PathBuf, String)>,
    directories: RefCell<HashSet<PathBuf>>,
}

impl Disk {
    pub fn new(root: &Path) -> io::Result<Self> {
        let dir = root.canonicalize()?;
        if !dir.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Self {
            root: dir,
            library: None,
            directories: RefCell::default(),
        })
    }

    pub fn within(mut self, library: &Path) -> io::Result<Self> {
        let root = library.canonicalize()?;
        let relative = self.root.strip_prefix(&root).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "mod is outside the authorized library",
            )
        })?;
        let prefix = relative
            .to_str()
            .ok_or(io::ErrorKind::InvalidInput)?
            .replace(std::path::MAIN_SEPARATOR, "/");
        self.library = Some((root, prefix));
        Ok(self)
    }

    fn file(&self, root: &Path, path: &str) -> io::Result<(PathBuf, u64)> {
        let mut current = root.to_path_buf();
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            current.push(part);
            let last = parts.peek().is_none();
            if !last && self.directories.borrow().contains(&current) {
                continue;
            }

            let meta = fs::symlink_metadata(&current)?;
            #[cfg(windows)]
            let link = std::os::windows::fs::MetadataExt::file_attributes(&meta)
                & FILE_ATTRIBUTE_REPARSE_POINT
                != 0;
            #[cfg(not(windows))]
            let link = meta.is_symlink();
            if link {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "links inside a mod are unsupported",
                ));
            }
            if last {
                if !meta.is_file() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "expected a regular file",
                    ));
                }
                return Ok((current, meta.len()));
            }
            if !meta.is_dir() {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            self.directories.borrow_mut().insert(current.clone());
        }
        Err(io::ErrorKind::InvalidInput.into())
    }
}
pub(crate) const MAX_TEXT: usize = 16 * 1024 * 1024;
impl Files for Disk {
    fn library_prefix(&self) -> Option<&str> {
        self.library.as_ref().map(|(_, prefix)| prefix.as_str())
    }
    fn library_size(&self, path: &str) -> io::Result<u64> {
        let (root, _) = self
            .library
            .as_ref()
            .ok_or(io::ErrorKind::PermissionDenied)?;
        self.file(root, path).map(|(_, size)| size)
    }
    fn text(&self, path: &str) -> io::Result<String> {
        let (file, _) = self.file(&self.root, path)?;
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
        self.file(&self.root, path).map(|(_, size)| size)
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
