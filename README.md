# Kernel Fishing

Small Rust `no_std` kernel helper library that builds as a Windows static library (`.lib`) and is intended to be called from a C/C++ kernel driver.

This project is meant for driver development workflows where you need low-level module introspection and lightweight signature matching without 
pulling in a full framework. Typical use cases include:

- Resolving loaded module image bases at runtime (for example `ntoskrnl.exe` or other loaded drivers).
- Locating unexported/internal routines by byte pattern when no stable export exists.
- Building compatibility layers that need to adapt to kernel version differences.
- Rapid prototyping and reverse-engineering helpers in VM/lab environments.
- Keeping existing C driver code while moving targeted logic into Rust via a simple FFI boundary.

The crate currently exports two FFI routines:

- `get_module_base_and_sz` - walk the loaded module list and resolve a module by name.
- `scan_module_for_byte_pattern` - signature scan a module image for a byte pattern.

Example usage and demo at bottom of readme. You can either compile from source as as `.lib` or download directly from the
releases page of this repo.

This project is tested on Windows 11 25H2 x64 only and is **not** guaranteed to be stable. User is responsible for testing.

![banner](/img/banner.png)

---

## What this project is

`kernel_fishing` is a Rust static library (`crate-type = ["staticlib"]`) for kernel-side utility tasks where your main driver is written in 
C/C++ or Rust, and this is used as a helper component.

Design goals:

- `no_std` only.
- FFI-friendly exported ABI (`extern "system"` + `#[unsafe(no_mangle)]`).
- Simple pointer-based C interop.

---

## How it works

### 1) Module resolve: `get_module_base_and_sz`

The function traverses `PsLoadedModuleList`, reads each entry's `BaseDllName`, and compares against your caller-provided 
UTF-16 module name via `RtlEqualUnicodeString` (case-insensitive).

If a match is found, the output struct is populated with:

- module image base
- module image size

If no match is found (or inputs are invalid), it returns `false` and leaves output values zeroed/default.

### 2) Pattern scan: `scan_module_for_byte_pattern`

The function linearly scans `[image_base, image_base + image_size)` for an exact byte sequence and returns a pointer to the first match.

If no match is found (or inputs are invalid), it returns null.

---

## Build

This project uses nightly Rust (see `rust-toolchain.toml`) and is configured to build with static CRT flags.

### Debug build

```powershell
cargo build
```

Output library:

- `target/debug/kernel_fishing.lib`

### Release build

```powershell
cargo build --release
```

Output library:

- `target/release/kernel_fishing.lib`

---

## Using the `.lib` from a C project

### 1) Add exported declarations to a C header

Create a header (for example `kernel_fishing.h`) and keep ABI-compatible types:

```c
#pragma once

typedef struct _ModuleImageBaseInfo {
	PVOID BaseAddress;
	size_t SizeOfImage;
} ModuleImageBaseInfo;

int get_module_base_and_sz(const WCHAR* needle, USHORT len, ModuleImageBaseInfo* img_base);
PVOID scan_module_for_byte_pattern(PVOID image_base, size_t image_sz, char* pattern, unsigned int len);
```

### 2) Add the Rust static library to linker inputs

In your driver project settings:

- Add the folder containing `kernel_fishing.lib` to **Additional Library Directories**.
- Add `kernel_fishing.lib` to **Additional Dependencies**.

Equivalent pragmas:

```c
#pragma comment(lib, "kernel_fishing.lib")
```

### 3) Basic call example

```c
#include "kernel_fishing.h"

void example_lookup(void)
{
    WCHAR* needle = L"ntoskrnl.exe";
    ModuleImageBaseInfo img_base;
    int result = get_module_base_and_sz(needle, (USHORT)wcslen(needle), &img_base);

    if (!result) {
        return;
    }

    char pat[] = { 0x48, 0x89, 0x5c, 0x24, 0x08,		//mov     qword ptr [rsp+8], rbx
        0x55,											// push    rbp
        0x56,											// push    rsi
        0x57,											// push    rdi
        0x41, 0x56,										// push    r14
        0x41, 0x57,										// push    r15
        0x48, 0x83, 0xec, 0x30,							// sub     rsp, 30h
        0x48, 0x83, 0x64, 0x24, 0x70, 0x00,				// and     qword ptr [rsp+70h], 0
        0x48, 0x8b, 0xf1,								// mov     rsi, rcx
        0x65, 0x48, 0x8b, 0x2c, 0x25, 0x88, 0x01, 0x00,
        0x00,											// mov     rbp, qword ptr gs:[188h]
        0xf6, 0x45, 0x03, 0x04 };

    PVOID addr = scan_module_for_byte_pattern(img_base.BaseAddress, img_base.SizeOfImage, pat, 38);

    DbgPrint("[i] Result of calling scan_module_for_byte_pattern: address: %p.\n", addr);
}
```

This code matches on this unexported kernel function:

![match](/img/example.png)

![result](/img/result.png)

---

## FFI safety contract (important)

Caller is responsible for passing valid pointers and lengths.

- `module_img_base` must be writable.
- `needle` must point to readable UTF-16 data of exactly `len` code units.
- `image_base..image_base+image_size` must be readable kernel memory.
- `pattern` must point to readable `len` bytes.

These APIs intentionally avoid high-level safety checks to remain low-level and FFI-compatible.

---

## Notes

- This is kernel-oriented code; misuse can hang or crash the system.
- Test carefully in VM environments first.
- Keep Rust/C type widths and calling conventions strictly aligned.
