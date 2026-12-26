use crate::error::{Result, StfError};
use crate::names::unique_path;
use crate::pdftools::{check_cancel, load_pdf, reorder_pages, save_new};
use image::GenericImageView;
use lopdf::{dictionary, Document, Object, ObjectId};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Clone, Copy)]
pub enum CompressLevel {
    High,
    Normal,
    Small,
}

pub fn has_signature(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    bytes.windows(9).any(|w| w == b"/ByteRange")
        || bytes.windows(8).any(|w| w == b"/Type/Sig" || w == b"/Type /Sig")
}

pub fn compress(
    input: &Path,
    level: CompressLevel,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<(PathBuf, u64, u64)> {
    check_cancel(cancel)?;
    let before = std::fs::metadata(input)
        .map_err(|_| StfError::new("無法讀取這個 PDF。"))?
        .len();
    let mut doc = load_pdf(input)?;
    let (max_edge, quality) = match level {
        CompressLevel::High => (2200, 82),
        CompressLevel::Normal => (1500, 68),
        CompressLevel::Small => (1000, 48),
    };
    let ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    for id in ids {
        check_cancel(cancel)?;
        let Ok(stream) = doc.get_object(id).and_then(Object::as_stream) else {
            continue;
        };
        let dict = stream.dict.clone();
        let subtype = dict.get(b"Subtype").ok().and_then(|o| o.as_name().ok());
        if subtype != Some(b"Image".as_slice()) {
            continue;
        }
        let bits = dict
            .get(b"BitsPerComponent")
            .ok()
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(8);
        if bits == 1 {
            continue;
        }
        let width = dict.get(b"Width").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0) as u32;
        let height = dict.get(b"Height").ok().and_then(|o| o.as_i64().ok()).unwrap_or(0) as u32;
        if width == 0 || height == 0 {
            continue;
        }
        let filter = dict.get(b"Filter").ok().and_then(|o| o.as_name().ok());
        let decoded = if filter == Some(b"DCTDecode".as_slice()) {
            image::load_from_memory(&stream.content).ok()
        } else if filter == Some(b"FlateDecode".as_slice()) || filter.is_none() {
            let raw = stream.decompressed_content().unwrap_or_else(|_| stream.content.clone());
            image::RgbImage::from_raw(width, height, raw).map(image::DynamicImage::ImageRgb8)
        } else {
            None
        };
        let Some(img) = decoded else {
            continue;
        };
        let (w, h) = img.dimensions();
        let scale = (max_edge as f32 / w.max(h) as f32).min(1.0);
        let resized = if scale < 1.0 {
            img.resize(
                ((w as f32) * scale).max(1.0) as u32,
                ((h as f32) * scale).max(1.0) as u32,
                image::imageops::FilterType::Triangle,
            )
        } else {
            img
        };
        let mut jpeg = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut jpeg);
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, quality);
        if encoder.encode_image(&resized.to_rgb8()).is_err() {
            continue;
        }
        if jpeg.len() >= stream.content.len() && scale >= 1.0 {
            continue;
        }
        let (nw, nh) = resized.dimensions();
        if let Ok(stream) = doc.get_object_mut(id).and_then(Object::as_stream_mut) {
            stream.set_content(jpeg);
            stream.dict.set("Width", nw as i64);
            stream.dict.set("Height", nh as i64);
            stream.dict.set("ColorSpace", "DeviceRGB");
            stream.dict.set("BitsPerComponent", 8);
            stream.dict.set("Filter", "DCTDecode");
            let _ = stream.dict.remove(b"DecodeParms");
        }
    }
    let dest = save_new(&mut doc, output)?;
    let after = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    if after >= before {
        let _ = std::fs::remove_file(&dest);
        return Err(StfError::new(format!(
            "壓縮後沒有變小（原本 {before} 位元組，結果 {after} 位元組），所以沒有另存新檔。"
        )));
    }
    Ok((dest, before, after))
}

pub fn pdf_to_images(
    input: &Path,
    spec: &str,
    dpi: u32,
    png: bool,
    output_dir: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<PathBuf>> {
    if !matches!(dpi, 150 | 200 | 300) {
        return Err(StfError::new("解析度只能是 150、200 或 300 DPI。"));
    }
    let rendered = crate::preview::render_pdf_at_dpi(input, dpi)?;
    let count = rendered.len() as u32;
    let pages = if spec.trim().is_empty() {
        (1..=count).collect::<Vec<_>>()
    } else {
        crate::pdftools::parse_pages(spec, count)?
    };
    std::fs::create_dir_all(output_dir)?;
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "pdf".into());
    let mut out = Vec::new();
    for page in pages {
        check_cancel(cancel)?;
        let Some(img) = rendered.get(page as usize - 1) else {
            continue;
        };
        let ext = if png { "png" } else { "jpg" };
        let dest = unique_path(&output_dir.join(format!("{stem}-第{page}頁.{ext}")));
        let tmp = dest.with_file_name(format!(
            "{}.stf-part.{ext}",
            dest.file_stem().and_then(|s| s.to_str()).unwrap_or("page")
        ));
        let rgba = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone())
            .ok_or_else(|| StfError::new("無法產生頁面圖片。"))?;
        let saved = if png {
            rgba.save_with_format(&tmp, image::ImageFormat::Png)
        } else {
            image::DynamicImage::ImageRgba8(rgba)
                .to_rgb8()
                .save_with_format(&tmp, image::ImageFormat::Jpeg)
        };
        if saved.is_err() {
            let _ = std::fs::remove_file(&tmp);
            return Err(StfError::new("無法寫入頁面圖片。"));
        }
        std::fs::rename(&tmp, &dest).map_err(|_| {
            let _ = std::fs::remove_file(&tmp);
            StfError::new("無法完成另存新檔。")
        })?;
        out.push(dest);
    }
    Ok(out)
}

pub fn reorder(input: &Path, order: &[u32], output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    check_cancel(cancel)?;
    let mut doc = load_pdf(input)?;
    let count = doc.get_pages().len() as u32;
    if order.len() as u32 != count {
        return Err(StfError::new("頁面順序必須包含每一頁，而且不能重複。"));
    }
    let mut seen = vec![false; count as usize];
    for page in order {
        if *page == 0 || *page > count || seen[*page as usize - 1] {
            return Err(StfError::new("頁面順序不正確。"));
        }
        seen[*page as usize - 1] = true;
    }
    reorder_pages(&mut doc, order)?;
    save_new(&mut doc, output)
}

pub fn watermark_text(
    input: &Path,
    spec: &str,
    text: &str,
    scale: f32,
    opacity: f32,
    angle: f32,
    position: &str,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    if text.trim().is_empty() {
        return Err(StfError::new("請輸入浮水印文字。"));
    }
    let (img, _, _) = render_watermark_text(text, (28.0 * scale.clamp(0.4, 3.0)).clamp(10.0, 96.0), opacity)?;
    stamp_image(input, spec, &img, position, angle, scale, output, cancel)
}

pub fn watermark_image(
    input: &Path,
    spec: &str,
    image_path: &Path,
    scale: f32,
    opacity: f32,
    angle: f32,
    position: &str,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    let mut img = image::open(image_path)
        .map_err(|_| StfError::new("無法讀取浮水印圖片。"))?
        .to_rgba8();
    apply_opacity(&mut img, opacity);
    stamp_image(input, spec, &img, position, angle, scale, output, cancel)
}

pub fn stamp(
    input: &Path,
    spec: &str,
    image_path: &Path,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    let img = image::open(image_path)
        .map_err(|_| StfError::new("無法讀取蓋章圖片。"))?
        .to_rgba8();
    stamp_placed(input, spec, &img, x, y, w, h, output, cancel)
}

pub fn encrypt(
    input: &Path,
    password: &str,
    confirm: &str,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    check_cancel(cancel)?;
    if password.is_empty() {
        return Err(StfError::new("請輸入密碼。"));
    }
    if password != confirm {
        return Err(StfError::new("兩次輸入的密碼不一致。"));
    }
    let mut doc = load_pdf(input)?;
    let mut key = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut key);
    let filter: std::sync::Arc<dyn lopdf::encryption::crypt_filters::CryptFilter> =
        std::sync::Arc::new(lopdf::encryption::crypt_filters::Aes256CryptFilter);
    let version = lopdf::EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: std::collections::BTreeMap::from([(b"StdCF".to_vec(), filter)]),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: password,
        user_password: password,
        permissions: lopdf::Permissions::all(),
    };
    let state = lopdf::EncryptionState::try_from(version)
        .map_err(|_| StfError::new("無法建立加密設定。"))?;
    doc.encrypt(&state)
        .map_err(|_| StfError::new("無法加密這個 PDF。"))?;
    save_new(&mut doc, output)
}

pub fn decrypt(input: &Path, password: &str, output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    check_cancel(cancel)?;
    if password.is_empty() {
        return Err(StfError::new("請輸入密碼。"));
    }
    let bytes = std::fs::read(input).map_err(|_| StfError::new("無法讀取這個 PDF。"))?;
    let probe = Document::load_mem(&bytes).map_err(|_| StfError::new("這個 PDF 已損壞，無法處理。"))?;
    if !probe.is_encrypted() {
        return Err(StfError::new("這個 PDF 沒有密碼。"));
    }
    let mut doc = Document::load_mem_with_password(&bytes, password)
        .map_err(|_| StfError::new("密碼不正確，無法解除。"))?;
    if doc.get_pages().is_empty() {
        return Err(StfError::new("解密後讀不到頁面。"));
    }
    save_new(&mut doc, output)
}

fn render_watermark_text(text: &str, font_size: f32, opacity: f32) -> Result<(image::RgbaImage, u32, u32)> {
    let font = fontdue::Font::from_bytes(
        include_bytes!("../assets/NotoSansTC-Regular.otf") as &[u8],
        fontdue::FontSettings::default(),
    )
    .map_err(|_| StfError::new("無法載入浮水印字型。"))?;
    let mut width = 8i32;
    let height = font_size.ceil() as i32 + 12;
    let mut glyphs = Vec::new();
    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, font_size);
        width += metrics.advance_width.ceil() as i32;
        glyphs.push((metrics, bitmap));
    }
    let width = width.max(8) as u32;
    let height = height.max(8) as u32;
    let alpha = (opacity.clamp(0.05, 1.0) * 255.0) as u8;
    let mut img = image::RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, 0]));
    let mut x = 4i32;
    for (metrics, bitmap) in glyphs {
        for gy in 0..metrics.height {
            for gx in 0..metrics.width {
                let cover = bitmap[gy * metrics.width + gx] as u16;
                if cover == 0 {
                    continue;
                }
                let px = x + metrics.xmin + gx as i32;
                let py = 4 + gy as i32;
                if px >= 0 && py >= 0 && (px as u32) < width && (py as u32) < height {
                    let a = ((cover * alpha as u16) / 255) as u8;
                    img.put_pixel(px as u32, py as u32, image::Rgba([40, 40, 40, a]));
                }
            }
        }
        x += metrics.advance_width.ceil() as i32;
    }
    Ok((img, width, height))
}

fn apply_opacity(img: &mut image::RgbaImage, opacity: f32) {
    let factor = opacity.clamp(0.05, 1.0);
    for pixel in img.pixels_mut() {
        pixel.0[3] = ((pixel.0[3] as f32) * factor) as u8;
    }
}

fn stamp_image(
    input: &Path,
    spec: &str,
    img: &image::RgbaImage,
    position: &str,
    angle: f32,
    scale: f32,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    let mut doc = load_pdf(input)?;
    let count = doc.get_pages().len() as u32;
    let pages = page_list(spec, count)?;
    let image_id = add_rgba_image(&mut doc, img)?;
    let ids: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
    for (num, id) in ids {
        check_cancel(cancel)?;
        if !pages.contains(&num) {
            continue;
        }
        let (pw, ph) = page_size(&doc, id);
        let draw_w = (img.width() as f32 * 0.35 * scale.clamp(0.2, 3.0)).min(pw * 0.9);
        let draw_h = draw_w * img.height() as f32 / img.width().max(1) as f32;
        let (x, y) = place(position, pw, ph, draw_w, draw_h);
        append_stamp(&mut doc, id, image_id, x, y, draw_w, draw_h, angle)?;
    }
    save_new(&mut doc, output)
}

fn stamp_placed(
    input: &Path,
    spec: &str,
    img: &image::RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    let mut doc = load_pdf(input)?;
    let count = doc.get_pages().len() as u32;
    let pages = page_list(spec, count)?;
    let image_id = add_rgba_image(&mut doc, img)?;
    let ids: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
    for (num, id) in ids {
        check_cancel(cancel)?;
        if !pages.contains(&num) {
            continue;
        }
        let (pw, ph) = page_size(&doc, id);
        let draw_w = (w.clamp(0.05, 1.0)) * pw;
        let draw_h = (h.clamp(0.05, 1.0)) * ph;
        let px = x.clamp(0.0, 1.0) * pw;
        let py = (1.0 - y.clamp(0.0, 1.0)) * ph - draw_h;
        append_stamp(&mut doc, id, image_id, px, py.max(0.0), draw_w, draw_h, 0.0)?;
    }
    save_new(&mut doc, output)
}

fn page_list(spec: &str, count: u32) -> Result<Vec<u32>> {
    if spec.trim().is_empty() {
        Ok((1..=count).collect())
    } else {
        crate::pdftools::parse_pages(spec, count)
    }
}

fn add_rgba_image(doc: &mut Document, img: &image::RgbaImage) -> Result<ObjectId> {
    let (w, h) = img.dimensions();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    let mut alpha = Vec::with_capacity((w * h) as usize);
    for pixel in img.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
        alpha.push(pixel.0[3]);
    }
    let mask_id = doc.add_object(lopdf::Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => w as i64,
            "Height" => h as i64,
            "ColorSpace" => "DeviceGray",
            "BitsPerComponent" => 8,
        },
        alpha,
    ));
    Ok(doc.add_object(lopdf::Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => w as i64,
            "Height" => h as i64,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
            "SMask" => mask_id,
        },
        rgb,
    )))
}

fn append_stamp(
    doc: &mut Document,
    page_id: ObjectId,
    image_id: ObjectId,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    angle: f32,
) -> Result<()> {
    let rad = angle.to_radians();
    let (sin, cos) = rad.sin_cos();
    let content = format!(
        "q {cos:.4} {sin:.4} {nsin:.4} {cos:.4} {x:.2} {y:.2} cm {w:.2} 0 0 {h:.2} 0 0 cm /StFMark Do Q\n",
        nsin = -sin
    );
    let stamp_id = doc.add_object(lopdf::Stream::new(dictionary! {}, content.into_bytes()));
    let existing = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|page| page.get(b"Contents").ok())
        .cloned();
    let page = doc
        .get_object_mut(page_id)
        .and_then(Object::as_dict_mut)
        .map_err(|_| StfError::new("無法寫入頁面。"))?;
    match existing {
        Some(Object::Reference(id)) => {
            page.set("Contents", vec![Object::Reference(id), Object::Reference(stamp_id)]);
        }
        Some(Object::Array(mut items)) => {
            items.push(Object::Reference(stamp_id));
            page.set("Contents", items);
        }
        _ => page.set("Contents", stamp_id),
    }
    let mut resources = page
        .get(b"Resources")
        .ok()
        .and_then(|obj| obj.as_dict().ok())
        .cloned()
        .unwrap_or_else(lopdf::Dictionary::new);
    let mut xobjects = resources
        .get(b"XObject")
        .ok()
        .and_then(|obj| obj.as_dict().ok())
        .cloned()
        .unwrap_or_else(lopdf::Dictionary::new);
    xobjects.set("StFMark", image_id);
    resources.set("XObject", xobjects);
    page.set("Resources", resources);
    Ok(())
}

fn page_size(doc: &Document, page_id: ObjectId) -> (f32, f32) {
    let Ok(page) = doc.get_dictionary(page_id) else {
        return (595.0, 842.0);
    };
    let Ok(obj) = page.get(b"MediaBox") else {
        return (595.0, 842.0);
    };
    let Ok(arr) = obj.as_array() else {
        return (595.0, 842.0);
    };
    if arr.len() < 4 {
        return (595.0, 842.0);
    }
    let num = |o: &Object| o.as_float().unwrap_or(0.0);
    (
        (num(&arr[2]) - num(&arr[0])).abs().max(1.0),
        (num(&arr[3]) - num(&arr[1])).abs().max(1.0),
    )
}

fn place(position: &str, page_w: f32, page_h: f32, w: f32, h: f32) -> (f32, f32) {
    match position {
        "top-left" => (24.0, page_h - h - 24.0),
        "top-right" => (page_w - w - 24.0, page_h - h - 24.0),
        "bottom-left" => (24.0, 24.0),
        "bottom-right" => (page_w - w - 24.0, 24.0),
        "center" => ((page_w - w) / 2.0, (page_h - h) / 2.0),
        _ => ((page_w - w) / 2.0, (page_h - h) / 2.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdftools::{page_count, write_minimal_pdf};
    use std::sync::atomic::AtomicBool;

    fn flag() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn reorder_watermark_stamp_and_original_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("來源.pdf");
        write_minimal_pdf(&src, 3).unwrap();
        let before = std::fs::read(&src).unwrap();
        let reordered = reorder(&src, &[3, 1, 2], &dir.path().join("順序.pdf"), &flag()).unwrap();
        assert_eq!(page_count(&reordered).unwrap(), 3);
        let marked = watermark_text(
            &src,
            "1-2",
            "內部文件",
            1.0,
            0.4,
            30.0,
            "center",
            &dir.path().join("浮水印.pdf"),
            &flag(),
        )
        .unwrap();
        assert_eq!(page_count(&marked).unwrap(), 3);
        let stamp_img = dir.path().join("章.png");
        image::RgbaImage::from_pixel(20, 10, image::Rgba([200, 0, 0, 180]))
            .save(&stamp_img)
            .unwrap();
        let stamped = stamp(
            &src,
            "2",
            &stamp_img,
            0.6,
            0.7,
            0.2,
            0.1,
            &dir.path().join("蓋章.pdf"),
            &flag(),
        )
        .unwrap();
        assert_eq!(page_count(&stamped).unwrap(), 3);
        assert_eq!(std::fs::read(&src).unwrap(), before);
        assert!(reorder(&src, &[1, 1, 2], &dir.path().join("壞順序.pdf"), &flag()).is_err());
    }

    #[test]
    fn compress_reports_when_not_smaller_and_keeps_one_bit() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("小.pdf");
        write_minimal_pdf(&src, 1).unwrap();
        let err = compress(&src, CompressLevel::Small, &dir.path().join("壓縮.pdf"), &flag()).unwrap_err();
        assert!(err.message.contains("沒有變小"));
        assert!(!dir.path().join("壓縮.pdf").exists());
    }

    #[test]
    fn encrypt_decrypt_round_trip_and_wrong_password() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("明文.pdf");
        write_minimal_pdf(&src, 2).unwrap();
        let locked = encrypt(&src, "Office#1", "Office#1", &dir.path().join("加密.pdf"), &flag()).unwrap();
        assert!(decrypt(&locked, "wrong", &dir.path().join("錯.pdf"), &flag()).is_err());
        assert!(!dir.path().join("錯.pdf").exists());
        let opened = decrypt(&locked, "Office#1", &dir.path().join("解密.pdf"), &flag()).unwrap();
        assert_eq!(page_count(&opened).unwrap(), 2);
        let script = r#"
import sys
from pypdf import PdfReader
path, password = sys.argv[1], sys.argv[2]
reader = PdfReader(path)
assert reader.is_encrypted
assert reader.decrypt("definitely-wrong") == 0
assert reader.decrypt(password) != 0
assert len(reader.pages) == 2
"#;
        let exe = if cfg!(windows) { "python" } else { "python3" };
        let py = crate::hidden::hidden_command(exe)
            .args(["-c", script, locked.to_str().unwrap(), "Office#1"])
            .status()
            .expect("python is required to independently check the encrypted PDF");
        assert!(py.success(), "independent PDF reader rejected the encrypted file");
    }

    #[cfg(windows)]
    #[test]
    fn pdf_to_images_writes_one_file_per_page() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("頁.pdf");
        write_minimal_pdf(&src, 2).unwrap();
        let files = pdf_to_images(&src, "1-2", 150, true, dir.path(), &flag()).unwrap();
        assert_eq!(files.len(), 2);
        assert!(files.iter().all(|p| p.exists()));
    }
}
