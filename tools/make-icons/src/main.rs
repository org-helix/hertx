//! Renders assets/icon/hertx.svg to:
//! - assets/icon/hertx.png (256 px, window icon), hertx.ico (16 to 256 px, Windows),
//!   hertx.icns (128 to 1024 px, macOS);
//! - packaging/windows/wizard-*.bmp, the Inno Setup wizard images (ink background, icon
//!   centred), at the four DPI scales Inno picks from.
//!
//! Adapted from codix (`org-helix/codix`, `tools/make-icons`).

use resvg::{tiny_skia, usvg};
use std::path::Path;

const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];
/// ICNS entries holding PNG data, by type code.
const ICNS_SIZES: [(&[u8; 4], u32); 4] = [
    (b"ic07", 128),
    (b"ic08", 256),
    (b"ic09", 512),
    (b"ic10", 1024),
];
/// Inno Setup wizard images: (file, width, height, icon size).
const WIZARD: [(&str, u32, u32, u32); 8] = [
    ("wizard-100.bmp", 164, 314, 96),
    ("wizard-125.bmp", 205, 393, 120),
    ("wizard-150.bmp", 246, 471, 144),
    ("wizard-200.bmp", 328, 628, 192),
    ("wizard-small-100.bmp", 55, 55, 55),
    ("wizard-small-125.bmp", 69, 69, 69),
    ("wizard-small-150.bmp", 83, 83, 83),
    ("wizard-small-200.bmp", 110, 110, 110),
];
/// Helix ink, the wizard background.
const INK: (u8, u8, u8) = (0x1e, 0x19, 0x14);

fn pixmap(tree: &usvg::Tree, size: u32) -> tiny_skia::Pixmap {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("non-zero size");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
}

fn png(tree: &usvg::Tree, size: u32) -> Vec<u8> {
    pixmap(tree, size).encode_png().expect("encode PNG")
}

/// An ICO file holding PNG images (supported since Windows Vista).
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in images {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in images {
        out.extend_from_slice(data);
    }
    out
}

/// An ICNS file holding PNG images (supported since macOS 10.7).
fn icns(images: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (code, data) in images {
        body.extend_from_slice(*code);
        body.extend_from_slice(&(data.len() as u32 + 8).to_be_bytes());
        body.extend_from_slice(data);
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"icns");
    out.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

/// A 24-bit BMP: the icon centred on the ink background.
fn wizard_bmp(tree: &usvg::Tree, width: u32, height: u32, icon: u32) -> Vec<u8> {
    let mut canvas = tiny_skia::Pixmap::new(width, height).expect("non-zero size");
    canvas.fill(tiny_skia::Color::from_rgba8(INK.0, INK.1, INK.2, 255));
    let art = pixmap(tree, icon);
    canvas.draw_pixmap(
        ((width - icon) / 2) as i32,
        ((height - icon) / 2) as i32,
        art.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );
    let row = (width * 3).div_ceil(4) * 4;
    let size = 54 + row * height;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes()); // bottom-up rows
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 24]); // no compression, default resolution and palette
    let pixels = canvas.pixels();
    for y in (0..height).rev() {
        let start = out.len();
        for x in 0..width {
            // Opaque background: the premultiplied colour is the colour.
            let p = pixels[(y * width + x) as usize];
            out.extend_from_slice(&[p.blue(), p.green(), p.red()]);
        }
        out.resize(start + row as usize, 0);
    }
    out
}

fn main() {
    let dir = Path::new("assets/icon");
    let svg = std::fs::read(dir.join("hertx.svg")).expect("run from the repository root");
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default()).expect("valid SVG");

    std::fs::write(dir.join("hertx.png"), png(&tree, 256)).expect("write hertx.png");
    let images: Vec<_> = ICO_SIZES.iter().map(|&s| (s, png(&tree, s))).collect();
    std::fs::write(dir.join("hertx.ico"), ico(&images)).expect("write hertx.ico");
    let images: Vec<_> = ICNS_SIZES
        .iter()
        .map(|&(code, s)| (code, png(&tree, s)))
        .collect();
    std::fs::write(dir.join("hertx.icns"), icns(&images)).expect("write hertx.icns");

    let wizard = Path::new("packaging/windows");
    std::fs::create_dir_all(wizard).expect("create packaging/windows");
    for (name, width, height, icon) in WIZARD {
        std::fs::write(wizard.join(name), wizard_bmp(&tree, width, height, icon))
            .expect("write wizard image");
    }
    println!("Wrote the icons in assets/icon and the wizard images in packaging/windows");
}
