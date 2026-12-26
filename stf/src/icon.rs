// Black square with a bold white S. Shared by the tray, the window, and the exe resource.

pub const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

const BG: [u8; 4] = [0x11, 0x11, 0x11, 0xff];
const FG: [u8; 4] = [0xff, 0xff, 0xff, 0xff];
const EDGE: [u8; 4] = [0xe8, 0xe8, 0xe8, 0xff];

pub fn rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let border = border_px(size);
    let inset = border + (size / 16).max(1);
    let stroke = (size as f32 * 0.18).max(2.0);
    let content = (size - inset * 2).max(1) as f32;
    let points = [
        (0.78, 0.12),
        (0.30, 0.12),
        (0.18, 0.28),
        (0.30, 0.46),
        (0.70, 0.54),
        (0.82, 0.72),
        (0.70, 0.88),
        (0.22, 0.88),
    ];
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let color = if x < border || y < border || x >= size - border || y >= size - border {
                EDGE
            } else {
                let px = x as f32 + 0.5 - inset as f32;
                let py = y as f32 + 0.5 - inset as f32;
                let mut dist = f32::MAX;
                for pair in points.windows(2) {
                    dist = dist.min(dist_segment(
                        px,
                        py,
                        pair[0].0 * content,
                        pair[0].1 * content,
                        pair[1].0 * content,
                        pair[1].1 * content,
                    ));
                }
                if dist <= stroke / 2.0 {
                    FG
                } else {
                    BG
                }
            };
            let i = ((y * size + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&color);
        }
    }
    out
}

pub fn ico_bytes() -> Vec<u8> {
    let images: Vec<(u32, Vec<u8>)> = SIZES.iter().map(|size| (*size, dib(*size))).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, dib) in &images {
        let stored = if *size >= 256 { 0 } else { *size as u8 };
        out.push(stored);
        out.push(stored);
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += dib.len() as u32;
    }
    for (_, dib) in images {
        out.extend_from_slice(&dib);
    }
    out
}

fn border_px(size: u32) -> u32 {
    if size <= 24 {
        1
    } else if size <= 64 {
        2
    } else {
        (size / 64).max(2)
    }
}

fn dist_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        ((px - ax) * dx + (py - ay) * dy) / len2
    }
    .clamp(0.0, 1.0);
    let qx = ax + t * dx;
    let qy = ay + t * dy;
    ((px - qx).powi(2) + (py - qy).powi(2)).sqrt()
}

fn dib(size: u32) -> Vec<u8> {
    let rgba = rgba(size);
    let mut out = Vec::new();
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let xor_len = size * size * 4;
    out.extend_from_slice(&xor_len.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.push(rgba[i + 2]);
            out.push(rgba[i + 1]);
            out.push(rgba[i]);
            out.push(rgba[i + 3]);
        }
    }
    let mask_row = ((size + 31) / 32) * 4;
    out.extend(std::iter::repeat(0u8).take((mask_row * size) as usize));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_sizes_are_opaque_black_with_white_s() {
        for size in SIZES {
            let px = rgba(size);
            assert_eq!(px.len(), (size * size * 4) as usize);
            let mut white = 0usize;
            let mut black = 0usize;
            let mut transparent = 0usize;
            for chunk in px.chunks_exact(4) {
                if chunk[3] == 0 {
                    transparent += 1;
                }
                if chunk[0] > 240 && chunk[1] > 240 && chunk[2] > 240 && chunk[3] == 255 {
                    white += 1;
                }
                if chunk[0] < 30 && chunk[1] < 30 && chunk[2] < 30 && chunk[3] == 255 {
                    black += 1;
                }
            }
            assert_eq!(transparent, 0, "{size}px icon has transparent pixels");
            assert!(white > (size * size / 12) as usize, "{size}px icon S is too small");
            assert!(black > (size * size / 4) as usize, "{size}px icon background is missing");
            let mid = ((size / 2 * size + size / 2) * 4) as usize;
            assert_eq!(&px[mid..mid + 3], &[0xff, 0xff, 0xff], "{size}px center is not the white S");
            if size == 16 || size == 32 {
                let mut min_y = size;
                let mut max_y = 0;
                for y in 0..size {
                    for x in 0..size {
                        let i = ((y * size + x) * 4) as usize;
                        if px[i] > 240 && px[i + 1] > 240 && px[i + 2] > 240 {
                            min_y = min_y.min(y);
                            max_y = max_y.max(y);
                        }
                    }
                }
                let height = (max_y - min_y + 1) as f32 / size as f32;
                assert!(
                    (0.70..=0.75).contains(&height),
                    "{size}px S height {height} is outside 70-75%"
                );
            }
        }
    }

    #[test]
    fn write_icon_preview_when_requested() {
        let Ok(dir) = std::env::var("STF_ICON_PREVIEW_DIR") else {
            return;
        };
        std::fs::create_dir_all(&dir).unwrap();
        for size in [16u32, 32, 256] {
            let img = image::RgbaImage::from_raw(size, size, rgba(size)).unwrap();
            img.save(std::path::Path::new(&dir).join(format!("icon-{size}.png")))
                .unwrap();
        }
        let src = rgba(32);
        let scale = 8u32;
        let mut preview = image::RgbaImage::new(32 * scale, 32 * scale);
        for y in 0..32 {
            for x in 0..32 {
                let i = ((y * 32 + x) * 4) as usize;
                let pixel = image::Rgba([src[i], src[i + 1], src[i + 2], src[i + 3]]);
                for dy in 0..scale {
                    for dx in 0..scale {
                        preview.put_pixel(x * scale + dx, y * scale + dy, pixel);
                    }
                }
            }
        }
        preview
            .save(std::path::Path::new(&dir).join("icon-preview.png"))
            .unwrap();
    }

    #[test]
    fn ico_contains_each_required_size() {
        let ico = ico_bytes();
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
        let count = u16::from_le_bytes([ico[4], ico[5]]);
        assert_eq!(count, SIZES.len() as u16);
        for (index, size) in SIZES.iter().enumerate() {
            let entry = 6 + index * 16;
            let stored = if *size >= 256 { 0 } else { *size as u8 };
            assert_eq!(ico[entry], stored);
            assert_eq!(ico[entry + 1], stored);
        }
    }
}
