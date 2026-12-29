//! Puts the app icon into the programs, for Explorer, the Start menu and the
//! taskbar. Writes the resource file itself, so no resource compiler is needed.
#[path = "src/icon.rs"]
mod icon;

const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // A resource file starts with an empty entry.
    let mut file = entry(0, 0, &[]);
    let mut group = [0u16, 1, SIZES.len() as u16].map(u16::to_le_bytes).concat();
    for (i, size) in SIZES.into_iter().enumerate() {
        let id = i as u16 + 1;
        let image = if size == 256 { png(size) } else { bitmap(size) };
        // 256 does not fit the byte and is written as 0.
        group.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        file.extend(entry(3, id, &image));
    }
    file.extend(entry(14, 1, &group));
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&path, file).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}

fn entry(kind: u16, name: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for value in [0xffff, kind, 0xffff, name] {
        out.extend(value.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes());
    let (flags, language) = if kind == 0 { (0u16, 0u16) } else { (0x1010, 0x0409) };
    out.extend(flags.to_le_bytes());
    out.extend(language.to_le_bytes());
    out.extend([0; 8]);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

fn png(size: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(size, size, icon::icon(size, icon::PLATE, icon::INK))
        .unwrap()
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

/// A 32-bit icon bitmap: rows from the bottom, blue first, then an empty mask.
fn bitmap(size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for value in [40, size, size * 2, 32 << 16 | 1, 0, 0, 0, 0, 0, 0] {
        out.extend(value.to_le_bytes());
    }
    let pixels = icon::icon(size, icon::PLATE, icon::INK);
    for row in pixels.chunks_exact(size as usize * 4).rev() {
        for p in row.chunks_exact(4) {
            out.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    out.resize(out.len() + (size.div_ceil(32) * 4 * size) as usize, 0);
    out
}
