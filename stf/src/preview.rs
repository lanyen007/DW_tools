use crate::error::{Result, StfError};
use image::{DynamicImage, GenericImageView, RgbaImage};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct PreviewPage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PreviewDoc {
    pub pages: Vec<PreviewPage>,
    pub error: Option<String>,
}

pub fn render_file(path: &Path, max_edge: u32) -> PreviewDoc {
    match render_file_inner(path, max_edge) {
        Ok(pages) if !pages.is_empty() => PreviewDoc { pages, error: None },
        Ok(_) => PreviewDoc {
            pages: Vec::new(),
            error: Some("這個檔案沒有可顯示的頁面。".into()),
        },
        Err(e) => PreviewDoc {
            pages: Vec::new(),
            error: Some(e.message),
        },
    }
}

fn render_file_inner(path: &Path, max_edge: u32) -> Result<Vec<PreviewPage>> {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name.ends_with(".pdf") {
        render_pdf(path, max_edge)
    } else if name.ends_with(".tif") || name.ends_with(".tiff") {
        render_tiff(path, max_edge)
    } else if name.ends_with(".jpg") || name.ends_with(".jpeg") || name.ends_with(".png") {
        let img = image::open(path).map_err(|_| StfError::new("這個影像檔已損壞，無法預覽。"))?;
        Ok(vec![to_page(img, max_edge)])
    } else {
        Err(StfError::new("這種檔案類型無法預覽。"))
    }
}

fn to_page(img: DynamicImage, max_edge: u32) -> PreviewPage {
    let (w, h) = img.dimensions();
    let scale = (max_edge as f32 / w.max(h) as f32).min(1.0);
    let nw = ((w as f32) * scale).max(1.0) as u32;
    let nh = ((h as f32) * scale).max(1.0) as u32;
    let resized = if nw != w || nh != h {
        img.resize(nw, nh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    PreviewPage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    }
}

fn render_tiff(path: &Path, max_edge: u32) -> Result<Vec<PreviewPage>> {
    let file = std::fs::File::open(path).map_err(|_| StfError::new("無法開啟 TIFF 檔。"))?;
    let mut decoder = tiff_decoder(file)?;
    let mut pages = Vec::new();
    loop {
        match decode_tiff_page(&mut decoder) {
            Ok(img) => pages.push(to_page(img, max_edge)),
            Err(_) => break,
        }
        if !decoder.more_images() {
            break;
        }
        if decoder.next_image().is_err() {
            break;
        }
        if pages.len() > 200 {
            break;
        }
    }
    if pages.is_empty() {
        return Err(StfError::new("這個 TIFF 檔已損壞，無法預覽。"));
    }
    Ok(pages)
}

fn tiff_decoder(file: std::fs::File) -> Result<tiff::decoder::Decoder<std::io::BufReader<std::fs::File>>> {
    tiff::decoder::Decoder::new(std::io::BufReader::new(file))
        .map_err(|_| StfError::new("這個 TIFF 檔已損壞，無法預覽。"))
}

fn decode_tiff_page(
    decoder: &mut tiff::decoder::Decoder<std::io::BufReader<std::fs::File>>,
) -> Result<DynamicImage> {
    let (w, h) = decoder
        .dimensions()
        .map_err(|_| StfError::new("這個 TIFF 檔已損壞，無法預覽。"))?;
    let img = decoder
        .read_image()
        .map_err(|_| StfError::new("這個 TIFF 檔已損壞，無法預覽。"))?;
    let dyn_img = match img {
        tiff::decoder::DecodingResult::U8(buf) => {
            if buf.len() == (w * h) as usize {
                DynamicImage::ImageLuma8(
                    image::GrayImage::from_raw(w, h, buf)
                        .ok_or_else(|| StfError::new("TIFF 頁面資料不完整。"))?,
                )
            } else if buf.len() == (w * h * 3) as usize {
                DynamicImage::ImageRgb8(
                    image::RgbImage::from_raw(w, h, buf)
                        .ok_or_else(|| StfError::new("TIFF 頁面資料不完整。"))?,
                )
            } else if buf.len() == (w * h * 4) as usize {
                DynamicImage::ImageRgba8(
                    RgbaImage::from_raw(w, h, buf)
                        .ok_or_else(|| StfError::new("TIFF 頁面資料不完整。"))?,
                )
            } else {
                return Err(StfError::new("不支援的 TIFF 色彩格式。"));
            }
        }
        _ => return Err(StfError::new("不支援的 TIFF 色彩格式。")),
    };
    Ok(dyn_img)
}

fn render_pdf(path: &Path, max_edge: u32) -> Result<Vec<PreviewPage>> {
    #[cfg(windows)]
    {
        render_pdf_windows(path, max_edge)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, max_edge);
        Err(StfError::new("PDF 預覽只能在 Windows 上使用。"))
    }
}

#[cfg(windows)]
fn render_pdf_windows(path: &Path, max_edge: u32) -> Result<Vec<PreviewPage>> {
    use windows::core::HSTRING;
    use windows::Data::Pdf::PdfDocument;
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::InMemoryRandomAccessStream;
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let path_h = HSTRING::from(path.to_string_lossy().as_ref());
    let file = StorageFile::GetFileFromPathAsync(&path_h)
        .and_then(|op| op.get())
        .map_err(|_| StfError::new("無法開啟 PDF。檔案可能已損壞。"))?;
    let doc = PdfDocument::LoadFromFileAsync(&file)
        .and_then(|op| op.get())
        .map_err(|e| {
            let msg = e.message().to_string().to_lowercase();
            if msg.contains("password") || msg.contains("密碼") {
                StfError::new("這個 PDF 有密碼保護，無法預覽。")
            } else {
                StfError::new("這個 PDF 已損壞或無法預覽。")
            }
        })?;
    let count = doc.PageCount().unwrap_or(0);
    if count == 0 {
        return Err(StfError::new("這個 PDF 沒有頁面。"));
    }
    let mut pages = Vec::new();
    for i in 0..count.min(50) {
        let page = doc
            .GetPage(i)
            .map_err(|_| StfError::new("無法讀取 PDF 頁面。"))?;
        let size = page.Size().unwrap_or(windows::Foundation::Size {
            Width: 800.0,
            Height: 1100.0,
        });
        let scale = (max_edge as f32 / size.Width.max(size.Height)).min(2.0);
        let dest_w = (size.Width * scale).max(1.0) as u32;
        let dest_h = (size.Height * scale).max(1.0) as u32;
        let stream = InMemoryRandomAccessStream::new()
            .map_err(|_| StfError::new("無法建立預覽緩衝。"))?;
        let options = windows::Data::Pdf::PdfPageRenderOptions::new()
            .map_err(|_| StfError::new("無法建立 PDF 預覽選項。"))?;
        let _ = options.SetDestinationWidth(dest_w);
        let _ = options.SetDestinationHeight(dest_h);
        page.RenderWithOptionsToStreamAsync(&stream, &options)
            .and_then(|op| op.get())
            .map_err(|_| StfError::new("無法轉成 PDF 預覽圖。"))?;
        let page_img = decode_stream_image(&stream)?;
        pages.push(to_page(page_img, max_edge));
    }
    Ok(pages)
}

#[cfg(windows)]
fn decode_stream_image(
    stream: &windows::Storage::Streams::InMemoryRandomAccessStream,
) -> Result<DynamicImage> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Storage::Streams::DataReader;
    stream.Seek(0).ok();
    let decoder = BitmapDecoder::CreateAsync(stream)
        .and_then(|op| op.get())
        .map_err(|_| StfError::new("無法讀取 PDF 預覽圖。"))?;
    let bitmap = decoder
        .GetSoftwareBitmapAsync()
        .and_then(|op| op.get())
        .map_err(|_| StfError::new("無法讀取 PDF 預覽圖。"))?;
    let converted = windows::Graphics::Imaging::SoftwareBitmap::Convert(
        &bitmap,
        windows::Graphics::Imaging::BitmapPixelFormat::Rgba8,
    )
    .map_err(|_| StfError::new("無法轉換 PDF 預覽圖。"))?;
    let width = converted.PixelWidth().unwrap_or(0) as u32;
    let height = converted.PixelHeight().unwrap_or(0) as u32;
    let buffer = converted
        .LockBuffer(windows::Graphics::Imaging::BitmapBufferAccessMode::Read)
        .map_err(|_| StfError::new("無法讀取 PDF 預覽圖。"))?;
    let reference = buffer
        .CreateReference()
        .map_err(|_| StfError::new("無法讀取 PDF 預覽圖。"))?;
    let reader = DataReader::FromBuffer(&reference)
        .map_err(|_| StfError::new("無法讀取 PDF 預覽圖。"))?;
    let mut bytes = vec![0u8; (width * height * 4) as usize];
    reader
        .ReadBytes(&mut bytes)
        .map_err(|_| StfError::new("無法讀取 PDF 預覽圖。"))?;
    let img = RgbaImage::from_raw(width, height, bytes)
        .ok_or_else(|| StfError::new("PDF 預覽圖尺寸不正確。"))?;
    Ok(DynamicImage::ImageRgba8(img))
}

// Keep image crate linked for callers that inspect pages.
#[allow(dead_code)]
fn _rgba_len(page: &PreviewPage) -> usize {
    page.rgba.len()
}
