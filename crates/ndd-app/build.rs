//! Build script for `ndd-app`.
//!
//! On Windows MSVC targets, synthesizes a multi-resolution (16..256px) Win32 `.res` resource file
//! containing `RT_ICON` + `RT_GROUP_ICON` entries matching the NotepadRS brand icon and passes it
//! directly to `link.exe` so `notepad-rs.exe` displays the application icon in Windows Explorer,
//! Start Menu, Desktop shortcuts, Taskbar pinning, and right-click context menus.

use std::env;
use std::fs;
use std::path::PathBuf;

const ICON_SIZES: &[u32] = &[16, 32, 48, 64, 128, 256];
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const LANG_EN_US: u16 = 0x0409;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out_dir = match env::var("OUT_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => return,
    };

    let res_bytes = build_windows_icon_res(ICON_SIZES);
    let res_path = out_dir.join("notepad-rs.res");
    fs::write(&res_path, res_bytes).expect("failed to write Windows icon .res resource");

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=notepad-rs={}", res_path.display());
    }
}

/// Sample one sub-pixel of the NotepadRS rounded blue-indigo badge with white `N` and cyan `--`.
fn sample_icon_pixel(nx: f32, ny: f32) -> [f32; 4] {
    let dx = (nx - 31.5).abs();
    let dy = (ny - 31.5).abs();
    let corner_dist = ((dx - 20.0).max(0.0).powi(2) + (dy - 20.0).max(0.0).powi(2)).sqrt();
    if dx > 28.0 || dy > 28.0 || corner_dist > 8.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }

    let t = (ny / 64.0).clamp(0.0, 1.0);
    let mut r = 30.0 + t * 25.0;
    let mut g = 95.0 - t * 20.0;
    let mut b = 225.0 - t * 40.0;

    let in_left = (15.0..=21.0).contains(&nx) && (18.0..=46.0).contains(&ny);
    let in_right = (33.0..=39.0).contains(&nx) && (18.0..=46.0).contains(&ny);
    let diag = (18.0..=46.0).contains(&ny) && (nx - (18.0 + (ny - 18.0) * 18.0 / 28.0)).abs() < 3.4;
    let in_m1 = (41.0..=51.0).contains(&nx) && (26.0..=30.0).contains(&ny);
    let in_m2 = (41.0..=51.0).contains(&nx) && (36.0..=40.0).contains(&ny);

    if in_left || in_right || diag {
        r = 255.0;
        g = 255.0;
        b = 255.0;
    } else if in_m1 || in_m2 {
        r = 125.0;
        g = 235.0;
        b = 255.0;
    }

    [r, g, b, 255.0]
}

/// Render an anti-aliased (2x2 supersampled) `size x size` RGBA icon buffer.
fn render_icon_rgba(size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let scale = size as f32 / 64.0;
    let offsets = [0.25f32, 0.75f32];

    for y in 0..size {
        for x in 0..size {
            let mut sum_a = 0.0f32;
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;

            for &oy in &offsets {
                for &ox in &offsets {
                    let p = sample_icon_pixel((x as f32 + ox) / scale, (y as f32 + oy) / scale);
                    let w = p[3] / 255.0;
                    sum_r += p[0] * w;
                    sum_g += p[1] * w;
                    sum_b += p[2] * w;
                    sum_a += p[3];
                }
            }

            let alpha = (sum_a / 4.0).round().clamp(0.0, 255.0) as u8;
            let idx = ((y * size + x) * 4) as usize;
            if alpha == 0 {
                rgba[idx..idx + 4].copy_from_slice(&[0, 0, 0, 0]);
            } else {
                let weight = sum_a / 255.0;
                rgba[idx] = (sum_r / weight).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (sum_g / weight).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (sum_b / weight).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = alpha;
            }
        }
    }
    rgba
}

/// Encode an RGBA square image as a Win32 32-bit BGRA `RT_ICON` DIB payload
/// (`BITMAPINFOHEADER` + bottom-up BGRA XOR bitmap + bottom-up 1-bpp AND mask).
fn encode_icon_dib(size: u32, rgba: &[u8]) -> Vec<u8> {
    let xor_len = (size * size * 4) as usize;
    let and_row_bytes = size.div_ceil(32) * 4;
    let and_len = (and_row_bytes * size) as usize;
    let mut dib = Vec::with_capacity(40 + xor_len + and_len);

    // BITMAPINFOHEADER (40 bytes)
    dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    dib.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    dib.extend_from_slice(&(xor_len as u32).to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    dib.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    dib.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    dib.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // XOR bitmap: bottom-up BGRA
    for y in (0..size).rev() {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let (r, g, b, a) = (rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]);
            dib.extend_from_slice(&[b, g, r, a]);
        }
    }

    // AND mask: bottom-up 1-bpp, rows padded to 32-bit boundary
    let mut row = vec![0u8; and_row_bytes as usize];
    for y in (0..size).rev() {
        row.fill(0);
        for x in 0..size {
            let a = rgba[((y * size + x) * 4 + 3) as usize];
            if a < 128 {
                row[(x / 8) as usize] |= 1u8 << (7 - (x % 8));
            }
        }
        dib.extend_from_slice(&row);
    }

    dib
}

fn push_res_record(
    out: &mut Vec<u8>,
    type_id: u16,
    name_id: u16,
    memory_flags: u16,
    lang_id: u16,
    payload: &[u8],
) {
    // 32-byte Win32 .res header using numeric ordinals for TYPE and NAME.
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&type_id.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&name_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&memory_flags.to_le_bytes());
    out.extend_from_slice(&lang_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(payload);

    let pad = (4 - (payload.len() % 4)) % 4;
    out.resize(out.len() + pad, 0);
}

fn build_windows_icon_res(sizes: &[u32]) -> Vec<u8> {
    let mut res = Vec::new();
    // Mandatory 32-byte null/empty header identifying a 32-bit Win32 .res file.
    push_res_record(&mut res, 0, 0, 0, 0, &[]);

    let mut group_entries: Vec<(u16, u32, usize)> = Vec::with_capacity(sizes.len());
    for (idx, &size) in sizes.iter().enumerate() {
        let icon_id = (idx + 1) as u16;
        let rgba = render_icon_rgba(size);
        let dib = encode_icon_dib(size, &rgba);
        group_entries.push((icon_id, size, dib.len()));
        push_res_record(&mut res, RT_ICON, icon_id, 0x1010, LANG_EN_US, &dib);
    }

    // Build GRPICONDIR + GRPICONDIRENTRY array (6 + 14 * N bytes).
    let mut grp = Vec::with_capacity(6 + 14 * group_entries.len());
    grp.extend_from_slice(&0u16.to_le_bytes()); // idReserved
    grp.extend_from_slice(&1u16.to_le_bytes()); // idType = 1 (icon)
    grp.extend_from_slice(&(group_entries.len() as u16).to_le_bytes()); // idCount
    for &(icon_id, size, dib_len) in &group_entries {
        let dim = if size >= 256 { 0u8 } else { size as u8 };
        grp.push(dim); // bWidth
        grp.push(dim); // bHeight
        grp.push(0); // bColorCount
        grp.push(0); // bReserved
        grp.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        grp.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        grp.extend_from_slice(&(dib_len as u32).to_le_bytes()); // dwBytesInRes
        grp.extend_from_slice(&icon_id.to_le_bytes()); // nId
    }

    push_res_record(&mut res, RT_GROUP_ICON, 1, 0x1030, LANG_EN_US, &grp);
    res
}
