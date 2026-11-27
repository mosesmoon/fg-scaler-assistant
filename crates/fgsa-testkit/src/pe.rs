//! A minimal valid PE32+ executable writer.

const SECTION_VA: u32 = 0x1000;
const SECTION_RAW: usize = 0x200;

/// A minimal PE32+ (x86-64) executable whose import table names `imports` and whose
/// delay-import table names `delay_imports`; `size_padding` zero bytes are appended so the file
/// looks like a real, large executable.
///
/// Layout: DOS header (`MZ`, `e_lfanew` = 0x40), `PE\0\0`, COFF header, a 240-byte optional
/// header with data directories 1 (import) and 13 (delay import), one `.idata` section at file
/// offset 0x200 holding the descriptor tables followed by the NUL-terminated names.
pub fn pe_exe(imports: &[&str], delay_imports: &[&str], size_padding: usize) -> Vec<u8> {
    let import_size = 20 * (imports.len() + 1);
    let delay_size = 32 * (delay_imports.len() + 1);
    let names_base = SECTION_VA + (import_size + delay_size) as u32;

    let mut names = Vec::new();
    let mut import_rvas = Vec::new();
    for name in imports {
        import_rvas.push(names_base + names.len() as u32);
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }
    let mut delay_rvas = Vec::new();
    for name in delay_imports {
        delay_rvas.push(names_base + names.len() as u32);
        names.extend_from_slice(name.as_bytes());
        names.push(0);
    }

    let mut section = Vec::new();
    for rva in &import_rvas {
        // OriginalFirstThunk, TimeDateStamp, ForwarderChain, Name, FirstThunk
        for field in [0, 0, 0, *rva, 0] {
            section.extend_from_slice(&u32::to_le_bytes(field));
        }
    }
    section.extend_from_slice(&[0; 20]);
    for rva in &delay_rvas {
        // Attributes (1 = RVAs), DllNameRVA, ModuleHandleRVA, IATRVA, INTRVA, BoundIATRVA,
        // UnloadIATRVA, TimeStamp
        for field in [1, *rva, 0, 0, 0, 0, 0, 0] {
            section.extend_from_slice(&u32::to_le_bytes(field));
        }
    }
    section.extend_from_slice(&[0; 32]);
    section.extend_from_slice(&names);
    let raw_size = section.len().div_ceil(0x200).max(1) * 0x200;
    section.resize(raw_size, 0);

    let mut optional = vec![0u8; 240];
    optional[0..2].copy_from_slice(&0x20Bu16.to_le_bytes());
    optional[108..112].copy_from_slice(&16u32.to_le_bytes());
    // Data directory 1: import table; 13: delay import table.
    optional[120..124].copy_from_slice(&SECTION_VA.to_le_bytes());
    optional[124..128].copy_from_slice(&(import_size as u32).to_le_bytes());
    let delay_va = SECTION_VA + import_size as u32;
    optional[216..220].copy_from_slice(&delay_va.to_le_bytes());
    optional[220..224].copy_from_slice(&(delay_size as u32).to_le_bytes());

    let mut pe = b"PE\0\0".to_vec();
    // Machine, NumberOfSections, TimeDateStamp, PointerToSymbolTable, NumberOfSymbols,
    // SizeOfOptionalHeader, Characteristics
    pe.extend_from_slice(&0x8664u16.to_le_bytes());
    pe.extend_from_slice(&1u16.to_le_bytes());
    pe.extend_from_slice(&[0; 12]);
    pe.extend_from_slice(&(optional.len() as u16).to_le_bytes());
    pe.extend_from_slice(&0x22u16.to_le_bytes());
    pe.extend_from_slice(&optional);
    // Section header
    pe.extend_from_slice(b".idata\0\0");
    pe.extend_from_slice(&(raw_size as u32).to_le_bytes());
    pe.extend_from_slice(&SECTION_VA.to_le_bytes());
    pe.extend_from_slice(&(raw_size as u32).to_le_bytes());
    pe.extend_from_slice(&(SECTION_RAW as u32).to_le_bytes());
    pe.extend_from_slice(&[0; 12]);
    pe.extend_from_slice(&0x4000_0040u32.to_le_bytes());

    let mut file = vec![0u8; 0x40];
    file[..2].copy_from_slice(b"MZ");
    file[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    file.extend_from_slice(&pe);
    file.resize(SECTION_RAW, 0);
    file.extend_from_slice(&section);
    file.resize(file.len() + size_padding, 0);
    file
}
