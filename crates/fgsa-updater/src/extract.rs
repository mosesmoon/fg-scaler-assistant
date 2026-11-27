//! Archive extraction with path-traversal protection.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::manifest::ArchiveKind;

/// Environment variable naming a 7z-capable binary.
pub const SEVEN_ZIP_ENV: &str = "FGSA_7Z";

/// Errors from extraction.
#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    /// Local I/O failure.
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    /// Zip reading failure.
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    /// An entry would escape the extraction root.
    #[error("unsafe path in archive: {0}")]
    UnsafePath(String),
    /// An entry type that is not supported (e.g. hard links).
    #[error("unsupported archive entry: {0}")]
    Unsupported(String),
    /// No tool able to unpack 7z archives was found.
    #[error("no 7z-capable tool found")]
    NoSevenZip,
    /// The external tool failed; carries the tail of its output.
    #[error("external tool failed: {0}")]
    Tool(String),
    /// A requested member is not in the archive.
    #[error("member not found in archive: {0}")]
    MissingMember(String),
}

/// An external program able to unpack 7z archives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SevenZipTool {
    /// Program path.
    pub program: PathBuf,
    /// True for `bsdtar` (different argument style).
    pub bsdtar: bool,
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn which(name: &str, path_var: Option<&OsStr>) -> Option<PathBuf> {
    let path_var = path_var?;
    std::env::split_paths(path_var)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

/// Locate a 7z tool: `$FGSA_7Z` value, then `7zz`, `7zzs`, `7z`, `7za`, then `bsdtar`.
pub fn find_seven_zip(
    env_override: Option<&OsStr>,
    path_var: Option<&OsStr>,
) -> Option<SevenZipTool> {
    if let Some(bundled) = env_override.filter(|v| !v.is_empty()) {
        let program = PathBuf::from(bundled);
        if is_executable(&program) {
            return Some(SevenZipTool {
                program,
                bsdtar: false,
            });
        }
    }
    for name in ["7zz", "7zzs", "7z", "7za"] {
        if let Some(program) = which(name, path_var) {
            return Some(SevenZipTool {
                program,
                bsdtar: false,
            });
        }
    }
    which("bsdtar", path_var).map(|program| SevenZipTool {
        program,
        bsdtar: true,
    })
}

/// Normalise an archive entry name into a safe relative path.
fn safe_rel(name: &str) -> Result<PathBuf, ExtractError> {
    let mut out = PathBuf::new();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return Err(ExtractError::UnsafePath(name.to_string())),
        }
    }
    Ok(out)
}

/// Check that a symlink target stays inside the root (lexically).
fn check_link_target(rel: &Path, target: &str) -> Result<(), ExtractError> {
    let bad = || ExtractError::UnsafePath(format!("{} -> {target}", rel.display()));
    let mut depth = rel.parent().map_or(0, |p| p.components().count());
    for component in Path::new(target).components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => depth = depth.checked_sub(1).ok_or_else(bad)?,
            Component::CurDir => {}
            _ => return Err(bad()),
        }
    }
    Ok(())
}

/// Writes validated entries below a root.
struct Sink<'a> {
    root: &'a Path,
    members: BTreeSet<PathBuf>,
    links: BTreeSet<PathBuf>,
    seen: BTreeSet<PathBuf>,
}

impl<'a> Sink<'a> {
    fn new(root: &'a Path, members: &[String]) -> Result<Self, ExtractError> {
        let members = members
            .iter()
            .map(|m| safe_rel(m))
            .collect::<Result<_, _>>()?;
        fs::create_dir_all(root)?;
        Ok(Self {
            root,
            members,
            links: BTreeSet::new(),
            seen: BTreeSet::new(),
        })
    }

    /// Validate an entry name; `None` for the empty (root) entry.
    fn check(&self, name: &str) -> Result<Option<PathBuf>, ExtractError> {
        let rel = safe_rel(name)?;
        if rel.as_os_str().is_empty() {
            return Ok(None);
        }
        if rel.ancestors().any(|a| self.links.contains(a)) {
            return Err(ExtractError::UnsafePath(name.to_string()));
        }
        Ok(Some(rel))
    }

    fn wanted(&self, rel: &Path) -> bool {
        self.members.is_empty() || self.members.contains(rel)
    }

    fn prepare(&self, rel: &Path) -> io::Result<PathBuf> {
        let target = self.root.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        Ok(target)
    }

    fn dir(&mut self, name: &str) -> Result<(), ExtractError> {
        if let Some(rel) = self.check(name)?
            && self.members.is_empty()
        {
            fs::create_dir_all(self.root.join(rel))?;
        }
        Ok(())
    }

    fn file(
        &mut self,
        name: &str,
        reader: &mut dyn Read,
        mode: Option<u32>,
    ) -> Result<(), ExtractError> {
        let Some(rel) = self.check(name)? else {
            return Ok(());
        };
        if !self.wanted(&rel) {
            return Ok(());
        }
        let target = self.prepare(&rel)?;
        let mut out = fs::File::create(&target)?;
        io::copy(reader, &mut out)?;
        drop(out);
        if let Some(mode) = mode {
            fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o777))?;
        }
        self.seen.insert(rel);
        Ok(())
    }

    fn link(&mut self, name: &str, target: &str) -> Result<(), ExtractError> {
        let Some(rel) = self.check(name)? else {
            return Ok(());
        };
        check_link_target(&rel, target)?;
        if !self.wanted(&rel) {
            return Ok(());
        }
        let path = self.prepare(&rel)?;
        if path.symlink_metadata().is_ok() {
            fs::remove_file(&path)?;
        }
        symlink(target, &path)?;
        self.links.insert(rel.clone());
        self.seen.insert(rel);
        Ok(())
    }

    fn finish(self) -> Result<(), ExtractError> {
        match self.members.iter().find(|m| !self.seen.contains(*m)) {
            Some(missing) => Err(ExtractError::MissingMember(missing.display().to_string())),
            None => Ok(()),
        }
    }
}

fn extract_zip(archive: &Path, dest: &Path, members: &[String]) -> Result<(), ExtractError> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    let mut sink = Sink::new(dest, members)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.into_owned();
        let mode = entry.unix_mode();
        if entry.is_dir() {
            sink.dir(&name)?;
        } else if entry.is_symlink() {
            let mut target = String::new();
            entry.read_to_string(&mut target)?;
            sink.link(&name, &target)?;
        } else {
            sink.file(&name, &mut entry, mode)?;
        }
    }
    sink.finish()
}

fn extract_tar<R: Read>(reader: R, dest: &Path, members: &[String]) -> Result<(), ExtractError> {
    let mut tar = tar::Archive::new(reader);
    let mut sink = Sink::new(dest, members)?;
    for entry in tar.entries()? {
        let mut entry = entry?;
        let name = entry.path()?.to_string_lossy().into_owned();
        let mode = entry.header().mode().ok();
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            sink.dir(&name)?;
        } else if kind.is_symlink() {
            let target = entry
                .link_name()?
                .map(|t| t.to_string_lossy().into_owned())
                .unwrap_or_default();
            sink.link(&name, &target)?;
        } else if kind.is_hard_link() {
            return Err(ExtractError::Unsupported(name));
        } else if kind.is_file() {
            sink.file(&name, &mut entry, mode)?;
        }
    }
    sink.finish()
}

/// Extract a 7z archive with an external tool.
pub fn extract_7z(
    tool: &SevenZipTool,
    archive: &Path,
    dest: &Path,
    members: &[String],
) -> Result<(), ExtractError> {
    fs::create_dir_all(dest)?;
    let mut command = Command::new(&tool.program);
    if tool.bsdtar {
        command
            .arg("-x")
            .arg("-f")
            .arg(archive)
            .arg("-C")
            .arg(dest)
            .args(members);
    } else {
        let mut out = OsString::from("-o");
        out.push(dest);
        command
            .args(["x", "-y", "-bso0", "-bsp0"])
            .arg(out)
            .arg(archive)
            .args(members);
    }
    let output = command.output()?;
    if !output.status.success() {
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        let text = text.trim();
        let tail: String = text
            .chars()
            .rev()
            .take(400)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(ExtractError::Tool(if tail.is_empty() {
            format!("exit {}", output.status)
        } else {
            tail
        }));
    }
    Ok(())
}

/// Extract `archive` into `dest`, keeping only `members` (everything when empty).
///
/// For [`ArchiveKind::None`] the file is copied to `dest/<file_name>`.
pub fn extract(
    kind: ArchiveKind,
    archive: &Path,
    dest: &Path,
    members: &[String],
    file_name: &str,
) -> Result<(), ExtractError> {
    match kind {
        ArchiveKind::Zip => extract_zip(archive, dest, members),
        ArchiveKind::TarGz => extract_tar(
            flate2::read::GzDecoder::new(fs::File::open(archive)?),
            dest,
            members,
        ),
        ArchiveKind::TarXz => extract_tar(
            xz2::read::XzDecoder::new(fs::File::open(archive)?),
            dest,
            members,
        ),
        ArchiveKind::SevenZ => {
            let tool = find_seven_zip(
                std::env::var_os(SEVEN_ZIP_ENV).as_deref(),
                std::env::var_os("PATH").as_deref(),
            )
            .ok_or(ExtractError::NoSevenZip)?;
            extract_7z(&tool, archive, dest, members)?;
            for member in members {
                let rel = safe_rel(member)?;
                if !dest.join(rel).is_file() {
                    return Err(ExtractError::MissingMember(member.clone()));
                }
            }
            Ok(())
        }
        ArchiveKind::None => {
            let rel = safe_rel(file_name)?;
            if rel.as_os_str().is_empty() {
                return Err(ExtractError::UnsafePath(file_name.to_string()));
            }
            let target = dest.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(archive, target)?;
            Ok(())
        }
    }
}
