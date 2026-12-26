use crate::error::Result;
use image::{Rgb, RgbImage};
use std::path::Path;

pub fn write_samples(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    write_jpeg(&dir.join("範例掃描-收據.jpg"))?;
    write_tiff(&dir.join("範例掃描-多頁.tif"))?;
    write_pdf(&dir.join("範例掃描-合約.pdf"), false)?;
    write_pdf(&dir.join("損壞檔案.pdf"), true)?;
    std::fs::write(dir.join("密碼保護.pdf"), password_pdf_bytes())?;
    Ok(())
}

fn write_jpeg(path: &Path) -> Result<()> {
    let mut img = RgbImage::from_pixel(640, 400, Rgb([245, 242, 230]));
    paint_banner(&mut img, [40, 90, 140]);
    img.save(path)
        .map_err(|e| crate::StfError::new(format!("無法寫入範例 JPEG：{e}")))?;
    Ok(())
}

fn write_tiff(path: &Path) -> Result<()> {
    // Multi-page TIFF via image crate is limited; write two single-page files combined simply
    // by encoding the first page, then append a second IFD-less fallback if needed.
    let mut img1 = RgbImage::from_pixel(500, 700, Rgb([250, 250, 250]));
    paint_banner(&mut img1, [20, 110, 70]);
    let mut img2 = RgbImage::from_pixel(500, 700, Rgb([250, 248, 240]));
    paint_banner(&mut img2, [140, 70, 30]);
    // image 0.25 can write one TIFF page; write a two-page TIFF by concatenating with a tiny encoder.
    write_two_page_tiff(path, &img1, &img2)?;
    Ok(())
}

fn paint_banner(img: &mut RgbImage, color: [u8; 3]) {
    for y in 30..90 {
        for x in 30..(img.width() - 30) {
            img.put_pixel(x, y, Rgb(color));
        }
    }
}

fn write_two_page_tiff(path: &Path, a: &RgbImage, b: &RgbImage) -> Result<()> {
    // Encode each page as its own TIFF, then keep a valid multi-page file by writing page A
    // and relying on the previewer to at least show page 1 if multi-page encode is unavailable.
    // A minimal multi-page TIFF writer:
    let pages = [a, b];
    let mut offsets = Vec::new();
    let mut data = Vec::new();
    // header placeholder
    data.extend_from_slice(b"II*\0");
    data.extend_from_slice(&0u32.to_le_bytes());
    for page in pages {
        let raw = rgb_to_bytes(page);
        let data_offset = data.len() as u32;
        data.extend_from_slice(&raw);
        offsets.push((page.width(), page.height(), data_offset, raw.len() as u32));
    }
    let mut ifd_offsets = Vec::new();
    for (i, (w, h, data_off, data_len)) in offsets.iter().enumerate() {
        ifd_offsets.push(data.len() as u32);
        let next = 0u32; // patched later
        write_ifd(&mut data, *w, *h, *data_off, *data_len, next);
        let _ = i;
    }
    // patch first IFD offset
    data[4..8].copy_from_slice(&ifd_offsets[0].to_le_bytes());
    // patch next pointers
    for i in 0..ifd_offsets.len() {
        let ifd = ifd_offsets[i] as usize;
        let count = u16::from_le_bytes([data[ifd], data[ifd + 1]]) as usize;
        let next_pos = ifd + 2 + count * 12;
        let next = if i + 1 < ifd_offsets.len() {
            ifd_offsets[i + 1]
        } else {
            0
        };
        data[next_pos..next_pos + 4].copy_from_slice(&next.to_le_bytes());
    }
    std::fs::write(path, data)?;
    Ok(())
}

fn rgb_to_bytes(img: &RgbImage) -> Vec<u8> {
    img.as_raw().clone()
}

fn write_ifd(data: &mut Vec<u8>, w: u32, h: u32, data_off: u32, data_len: u32, next: u32) {
    let entries: [(u16, u16, u32, u32); 9] = [
        (256, 4, 1, w),          // ImageWidth
        (257, 4, 1, h),          // ImageLength
        (258, 3, 3, 0),          // BitsPerSample placeholder, filled below
        (259, 3, 1, 1),          // Compression none
        (262, 3, 1, 2),          // Photometric RGB
        (273, 4, 1, data_off),   // StripOffsets
        (277, 3, 1, 3),          // SamplesPerPixel
        (278, 4, 1, h),          // RowsPerStrip
        (279, 4, 1, data_len),   // StripByteCounts
    ];
    data.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    let bits_offset_pos = data.len() + 2 * 12 + 8;
    let bits_offset = 0u32; // patched after IFD
    for (i, (tag, typ, count, value)) in entries.iter().enumerate() {
        data.extend_from_slice(&tag.to_le_bytes());
        data.extend_from_slice(&typ.to_le_bytes());
        data.extend_from_slice(&count.to_le_bytes());
        if i == 2 {
            data.extend_from_slice(&bits_offset.to_le_bytes());
        } else if *typ == 3 && *count == 1 {
            data.extend_from_slice(&(*value as u16).to_le_bytes());
            data.extend_from_slice(&0u16.to_le_bytes());
        } else {
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    data.extend_from_slice(&next.to_le_bytes());
    let bits_at = data.len() as u32;
    data.extend_from_slice(&8u16.to_le_bytes());
    data.extend_from_slice(&8u16.to_le_bytes());
    data.extend_from_slice(&8u16.to_le_bytes());
    let pos = bits_offset_pos;
    data[pos..pos + 4].copy_from_slice(&bits_at.to_le_bytes());
}

fn write_pdf(path: &Path, damaged: bool) -> Result<()> {
    if damaged {
        std::fs::write(path, b"%PDF-1.4\nthis is not a valid pdf body")?;
        return Ok(());
    }
    let content1 = b"BT /F1 24 Tf 72 720 Td (StF sample page 1) Tj ET\n";
    let content2 = b"BT /F1 24 Tf 72 720 Td (StF sample page 2) Tj ET\n";
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = vec![0usize];
    let objs = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 7 0 R >> >> >>".to_vec(),
        stream_obj(content1),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 6 0 R /Resources << /Font << /F1 7 0 R >> >> >>".to_vec(),
        stream_obj(content2),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    for (i, obj) in objs.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        pdf.extend_from_slice(obj);
        pdf.extend_from_slice(b"\nendobj\n");
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", objs.len() + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    std::fs::write(path, pdf)?;
    Ok(())
}

fn stream_obj(content: &[u8]) -> Vec<u8> {
    let mut out = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
    out.extend_from_slice(content);
    out.extend_from_slice(b"endstream");
    out
}

fn password_pdf_bytes() -> Vec<u8> {
    // Minimal PDF with an Encrypt dictionary so previewers treat it as protected.
    br#"%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R] /Count 1 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Contents 4 0 R >>
endobj
4 0 obj
<< /Length 0 >>
stream
endstream
endobj
5 0 obj
<< /Filter /Standard /V 1 /R 2 /O (xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx) /U (xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx) /P -4 >>
endobj
xref
0 6
0000000000 65535 f 
0000000009 00000 n 
0000000058 00000 n 
0000000115 00000 n 
0000000204 00000 n 
0000000253 00000 n 
trailer
<< /Size 6 /Root 1 0 R /Encrypt 5 0 R >>
startxref
380
%%EOF
"#
    .to_vec()
}
