use crate::db::ScanRecord;
use image::ImageFormat;
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Image as XlsxImage, Workbook, Worksheet};
use std::fs;
use std::io::Cursor;
use std::path::Path;

fn load_xlsx_image(images_root: &Path, rec: &ScanRecord) -> Option<XlsxImage> {
    let rel = rec.thumbnail_path.as_deref().or(rec.image_path.as_deref())?;
    let abs = images_root.join(rel);
    let raw_bytes = fs::read(abs).ok()?;
    let dyn_img = image::load_from_memory(&raw_bytes).ok()?;
    let thumb = dyn_img.thumbnail(96, 96);
    let mut png_buf = Cursor::new(Vec::new());
    thumb.write_to(&mut png_buf, ImageFormat::Png).ok()?;
    XlsxImage::new_from_buffer(&png_buf.into_inner()).ok()
}

fn insert_cell_image(worksheet: &mut Worksheet, row: u32, col: u16, img: XlsxImage) {
    let _ = worksheet.set_row_height(row, 76.0);
    let fitted = img.set_scale_to_size(92, 92, true);
    let _ = worksheet.insert_image_with_offset(row, col, &fitted, 4, 4);
}

pub fn export_project_excel(
    title: &str,
    records: &[ScanRecord],
    images_root: &Path,
) -> Result<Vec<u8>, String> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name("ScanData")
        .map_err(|e| format!("Lỗi đặt tên sheet: {e}"))?;

    let headers = [
        "No.",
        "Brand",
        "Serial Number",
        "Security Code",
        "PID",
        "Note",
        "Source",
        "Image",
        "Timestamp",
    ];

    let title_fmt = Format::new()
        .set_bold()
        .set_font_size(15)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_background_color(Color::RGB(0xD9D9D9));

    let header_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x1877F2))
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::Center);

    let cell_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::VerticalCenter);

    worksheet
        .merge_range(0, 0, 0, (headers.len() - 1) as u16, title, &title_fmt)
        .map_err(|e| format!("Lỗi ghi tiêu đề Excel: {e}"))?;
    worksheet
        .set_row_height(0, 28.0)
        .map_err(|e| format!("Lỗi set chiều cao hàng: {e}"))?;

    let mut max_widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    let img_col: u16 = 7;

    for (col_idx, h) in headers.iter().enumerate() {
        worksheet
            .write_string_with_format(1, col_idx as u16, *h, &header_fmt)
            .map_err(|e| format!("Lỗi ghi header: {e}"))?;
    }

    for (row_offset, rec) in records.iter().enumerate() {
        let row = (row_offset + 2) as u32;
        let stt_str = rec.stt.to_string();
        let brand_up = rec.brand.to_uppercase();
        let sc = rec.sc.as_deref().unwrap_or("");
        let pid = rec.pid.as_deref().unwrap_or("");
        let loaded_img = load_xlsx_image(images_root, rec);
        let img_text = if loaded_img.is_some() { "" } else { "Không có ảnh" };

        let cols = [
            stt_str.as_str(),
            brand_up.as_str(),
            rec.sn.as_str(),
            sc,
            pid,
            rec.note.as_str(),
            rec.source_type.as_str(),
            img_text,
            rec.scanned_at.as_str(),
        ];

        for (c_idx, val) in cols.iter().enumerate() {
            if c_idx == 0 {
                worksheet
                    .write_number_with_format(row, c_idx as u16, rec.stt as f64, &cell_fmt)
                    .map_err(|e| format!("Lỗi ghi cell: {e}"))?;
            } else {
                worksheet
                    .write_string_with_format(row, c_idx as u16, *val, &cell_fmt)
                    .map_err(|e| format!("Lỗi ghi cell: {e}"))?;
            }
            max_widths[c_idx] = max_widths[c_idx].max(val.chars().count());
        }

        if let Some(img) = loaded_img {
            insert_cell_image(worksheet, row, img_col, img);
        }
    }

    for (c_idx, w) in max_widths.iter().enumerate() {
        let width = if c_idx == img_col as usize {
            15.0
        } else {
            (*w as f64 + 4.0).min(60.0)
        };
        worksheet
            .set_column_width(c_idx as u16, width)
            .map_err(|e| format!("Lỗi set width cột: {e}"))?;
    }

    workbook
        .save_to_buffer()
        .map_err(|e| format!("Lỗi xuất buffer Excel: {e}"))
}

pub fn export_customer_excel(
    title: &str,
    records: &[(String, ScanRecord)],
    images_root: &Path,
) -> Result<Vec<u8>, String> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    worksheet
        .set_name("CustomerScanData")
        .map_err(|e| format!("Lỗi đặt tên sheet: {e}"))?;

    let headers = [
        "No.",
        "Project",
        "Brand",
        "Serial Number",
        "Security Code",
        "PID",
        "Note",
        "Source",
        "Image",
        "Timestamp",
    ];

    let title_fmt = Format::new()
        .set_bold()
        .set_font_size(15)
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
        .set_background_color(Color::RGB(0xD9D9D9));

    let header_fmt = Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x1877F2))
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::Center);

    let cell_fmt = Format::new()
        .set_border(FormatBorder::Thin)
        .set_align(FormatAlign::VerticalCenter);

    worksheet
        .merge_range(0, 0, 0, (headers.len() - 1) as u16, title, &title_fmt)
        .map_err(|e| format!("Lỗi ghi tiêu đề Excel: {e}"))?;
    worksheet
        .set_row_height(0, 28.0)
        .map_err(|e| format!("Lỗi set chiều cao hàng: {e}"))?;

    let mut max_widths: Vec<usize> = headers.iter().map(|h| h.len()).collect();
    let img_col: u16 = 8;

    for (col_idx, h) in headers.iter().enumerate() {
        worksheet
            .write_string_with_format(1, col_idx as u16, *h, &header_fmt)
            .map_err(|e| format!("Lỗi ghi header: {e}"))?;
    }

    for (row_offset, (proj_name, rec)) in records.iter().enumerate() {
        let row = (row_offset + 2) as u32;
        let stt_str = rec.stt.to_string();
        let brand_up = rec.brand.to_uppercase();
        let sc = rec.sc.as_deref().unwrap_or("");
        let pid = rec.pid.as_deref().unwrap_or("");
        let loaded_img = load_xlsx_image(images_root, rec);
        let img_text = if loaded_img.is_some() { "" } else { "Không có ảnh" };

        let cols = [
            stt_str.as_str(),
            proj_name.as_str(),
            brand_up.as_str(),
            rec.sn.as_str(),
            sc,
            pid,
            rec.note.as_str(),
            rec.source_type.as_str(),
            img_text,
            rec.scanned_at.as_str(),
        ];

        for (c_idx, val) in cols.iter().enumerate() {
            if c_idx == 0 {
                worksheet
                    .write_number_with_format(row, c_idx as u16, rec.stt as f64, &cell_fmt)
                    .map_err(|e| format!("Lỗi ghi cell: {e}"))?;
            } else {
                worksheet
                    .write_string_with_format(row, c_idx as u16, *val, &cell_fmt)
                    .map_err(|e| format!("Lỗi ghi cell: {e}"))?;
            }
            max_widths[c_idx] = max_widths[c_idx].max(val.chars().count());
        }

        if let Some(img) = loaded_img {
            insert_cell_image(worksheet, row, img_col, img);
        }
    }

    for (c_idx, w) in max_widths.iter().enumerate() {
        let width = if c_idx == img_col as usize {
            15.0
        } else {
            (*w as f64 + 4.0).min(60.0)
        };
        worksheet
            .set_column_width(c_idx as u16, width)
            .map_err(|e| format!("Lỗi set width cột: {e}"))?;
    }

    workbook
        .save_to_buffer()
        .map_err(|e| format!("Lỗi xuất buffer Excel: {e}"))
}
