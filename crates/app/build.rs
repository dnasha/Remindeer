//! Writes a .res with the deer icon and the manifest, so no resource compiler is needed.

#[allow(dead_code)]
#[path = "src/deer.rs"]
mod deer;

use std::{env, fs, path::PathBuf};

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_MANIFEST: u16 = 24;

fn resource(out: &mut Vec<u8>, kind: u16, name: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32_u32.to_le_bytes());
    for value in [0xFFFF, kind, 0xFFFF, name] {
        out.extend(value.to_le_bytes());
    }
    out.extend(0_u32.to_le_bytes()); // data version
    out.extend(0x1030_u16.to_le_bytes()); // memory flags
    out.extend(0x0409_u16.to_le_bytes()); // language
    out.extend([0; 8]); // version, characteristics
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn icon_image(size: usize) -> Vec<u8> {
    let pixels = deer::render(size, deer::Mood::Calm, false);
    let mut out = Vec::new();
    out.extend(40_u32.to_le_bytes());
    out.extend((size as i32).to_le_bytes());
    out.extend((size as i32 * 2).to_le_bytes()); // includes the mask
    out.extend(1_u16.to_le_bytes());
    out.extend(32_u16.to_le_bytes());
    out.extend([0; 24]);
    for row in pixels.chunks(size * 4).rev() {
        out.extend(row);
    }
    out.resize(out.len() + size.div_ceil(32) * 4 * size, 0);
    out
}

fn main() {
    println!("cargo:rerun-if-changed=src/deer.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }

    // A .res file starts with an empty entry.
    let mut res = Vec::new();
    res.extend(0_u32.to_le_bytes());
    res.extend(32_u32.to_le_bytes());
    for value in [0xFFFF_u16, 0, 0xFFFF, 0] {
        res.extend(value.to_le_bytes());
    }
    res.extend([0; 16]);

    let sizes = [16, 24, 32, 48];
    let mut group: Vec<u8> = [0_u16, 1, sizes.len() as u16].iter().flat_map(|v| v.to_le_bytes()).collect();
    for (i, size) in sizes.into_iter().enumerate() {
        let image = icon_image(size);
        let id = i as u16 + 1;
        group.extend([size as u8, size as u8, 0, 0]);
        group.extend(1_u16.to_le_bytes());
        group.extend(32_u16.to_le_bytes());
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        resource(&mut res, RT_ICON, id, &image);
    }
    resource(&mut res, RT_GROUP_ICON, 1, &group);
    resource(&mut res, RT_MANIFEST, 1, &fs::read("app.manifest").expect("app.manifest is missing"));

    let path = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is not set")).join("remindeer.res");
    fs::write(&path, res).expect("can't write resources");
    println!("cargo:rustc-link-arg-bins={}", path.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
}
