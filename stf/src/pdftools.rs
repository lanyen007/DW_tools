use crate::error::{Result, StfError};
use crate::names::unique_path;
use lopdf::{dictionary, Document, Object, ObjectId};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy)]
pub enum PageSize {
    Image,
    A4Portrait,
    A4Landscape,
}

pub fn parse_pages(spec: &str, page_count: u32) -> Result<Vec<u32>> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err(StfError::new("請輸入頁碼範圍，例如 1-3,5,8-10。"));
    }
    let mut pages = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(StfError::new("頁碼範圍格式不正確。"));
        }
        if let Some((a, b)) = part.split_once('-') {
            let start = parse_one(a, page_count)?;
            let end = parse_one(b, page_count)?;
            if start > end {
                return Err(StfError::new("頁碼範圍的起頁不能大於迄頁。"));
            }
            for n in start..=end {
                if !pages.contains(&n) {
                    pages.push(n);
                }
            }
        } else {
            let n = parse_one(part, page_count)?;
            if !pages.contains(&n) {
                pages.push(n);
            }
        }
    }
    if pages.is_empty() {
        return Err(StfError::new("頁碼範圍沒有可用的頁面。"));
    }
    Ok(pages)
}

fn parse_one(text: &str, page_count: u32) -> Result<u32> {
    let n: u32 = text
        .trim()
        .parse()
        .map_err(|_| StfError::new("頁碼必須是數字。"))?;
    if n == 0 || n > page_count {
        return Err(StfError::new(format!(
            "頁碼 {n} 超出範圍。這份 PDF 共 {page_count} 頁。"
        )));
    }
    Ok(n)
}

pub fn page_count(path: &Path) -> Result<u32> {
    Ok(load_pdf(path)?.get_pages().len() as u32)
}

pub fn merge(inputs: &[PathBuf], output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    if inputs.len() < 2 {
        return Err(StfError::new("合併至少需要兩個 PDF。"));
    }
    let mut docs = Vec::new();
    for path in inputs {
        check_cancel(cancel)?;
        docs.push(load_pdf(path)?);
    }
    let mut merged = docs.remove(0);
    let pages_id = catalog_pages_id(&merged)?;
    for mut doc in docs {
        check_cancel(cancel)?;
        doc.renumber_objects_with(merged.max_id + 1);
        let mut kids = page_kids(&merged, pages_id)?;
        for (_, page_id) in doc.get_pages() {
            if let Ok(page) = doc.get_object_mut(page_id).and_then(Object::as_dict_mut) {
                page.set("Parent", pages_id);
            }
            kids.push(Object::Reference(page_id));
        }
        merged.max_id = merged.max_id.max(doc.max_id);
        merged.objects.extend(doc.objects);
        let count = kids.len() as i64;
        if let Ok(pages) = merged.get_object_mut(pages_id).and_then(Object::as_dict_mut) {
            pages.set("Kids", kids);
            pages.set("Count", count);
        }
    }
    save_new(&mut merged, output)
}

fn catalog_pages_id(doc: &Document) -> Result<ObjectId> {
    let root = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| StfError::new("這個 PDF 已損壞，無法處理。"))?;
    let catalog = doc
        .get_dictionary(root)
        .map_err(|_| StfError::new("這個 PDF 已損壞，無法處理。"))?;
    catalog
        .get(b"Pages")
        .and_then(Object::as_reference)
        .map_err(|_| StfError::new("這個 PDF 已損壞，無法處理。"))
}

fn page_kids(doc: &Document, pages_id: ObjectId) -> Result<Vec<Object>> {
    let pages = doc
        .get_dictionary(pages_id)
        .map_err(|_| StfError::new("這個 PDF 已損壞，無法處理。"))?;
    pages
        .get(b"Kids")
        .and_then(Object::as_array)
        .cloned()
        .map_err(|_| StfError::new("這個 PDF 已損壞，無法處理。"))
}

pub fn extract(input: &Path, spec: &str, output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    check_cancel(cancel)?;
    let mut doc = load_pdf(input)?;
    let count = doc.get_pages().len() as u32;
    let keep = parse_pages(spec, count)?;
    let drop: Vec<u32> = (1..=count).filter(|n| !keep.contains(n)).collect();
    if !drop.is_empty() {
        doc.delete_pages(&drop);
    }
    // delete_pages keeps remaining pages in original order; reorder if the spec asked for another order.
    reorder_pages(&mut doc, &keep)?;
    save_new(&mut doc, output)
}

pub fn split_each(input: &Path, spec: &str, output_dir: &Path, cancel: &AtomicBool) -> Result<Vec<PathBuf>> {
    let count = page_count(input)?;
    let pages = if spec.trim().is_empty() {
        (1..=count).collect()
    } else {
        parse_pages(spec, count)?
    };
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "scan".into());
    let mut out = Vec::new();
    for page in pages {
        check_cancel(cancel)?;
        let dest = output_dir.join(format!("{stem}-第{page}頁.pdf"));
        out.push(extract(input, &page.to_string(), &dest, cancel)?);
    }
    Ok(out)
}

pub fn delete_pages(input: &Path, spec: &str, output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    check_cancel(cancel)?;
    let mut doc = load_pdf(input)?;
    let count = doc.get_pages().len() as u32;
    let remove = parse_pages(spec, count)?;
    if remove.len() as u32 >= count {
        return Err(StfError::new("至少要留下 1 頁，不能刪除全部頁面。"));
    }
    doc.delete_pages(&remove);
    save_new(&mut doc, output)
}

pub fn rotate(input: &Path, spec: &str, degrees: i64, output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    if !matches!(degrees, 90 | 180 | 270) {
        return Err(StfError::new("旋轉角度只能是 90、180 或 270 度。"));
    }
    check_cancel(cancel)?;
    let mut doc = load_pdf(input)?;
    let count = doc.get_pages().len() as u32;
    let pages = if spec.trim().is_empty() {
        (1..=count).collect::<Vec<_>>()
    } else {
        parse_pages(spec, count)?
    };
    let ids: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
    for (num, id) in ids {
        if !pages.contains(&num) {
            continue;
        }
        let current = doc
            .get_object(id)
            .ok()
            .and_then(|obj| obj.as_dict().ok())
            .and_then(|dict| dict.get(b"Rotate").ok())
            .and_then(|obj| obj.as_i64().ok())
            .unwrap_or(0);
        if let Ok(page) = doc.get_object_mut(id).and_then(Object::as_dict_mut) {
            page.set("Rotate", (current + degrees).rem_euclid(360));
        }
    }
    save_new(&mut doc, output)
}

pub fn images_to_pdf(images: &[PathBuf], size: PageSize, output: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    if images.is_empty() {
        return Err(StfError::new("請先加入圖片。"));
    }
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    for path in images {
        check_cancel(cancel)?;
        let img = image::open(path).map_err(|_| {
            StfError::new(format!(
                "無法讀取圖片 {}。",
                path.file_name().and_then(|s| s.to_str()).unwrap_or("")
            ))
        })?;
        let rgb = img.to_rgb8();
        let (iw, ih) = rgb.dimensions();
        let (page_w, page_h, draw_w, draw_h, ox, oy) = page_box(size, iw, ih);
        let mut jpeg = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut jpeg);
        image::DynamicImage::ImageRgb8(rgb)
            .write_to(&mut cursor, image::ImageFormat::Jpeg)
            .map_err(|_| StfError::new("無法轉換圖片。"))?;
        let image_id = doc.add_object(lopdf::Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => iw as i64,
                "Height" => ih as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg,
        ));
        let content = format!(
            "q {draw_w:.2} 0 0 {draw_h:.2} {ox:.2} {oy:.2} cm /Im0 Do Q\n"
        );
        let content_id = doc.add_object(lopdf::Stream::new(dictionary! {}, content.into_bytes()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(page_w as f64), Object::Real(page_h as f64)],
            "Contents" => content_id,
            "Resources" => dictionary! {
                "XObject" => dictionary! { "Im0" => image_id },
            },
        });
        kids.push(Object::Reference(page_id));
    }
    let count = kids.len() as i64;
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => count,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    save_new(&mut doc, output)
}

pub fn add_page_numbers(
    input: &Path,
    spec: &str,
    start: u32,
    format: &str,
    position: &str,
    margin: f32,
    font_size: f32,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    let mut doc = load_pdf(input)?;
    let count = doc.get_pages().len() as u32;
    let pages = if spec.trim().is_empty() {
        (1..=count).collect::<Vec<_>>()
    } else {
        parse_pages(spec, count)?
    };
    let ids: Vec<(u32, ObjectId)> = doc.get_pages().into_iter().collect();
    let mut number = start.max(1);
    for (num, id) in ids {
        check_cancel(cancel)?;
        if !pages.contains(&num) {
            continue;
        }
        let label = format
            .replace("{n}", &number.to_string())
            .replace("{p}", &num.to_string());
        stamp_label(&mut doc, id, &label, position, margin, font_size)?;
        number += 1;
    }
    save_new(&mut doc, output)
}

pub fn to_black_white(
    input: &Path,
    pure: bool,
    threshold: u8,
    dpi: u32,
    output: &Path,
    cancel: &AtomicBool,
) -> Result<PathBuf> {
    if !matches!(dpi, 150 | 200 | 300) {
        return Err(StfError::new("解析度只能是 150、200 或 300 DPI。"));
    }
    let max_edge = dpi.saturating_mul(12).max(800);
    let rendered = crate::preview::render_file(input, max_edge);
    if let Some(err) = rendered.error {
        return Err(StfError::new(err));
    }
    let mut images = Vec::new();
    let tmp = std::env::temp_dir().join(format!("stf-bw-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    for (i, page) in rendered.pages.iter().enumerate() {
        check_cancel(cancel)?;
        let mut gray = image::GrayImage::new(page.width, page.height);
        for y in 0..page.height {
            for x in 0..page.width {
                let i = ((y * page.width + x) * 4) as usize;
                let r = page.rgba[i] as u16;
                let g = page.rgba[i + 1] as u16;
                let b = page.rgba[i + 2] as u16;
                let v = ((r * 30 + g * 59 + b * 11) / 100) as u8;
                let out = if pure {
                    if v >= threshold { 255 } else { 0 }
                } else {
                    v
                };
                gray.put_pixel(x, y, image::Luma([out]));
            }
        }
        let path = tmp.join(format!("p{i}.png"));
        gray.save(&path).map_err(|_| StfError::new("無法寫入黑白頁面。"))?;
        images.push(path);
    }
    let result = images_to_pdf(&images, PageSize::Image, output, cancel);
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

fn page_box(size: PageSize, iw: u32, ih: u32) -> (f32, f32, f32, f32, f32, f32) {
    match size {
        PageSize::Image => (iw as f32, ih as f32, iw as f32, ih as f32, 0.0, 0.0),
        PageSize::A4Portrait | PageSize::A4Landscape => {
            let (pw, ph) = if matches!(size, PageSize::A4Landscape) {
                (842.0, 595.0)
            } else {
                (595.0, 842.0)
            };
            let scale = (pw / iw as f32).min(ph / ih as f32);
            let dw = iw as f32 * scale;
            let dh = ih as f32 * scale;
            (pw, ph, dw, dh, (pw - dw) / 2.0, (ph - dh) / 2.0)
        }
    }
}

fn stamp_label(
    doc: &mut Document,
    page_id: ObjectId,
    text: &str,
    position: &str,
    margin: f32,
    font_size: f32,
) -> Result<()> {
    let (img, w, h) = render_label(text, font_size)?;
    let mut jpeg = Vec::new();
    image::DynamicImage::ImageRgba8(img)
        .to_rgb8()
        .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
        .map_err(|_| StfError::new("無法產生頁碼。"))?;
    let image_id = doc.add_object(lopdf::Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => w as i64,
            "Height" => h as i64,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
            "Filter" => "DCTDecode",
        },
        jpeg,
    ));
    let media = page_media(doc, page_id);
    let (x, y) = place(position, media.0, media.1, w as f32, h as f32, margin);
    let stamp = format!("q {w} 0 0 {h} {x:.2} {y:.2} cm /StFNum Do Q\n");
    let stamp_id = doc.add_object(lopdf::Stream::new(dictionary! {}, stamp.into_bytes()));
    let existing = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|page| page.get(b"Contents").ok())
        .cloned();
    let page = doc
        .get_object_mut(page_id)
        .and_then(Object::as_dict_mut)
        .map_err(|_| StfError::new("無法寫入頁碼。"))?;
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
    xobjects.set("StFNum", image_id);
    resources.set("XObject", xobjects);
    page.set("Resources", resources);
    Ok(())
}

fn render_label(text: &str, font_size: f32) -> Result<(image::RgbaImage, u32, u32)> {
    let font = fontdue::Font::from_bytes(
        include_bytes!("../assets/NotoSansTC-Regular.otf") as &[u8],
        fontdue::FontSettings::default(),
    )
    .map_err(|_| StfError::new("無法載入頁碼字型。"))?;
    let size = font_size.clamp(8.0, 72.0);
    let mut glyphs = Vec::new();
    let mut width = 4i32;
    let mut height = size.ceil() as i32 + 6;
    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, size);
        width += metrics.advance_width.ceil() as i32;
        height = height.max(metrics.height as i32 + 6);
        glyphs.push((metrics, bitmap));
    }
    let width = width.max(8) as u32;
    let height = height.max(8) as u32;
    let mut img = image::RgbaImage::from_pixel(width, height, image::Rgba([255, 255, 255, 255]));
    let mut x = 2i32;
    for (metrics, bitmap) in glyphs {
        for gy in 0..metrics.height {
            for gx in 0..metrics.width {
                let alpha = bitmap[gy * metrics.width + gx];
                if alpha == 0 {
                    continue;
                }
                let px = x + metrics.xmin + gx as i32;
                let py = (height as i32 - 3) - metrics.height as i32 + gy as i32 - metrics.ymin;
                if px >= 0 && py >= 0 && (px as u32) < width && (py as u32) < height {
                    let v = 255 - alpha;
                    img.put_pixel(px as u32, py as u32, image::Rgba([v, v, v, 255]));
                }
            }
        }
        x += metrics.advance_width.ceil() as i32;
    }
    Ok((img, width, height))
}

fn place(position: &str, page_w: f32, page_h: f32, w: f32, h: f32, margin: f32) -> (f32, f32) {
    let m = margin.max(0.0);
    match position {
        "top-left" => (m, page_h - h - m),
        "top-center" => ((page_w - w) / 2.0, page_h - h - m),
        "top-right" => (page_w - w - m, page_h - h - m),
        "bottom-left" => (m, m),
        "bottom-right" => (page_w - w - m, m),
        _ => ((page_w - w) / 2.0, m),
    }
}

fn page_media(doc: &Document, page_id: ObjectId) -> (f32, f32) {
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
    ((num(&arr[2]) - num(&arr[0])).abs().max(1.0), (num(&arr[3]) - num(&arr[1])).abs().max(1.0))
}

pub(crate) fn reorder_pages(doc: &mut Document, order: &[u32]) -> Result<()> {
    let pages = doc.get_pages();
    if pages.len() != order.len() {
        return Ok(());
    }
    let mut ids = Vec::new();
    let mut sorted: Vec<(u32, ObjectId)> = pages.into_iter().collect();
    sorted.sort_by_key(|(n, _)| *n);
    for want in order {
        if let Some((_, id)) = sorted.iter().find(|(n, _)| n == want) {
            ids.push(*id);
        }
    }
    if ids.len() != order.len() {
        return Ok(());
    }
    let parent = doc
        .get_dictionary(ids[0])
        .ok()
        .and_then(|d| d.get(b"Parent").ok())
        .and_then(|o| o.as_reference().ok());
    if let Some(parent) = parent {
        if let Ok(dict) = doc.get_object_mut(parent).and_then(Object::as_dict_mut) {
            dict.set(
                "Kids",
                ids.into_iter().map(Object::Reference).collect::<Vec<_>>(),
            );
        }
    }
    Ok(())
}

pub(crate) fn load_pdf(path: &Path) -> Result<Document> {
    let bytes = std::fs::read(path).map_err(|_| StfError::new("無法讀取這個 PDF。"))?;
    if bytes.windows(8).any(|w| w == b"/Encrypt") {
        return Err(StfError::new("這個 PDF 有密碼，無法處理。"));
    }
    Document::load_mem(&bytes).map_err(|_| StfError::new("這個 PDF 已損壞，無法處理。"))
}

pub(crate) fn save_new(doc: &mut Document, desired: &Path) -> Result<PathBuf> {
    let dest = unique_path(desired);
    let tmp = dest.with_extension("pdf.stf-part");
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    doc.save(&tmp)
        .map_err(|_| StfError::new("無法寫入新的 PDF。"))?;
    if dest.exists() {
        let _ = std::fs::remove_file(&tmp);
        return Err(StfError::new("目標檔名已存在，沒有覆蓋原檔。"));
    }
    std::fs::rename(&tmp, &dest).map_err(|_| {
        let _ = std::fs::remove_file(&tmp);
        StfError::new("無法完成另存新檔。")
    })?;
    Ok(dest)
}

pub(crate) fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::SeqCst) {
        Err(StfError::new("已取消，沒有留下未完成的檔案。"))
    } else {
        Ok(())
    }
}

pub fn write_minimal_pdf(path: &Path, pages: u32) -> Result<()> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    for n in 1..=pages {
        let content = format!("BT /F1 24 Tf 72 720 Td (Page {n}) Tj ET");
        let content_id = doc.add_object(lopdf::Stream::new(dictionary! {}, content.into_bytes()));
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Contents" => content_id,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        });
        kids.push(Object::Reference(page_id));
    }
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => pages as i64,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    doc.save(path).map_err(|_| StfError::new("無法寫入測試 PDF。"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn cancel() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn page_range_and_invalid_range() {
        assert_eq!(parse_pages("1-3,5,8-10", 10).unwrap(), vec![1, 2, 3, 5, 8, 9, 10]);
        assert!(parse_pages("3-1", 10).is_err());
        assert!(parse_pages("11", 10).is_err());
        assert!(parse_pages("abc", 3).is_err());
    }

    #[test]
    fn merge_split_delete_rotate_keep_original() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("甲.pdf");
        let b = dir.path().join("乙.pdf");
        write_minimal_pdf(&a, 2).unwrap();
        write_minimal_pdf(&b, 1).unwrap();
        let before_a = std::fs::read(&a).unwrap();
        let before_b = std::fs::read(&b).unwrap();
        let merged = merge(&[a.clone(), b.clone()], &dir.path().join("合併.pdf"), &cancel()).unwrap();
        assert_eq!(page_count(&merged).unwrap(), 3);
        let extracted = extract(&merged, "3,1", &dir.path().join("擷取.pdf"), &cancel()).unwrap();
        assert_eq!(page_count(&extracted).unwrap(), 2);
        let parts = split_each(&a, "", dir.path(), &cancel()).unwrap();
        assert_eq!(parts.len(), 2);
        let kept = delete_pages(&a, "1", &dir.path().join("刪頁.pdf"), &cancel()).unwrap();
        assert_eq!(page_count(&kept).unwrap(), 1);
        assert!(delete_pages(&a, "1-2", &dir.path().join("全刪.pdf"), &cancel()).is_err());
        let rotated = rotate(&a, "2", 90, &dir.path().join("旋轉.pdf"), &cancel()).unwrap();
        let doc = load_pdf(&rotated).unwrap();
        let pages: Vec<_> = doc.get_pages().into_iter().collect();
        let page = doc.get_dictionary(pages[1].1).unwrap();
        assert_eq!(page.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
        assert_eq!(std::fs::read(&a).unwrap(), before_a);
        assert_eq!(std::fs::read(&b).unwrap(), before_b);
    }

    #[test]
    fn damaged_and_password_pdf_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("損壞.pdf");
        std::fs::write(&bad, b"not a pdf").unwrap();
        assert!(page_count(&bad).is_err());
        let locked = dir.path().join("密碼.pdf");
        std::fs::write(&locked, b"%PDF-1.4\n/Encrypt 1 0 R\n").unwrap();
        let err = page_count(&locked).unwrap_err();
        assert!(err.message.contains("密碼"));
    }

    #[test]
    fn cancel_leaves_no_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.pdf");
        let b = dir.path().join("b.pdf");
        write_minimal_pdf(&a, 1).unwrap();
        write_minimal_pdf(&b, 1).unwrap();
        let flag = AtomicBool::new(true);
        let dest = dir.path().join("取消.pdf");
        assert!(merge(&[a, b], &dest, &flag).is_err());
        assert!(!dest.exists());
        assert!(!dir.path().join("取消.pdf.stf-part").exists());
    }

    #[cfg(windows)]
    #[test]
    fn black_white_keeps_page_count() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("來源.pdf");
        write_minimal_pdf(&src, 2).unwrap();
        let before = std::fs::read(&src).unwrap();
        let out = to_black_white(&src, true, 128, 150, &dir.path().join("黑白.pdf"), &cancel()).unwrap();
        assert_eq!(page_count(&out).unwrap(), 2);
        assert_eq!(std::fs::read(&src).unwrap(), before);
    }

    #[test]
    fn images_and_page_numbers() {
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("圖.png");
        image::RgbImage::from_pixel(40, 20, image::Rgb([10, 20, 30]))
            .save(&img)
            .unwrap();
        let pdf = images_to_pdf(&[img], PageSize::A4Portrait, &dir.path().join("圖片.pdf"), &cancel()).unwrap();
        assert_eq!(page_count(&pdf).unwrap(), 1);
        let numbered = add_page_numbers(
            &pdf,
            "",
            1,
            "第{n}頁",
            "bottom-center",
            24.0,
            14.0,
            &dir.path().join("頁碼.pdf"),
            &cancel(),
        )
        .unwrap();
        assert_eq!(page_count(&numbered).unwrap(), 1);
        assert!(numbered.exists());
    }
}
