//! Writes the program's resources (icon, manifest, version) as a .res file,
//! which the Microsoft linker takes as it is. No resource compiler is needed.
use std::{env, fs, path::Path};

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
fn align(v: &mut Vec<u8>) {
    v.resize(v.len().next_multiple_of(4), 0);
}
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for n in [kind, id] {
        out.extend([0xff, 0xff]);
        out.extend(n.to_le_bytes());
    }
    // Data version, memory flags, language (neutral), version, characteristics
    out.extend([0; 4]);
    out.extend(0x1030u16.to_le_bytes());
    out.extend([0; 10]);
    out.extend(data);
    align(out);
}
/// A block of the version resource: length, value length, type, key, value, children.
fn block(key: &str, value: &[u8], value_len: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend((value_len as u16).to_le_bytes());
    b.extend((text as u16).to_le_bytes());
    b.extend(wide(key));
    align(&mut b);
    b.extend(value);
    for c in children {
        align(&mut b);
        b.extend(c);
    }
    let n = (b.len() as u16).to_le_bytes();
    b[..2].copy_from_slice(&n);
    b
}
fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut out = vec![];
    resource(&mut out, 0, 0, &[]);
    // The empty entry that starts every file has different flags.
    out[24..32].fill(0);

    let ico = fs::read("assets/bifold.ico").unwrap();
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for i in 0..count as usize {
        let e = &ico[6 + i * 16..22 + i * 16];
        let at = |k: usize| u32::from_le_bytes(e[k..k + 4].try_into().unwrap()) as usize;
        resource(&mut out, 3, i as u16 + 1, &ico[at(12)..at(12) + at(8)]);
        group.extend(&e[..12]);
        group.extend((i as u16 + 1).to_le_bytes());
    }
    resource(&mut out, 14, 1, &group);
    resource(&mut out, 24, 1, include_bytes!("assets/manifest.xml"));

    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let n: Vec<u32> = version.split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let (high, low) = (n[0] << 16 | n[1], n[2] << 16);
    let fixed: Vec<u8> = [0xFEEF04BD, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, 1, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    let strings: Vec<_> = [
        ("CompanyName", "Eduardo Dias"), ("FileDescription", "Bifold"), ("FileVersion", &version), ("InternalName", "bifold"),
        ("LegalCopyright", "Open source under the Apache License 2.0"), ("OriginalFilename", "Bifold.exe"), ("ProductName", "Bifold"), ("ProductVersion", &version),
    ].map(|(k, v)| block(k, &wide(v), v.encode_utf16().count() + 1, true, &[])).into();
    let table = block("040904B0", &[], 0, true, &strings);
    let info = block("StringFileInfo", &[], 0, true, &[table]);
    let translation = block("Translation", &[0x09, 0x04, 0xB0, 0x04], 4, false, &[]);
    let var = block("VarFileInfo", &[], 0, true, &[translation]);
    resource(&mut out, 16, 1, &block("VS_VERSION_INFO", &fixed, fixed.len(), false, &[info, var]));

    let path = Path::new(&env::var("OUT_DIR").unwrap()).join("bifold.res");
    fs::write(&path, out).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
    // Other linkers add no manifest of their own.
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    } else {
        // Load libraries from System32 only, never from beside the program,
        // which may well be the Downloads folder.
        println!("cargo:rustc-link-arg-bins=-Wl,-Xlink=/dependentloadflag:0x800");
    }
}
