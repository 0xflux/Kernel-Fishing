#![no_std]

use core::{ffi::c_void, panic::PanicInfo, ptr::null_mut, slice::from_raw_parts};

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

unsafe extern "system" {
    fn RtlEqualUnicodeString(
        String1: *const UNICODE_STRING,
        String2: *const UNICODE_STRING,
        CaseInSensitive: u8,
    ) -> u8;
}

#[repr(C)]
#[derive(Default)]
pub struct ModuleImageBaseInfo {
    pub base_address: *const c_void,
    pub size_of_image: usize,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
#[allow(non_snake_case)]
pub struct LIST_ENTRY {
    pub Flink: *mut LIST_ENTRY,
    pub Blink: *mut LIST_ENTRY,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
#[allow(non_snake_case)]
pub struct UNICODE_STRING {
    pub Length: core::ffi::c_ushort,
    pub MaximumLength: core::ffi::c_ushort,
    pub Buffer: *mut u16,
}

unsafe extern "C" {
    static PsLoadedModuleList: LIST_ENTRY;
}

#[repr(C)]
#[allow(non_snake_case)]
struct LdrDataTableEntry {
    InLoadOrderLinks: LIST_ENTRY,           // 0x00
    InMemoryOrderLinks: LIST_ENTRY,         // 0x10
    InInitializationOrderLinks: LIST_ENTRY, // 0x20
    DllBase: *const c_void,                 // 0x30
    EntryPoint: *const c_void,              // 0x38
    SizeOfImage: u32,                       // 0x40
    _padding: u32,                          // 0x44
    FullDllName: UNICODE_STRING,            // 0x48
    BaseDllName: UNICODE_STRING,            // 0x58
}

/// Resolve a loaded kernel module by name and return its image base + image size.
///
/// This walks `PsLoadedModuleList` and compares each entry's `BaseDllName`
/// against the module name provided by the caller.
///
/// # Safety
/// This is an FFI entrypoint and trusts raw pointers from external code.
///
/// Caller must guarantee all of the following:
/// - `module_img_base` is non-null and points to writable memory for one
///   [`ModuleImageBaseInfo`].
/// - `needle` is non-null and points to a readable UTF-16 buffer with exactly
///   `len` code units (not bytes).
/// - `needle` does not include a trailing null terminator in `len`.
/// - The provided pointers remain valid for the entire duration of the call.
///
/// # Inputs
/// - `needle`: UTF-16 module name buffer (example: `"ntoskrnl.exe"`).
/// - `len`: Number of UTF-16 code units in `needle`.
/// - `module_img_base`: Output pointer of type [`ModuleImageBaseInfo`] that is always 
///    initialized before return.
///
/// # Outputs
/// - Returns `true` when a module name match is found (case-insensitive), and
///   writes the resolved base address and image size to `module_img_base`.
/// - Returns `false` when inputs are invalid, traversal fails, or no match is
///   found. In these cases `module_img_base` is left as default/zeroed values.
#[unsafe(no_mangle)]
pub extern "system" fn get_module_base_and_sz(
    needle: *const u16,
    len: u16,
    module_img_base: *mut ModuleImageBaseInfo,
) -> bool {
    if module_img_base.is_null() {
        return false;
    }

    unsafe { *module_img_base = ModuleImageBaseInfo::default() };

    if needle.is_null() || len == 0 {
        return false;
    }

    let needle_us = UNICODE_STRING {
        Length: len * 2,
        MaximumLength: len * 2,
        Buffer: needle as *mut u16,
    };

    let head = unsafe { &PsLoadedModuleList as *const LIST_ENTRY };

    let mut link = unsafe { (*head).Flink };
    if link.is_null() {
        return false;
    }

    // Deal with annoying bug, we never reach back at head.. so use some depth protection
    // to prevent infinate loop.
    const MAX_DEPTH: usize = 1000;
    let mut i = 0;

    while link != head as *mut LIST_ENTRY {
        unsafe {
            let entry: *mut LdrDataTableEntry = link as *mut LdrDataTableEntry;

            if RtlEqualUnicodeString(&(*entry).BaseDllName, &needle_us, 1) != 0 {
                (*module_img_base).base_address = (*entry).DllBase;
                (*module_img_base).size_of_image = (*entry).SizeOfImage as usize;
                return true;
            }

            link = (*entry).InLoadOrderLinks.Flink;
            if link.is_null() {
                break;
            }

            i += 1;
            if i > MAX_DEPTH {
                break;
            }
        }
    }

    false
}

/// Scan a module image for an exact byte pattern and return the first match.
///
/// Intended use is resolving internal/unexported routines by signature.
///
/// # Safety
/// This is an FFI entrypoint and performs raw memory reads.
///
/// Caller must guarantee all of the following:
/// - `image_base` is a valid readable address to a contiguous region of at
///   least `image_size` bytes.
/// - `pattern` is non-null and points to a readable buffer of `len` bytes.
/// - Both memory regions remain valid for the entire duration of the call.
/// - Reading every byte in `[image_base, image_base + image_size)` is legal in
///   the current kernel context.
///
/// # Inputs
/// - `image_base`: Start address of the module image to scan.
/// - `image_size`: Total number of bytes in the scan range.
/// - `pattern`: Pointer to the exact byte sequence to search for.
/// - `len`: Number of bytes in `pattern`.
///
/// # Outputs
/// - Returns a non-null address to the first matching byte sequence when found.
/// - Returns null when inputs are invalid, pattern is longer than `image_size`,
///   or no match exists in the scan range.
#[unsafe(no_mangle)]
extern "system" fn scan_module_for_byte_pattern(
    image_base: *const c_void,
    image_size: usize,
    pattern: *const u8,
    len: u32,
) -> *const c_void {
    if pattern.is_null() || len == 0 || image_size == 0 {
        return null_mut();
    }

    let pattern = unsafe { from_raw_parts(pattern, len as usize) };

    if image_base.is_null() || pattern.is_empty() || image_size < pattern.len() {
        return null_mut();
    }

    let image_base = image_base as *const u8;
    let mut cursor = image_base as *const u8;
    // Last valid start position for a `pattern.len()` read.
    let end_of_scan = unsafe { image_base.add(image_size - pattern.len()) };

    while cursor <= end_of_scan {
        unsafe {
            let bytes = from_raw_parts(cursor, pattern.len());

            if bytes == pattern {
                return cursor as *const _;
            }

            cursor = cursor.add(1);
        }
    }

    null_mut()
}
