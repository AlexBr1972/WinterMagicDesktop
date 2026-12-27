//! Pack the icon, version information and notices into Windows .res records.
//! This avoids requiring an SDK or a separate resource compiler on the host.
use std::{env, fs, path::PathBuf};

fn record(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for word in [
        0xffff,
        kind,
        0xffff,
        id,
        0,
        0,
        if kind == 0 { 0 } else { 0x30 },
        0,
        0,
        0,
        0,
        0,
    ] {
        res.extend(word.to_le_bytes());
    }
    res.extend(data);
    res.resize(res.len().next_multiple_of(4), 0);
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

// Version resources use word counts for text, byte counts for binary values,
// and four-byte alignment before values and child blocks.
fn block(key: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![0, 0];
    let length = if text { value.len() / 2 } else { value.len() };
    bytes.extend(u16::try_from(length).unwrap().to_le_bytes());
    bytes.extend(u16::from(text).to_le_bytes());
    bytes.extend(wide(key));
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes.extend(value);
    for child in children {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend(child);
    }
    let size = u16::try_from(bytes.len()).unwrap();
    bytes[..2].copy_from_slice(&size.to_le_bytes());
    bytes
}

fn version_info() -> Vec<u8> {
    let [major, minor, patch] = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .map(|n| u32::from(n.parse::<u16>().unwrap()));
    let high = major << 16 | minor;
    let low = patch << 16;
    let fixed: Vec<u8> = [
        0xfeef04bd, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, 1, 0, 0, 0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let fields = [
        ("FileDescription", "Winter Magic Desktop"),
        ("ProductName", "Winter Magic Desktop"),
        ("FileVersion", env!("CARGO_PKG_VERSION")),
        ("ProductVersion", env!("CARGO_PKG_VERSION")),
        ("OriginalFilename", "WinterMagicDesktop.exe"),
        ("LegalCopyright", "Copyright © 2026 AlexBr1972"),
    ]
    .map(|(key, value)| block(key, true, &wide(value), &[]));
    let table = block("040904B0", true, &[], &fields);
    let translation = block("Translation", false, &[0x09, 0x04, 0xb0, 0x04], &[]);
    block(
        "VS_VERSION_INFO",
        false,
        &fixed,
        &[
            block("StringFileInfo", true, &[], &[table]),
            block("VarFileInfo", true, &[], &[translation]),
        ],
    )
}

fn main() {
    println!("cargo:rerun-if-changed=assets/WinterMagicDesktop.ico");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let ico = include_bytes!("assets/WinterMagicDesktop.ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    let mut res = Vec::new();
    record(&mut res, 0, 0, &[]);
    for id in 1..=count {
        let entry = &ico[6 + (id as usize - 1) * 16..];
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        record(&mut res, 3, id, &ico[offset..offset + len]); // RT_ICON
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    record(&mut res, 14, 1, &group); // RT_GROUP_ICON
    record(&mut res, 16, 1, &version_info()); // RT_VERSION
    record(&mut res, 10, 1, include_bytes!("LICENSE.txt")); // RT_RCDATA
    record(&mut res, 10, 2, include_bytes!("THIRD-PARTY-NOTICES.txt"));
    println!("cargo:rerun-if-changed=LICENSE.txt");
    println!("cargo:rerun-if-changed=THIRD-PARTY-NOTICES.txt");
    let file = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("winter.res");
    fs::write(&file, res).unwrap();
    println!(
        "cargo:rustc-link-arg-bin=WinterMagicDesktop={}",
        file.display()
    );
}
