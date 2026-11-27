//! Read the DLLs a Windows executable imports (normal and delay-loaded imports).
//!
//! Only the headers and the import tables are read, so even a large game `.exe`
//! is handled quickly. Used to tell which graphics API a game renders with.
//! Every read is bounds-checked: malformed files give an error, never a panic.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const IMPORT_DIR: usize = 1;
const DELAY_IMPORT_DIR: usize = 13;
const MAX_DESCRIPTORS: u64 = 4096;
const NAME_LIMIT: usize = 260;

/// Why a file could not be parsed as a PE executable.
#[derive(Debug, thiserror::Error)]
pub enum PeError {
    /// The file could not be read.
    #[error("cannot read the executable: {0}")]
    Io(#[from] io::Error),
    /// The file does not start with the `MZ` signature.
    #[error("not an MZ executable")]
    NotMz,
    /// The `PE\0\0` signature is missing at the header offset.
    #[error("no PE signature")]
    NoPeSignature,
    /// The optional header is neither PE32 nor PE32+.
    #[error("unknown optional header")]
    UnknownOptionalHeader,
    /// A header or table is cut short.
    #[error("truncated PE headers")]
    Truncated,
}

/// The graphics API an executable renders with, from its imports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GraphicsApi {
    /// Direct3D 12.
    Dx12,
    /// Direct3D 11.
    Dx11,
    /// Vulkan.
    Vulkan,
}

struct Section {
    virtual_size: u32,
    virtual_address: u32,
    raw_size: u32,
    raw_pointer: u32,
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, PeError> {
    let slice = bytes.get(offset..offset + 2).ok_or(PeError::Truncated)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, PeError> {
    let slice = bytes.get(offset..offset + 4).ok_or(PeError::Truncated)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Read up to `len` bytes at `offset` (fewer at the end of the file).
fn read_at(file: &mut File, offset: u64, len: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = Vec::new();
    file.take(len as u64).read_to_end(&mut buffer)?;
    Ok(buffer)
}

fn read_exact_at(file: &mut File, offset: u64, len: usize) -> Result<Vec<u8>, PeError> {
    let buffer = read_at(file, offset, len)?;
    if buffer.len() < len {
        return Err(PeError::Truncated);
    }
    Ok(buffer)
}

fn to_offset(layout: &[Section], rva: u32) -> Option<u64> {
    layout.iter().find_map(|s| {
        let span = u64::from(s.virtual_size.max(s.raw_size));
        let start = u64::from(s.virtual_address);
        let rva = u64::from(rva);
        (start <= rva && rva < start + span).then(|| u64::from(s.raw_pointer) + rva - start)
    })
}

fn read_name(file: &mut File, layout: &[Section], rva: u32) -> Option<String> {
    let offset = to_offset(layout, rva)?;
    let bytes = read_at(file, offset, NAME_LIMIT).ok()?;
    let end = bytes.iter().position(|&b| b == 0)?;
    Some(
        bytes[..end]
            .iter()
            .map(|&b| if b < 0x80 { char::from(b) } else { '\u{FFFD}' })
            .collect::<String>()
            .to_lowercase(),
    )
}

/// Lower-case names of the DLLs the executable imports, in table order
/// (normal imports first, then delay-load imports; no duplicates).
pub fn imported_dlls(path: &Path) -> Result<Vec<String>, PeError> {
    let mut file = File::open(path)?;
    let dos = read_at(&mut file, 0, 64)?;
    if dos.get(..2) != Some(b"MZ".as_slice()) {
        return Err(PeError::NotMz);
    }
    let pe_offset = u64::from(u32_at(&dos, 0x3C)?);
    let header = read_exact_at(&mut file, pe_offset, 24)?;
    if header[..4] != *b"PE\0\0" {
        return Err(PeError::NoPeSignature);
    }
    let section_count = usize::from(u16_at(&header, 6)?);
    let optional_size = usize::from(u16_at(&header, 20)?);
    let optional = read_exact_at(&mut file, pe_offset + 24, optional_size)?;
    let (dirs_at, count_at) = match u16_at(&optional, 0)? {
        0x20B => (112, 108),
        0x10B => (96, 92),
        _ => return Err(PeError::UnknownOptionalHeader),
    };
    let dir_count = u32_at(&optional, count_at)?.min(16) as usize;
    let mut directories = Vec::with_capacity(dir_count);
    for i in 0..dir_count {
        let at = dirs_at + 8 * i;
        directories.push((u32_at(&optional, at)?, u32_at(&optional, at + 4)?));
    }
    let table_at = pe_offset + 24 + optional_size as u64;
    let table = read_exact_at(&mut file, table_at, 40 * section_count)?;
    let mut layout = Vec::with_capacity(section_count);
    for i in 0..section_count {
        let base = 40 * i + 8;
        layout.push(Section {
            virtual_size: u32_at(&table, base)?,
            virtual_address: u32_at(&table, base + 4)?,
            raw_size: u32_at(&table, base + 8)?,
            raw_pointer: u32_at(&table, base + 12)?,
        });
    }

    let mut names: Vec<String> = Vec::new();
    for (index, size, name_field) in [(IMPORT_DIR, 20usize, 12usize), (DELAY_IMPORT_DIR, 32, 4)] {
        let Some(&(rva, length)) = directories.get(index) else {
            continue;
        };
        if rva == 0 || length == 0 {
            continue;
        }
        let Some(offset) = to_offset(&layout, rva) else {
            continue;
        };
        let wanted = u64::from(length).min(size as u64 * MAX_DESCRIPTORS) as usize;
        let blob = read_at(&mut file, offset, wanted)?;
        for entry in blob.chunks_exact(size) {
            if entry.iter().all(|&b| b == 0) {
                break;
            }
            let Ok(name_rva) = u32_at(entry, name_field) else {
                continue;
            };
            if let Some(name) = read_name(&mut file, &layout, name_rva)
                && !name.is_empty()
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
    }
    Ok(names)
}

/// The graphics API the imported DLL names point to.
///
/// A game that can render with D3D12 counts as DX12 even when it also links
/// D3D11 or Vulkan: OptiScaler and HelixSR both prefer that path.
pub fn graphics_api(dlls: &[String]) -> Option<GraphicsApi> {
    let has = |name: &str| dlls.iter().any(|d| d.eq_ignore_ascii_case(name));
    if has("d3d12.dll") {
        Some(GraphicsApi::Dx12)
    } else if has("d3d11.dll") {
        Some(GraphicsApi::Dx11)
    } else if has("vulkan-1.dll") {
        Some(GraphicsApi::Vulkan)
    } else {
        None
    }
}
