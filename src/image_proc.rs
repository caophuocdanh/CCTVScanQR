use crate::scanner::decode_and_parse;
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

pub struct ProcessedImages {
    pub main_rel_path: String,
    pub thumb_rel_path: String,
    pub original_size: usize,
    pub compressed_size: usize,
}

pub fn load_image_with_exif(bytes: &[u8]) -> Result<DynamicImage, String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("Không thể đọc định dạng ảnh: {e}"))?;
    Ok(apply_exif_orientation(bytes, img))
}

fn apply_exif_orientation(bytes: &[u8], img: DynamicImage) -> DynamicImage {
    let mut cursor = Cursor::new(bytes);
    let Ok(exif_data) = exif::Reader::new().read_from_container(&mut cursor) else {
        return img;
    };
    let Some(field) = exif_data.get_field(exif::Tag::Orientation, exif::In::PRIMARY) else {
        return img;
    };
    match field.value.get_uint(0) {
        Some(2) => img.fliph(),
        Some(3) => img.rotate180(),
        Some(4) => img.flipv(),
        Some(5) => img.rotate90().fliph(),
        Some(6) => img.rotate90(),
        Some(7) => img.rotate270().fliph(),
        Some(8) => img.rotate270(),
        _ => img,
    }
}

fn encode_webp_bytes(img: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::WebP)
        .map_err(|e| format!("Lỗi nén WebP: {e}"))?;
    Ok(out.into_inner())
}

fn smart_resize(img: &DynamicImage, max_dim: u32) -> DynamicImage {
    let (w, h) = (img.width(), img.height());
    let longest = w.max(h);
    if longest <= max_dim || max_dim == 0 {
        return img.clone();
    }
    let scale = max_dim as f64 / longest as f64;
    let new_w = ((w as f64 * scale).round() as u32).max(1);
    let new_h = ((h as f64 * scale).round() as u32).max(1);
    img.resize_exact(new_w, new_h, FilterType::Lanczos3)
}

pub fn sanitize_folder_name(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let limited: String = trimmed.chars().take(60).collect();
    let final_name = limited.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if final_name.is_empty() {
        fallback.to_string()
    } else {
        final_name.to_string()
    }
}

pub fn process_and_save_image(
    raw_bytes: &[u8],
    images_root: &Path,
    customer_name: &str,
    project_name: &str,
    record_id: &str,
    sn: &str,
    brand: &str,
    max_dim: u32,
) -> Result<ProcessedImages, String> {
    let original_size = raw_bytes.len();
    let img = load_image_with_exif(raw_bytes)?;

    // Check if original was decodable so we can guarantee compressed output remains decodable
    let original_decodable = decode_and_parse(&img, brand).is_ok();

    let mut main_img = smart_resize(&img, max_dim);
    let mut main_bytes = encode_webp_bytes(&main_img)?;

    // Safety fallback: if resizing degraded a tiny 1D barcode, keep original resolution WebP
    if original_decodable {
        if let Ok(reloaded) = image::load_from_memory(&main_bytes) {
            if decode_and_parse(&reloaded, brand).is_err() {
                main_img = img.clone();
                main_bytes = encode_webp_bytes(&main_img)?;
            }
        }
    }

    let thumb_img = smart_resize(&main_img, 320);
    let thumb_bytes = encode_webp_bytes(&thumb_img)?;

    let safe_sn: String = sn
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(40)
        .collect();

    let cust_folder = sanitize_folder_name(customer_name, "khach_hang");
    let proj_folder = sanitize_folder_name(project_name, "cong_trinh");
    let rel_dir = PathBuf::from(&cust_folder).join(&proj_folder);
    let abs_dir = images_root.join(&rel_dir);
    fs::create_dir_all(&abs_dir)
        .map_err(|e| format!("Không thể tạo thư mục ảnh {}: {e}", abs_dir.display()))?;

    let main_name = format!("{record_id}_{safe_sn}.webp");
    let thumb_name = format!("{record_id}_{safe_sn}_thumb.webp");

    let main_abs_path = abs_dir.join(&main_name);
    let thumb_abs_path = abs_dir.join(&thumb_name);

    fs::write(&main_abs_path, &main_bytes)
        .map_err(|e| format!("Lỗi lưu ảnh chính: {e}"))?;
    fs::write(&thumb_abs_path, &thumb_bytes)
        .map_err(|e| format!("Lỗi lưu thumbnail: {e}"))?;

    let main_rel_path = format!("{cust_folder}/{proj_folder}/{main_name}");
    let thumb_rel_path = format!("{cust_folder}/{proj_folder}/{thumb_name}");

    Ok(ProcessedImages {
        main_rel_path,
        thumb_rel_path,
        original_size,
        compressed_size: main_bytes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Luma};
    use qrcode::QrCode;

    fn generate_qr_png_bytes(text: &str, scale: u32) -> Vec<u8> {
        let code = QrCode::new(text.as_bytes()).unwrap();
        let w = code.width() as u32;
        let quiet = 4u32;
        let dim = (w + quiet * 2) * scale;
        let mut img = ImageBuffer::<Luma<u8>, Vec<u8>>::from_pixel(dim, dim, Luma([255]));
        for y in 0..w {
            for x in 0..w {
                if code[(x as usize, y as usize)] == qrcode::Color::Dark {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            img.put_pixel(
                                (x + quiet) * scale + dx,
                                (y + quiet) * scale + dy,
                                Luma([0]),
                            );
                        }
                    }
                }
            }
        }
        let dyn_img = DynamicImage::ImageLuma8(img);
        let mut buf = Cursor::new(Vec::new());
        dyn_img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn test_image_compression_preserves_qr_decode() {
        let qr_payload = "{SN:9A0123456,SC:ABCD1234,PID:P12345}";
        // Generate a large 2400px-ish image to trigger smart resize (>1600px) + WebP compression
        let png_bytes = generate_qr_png_bytes(qr_payload, 60);
        let tmp_dir = std::env::temp_dir().join(format!("scanqr_img_test_{}", uuid::Uuid::new_v4()));
        let res = process_and_save_image(
            &png_bytes,
            &tmp_dir,
            "cust1",
            "proj1",
            "rec1",
            "9A0123456",
            "imou",
            1600,
        )
        .expect("process_and_save_image failed");

        let saved_main = tmp_dir.join(&res.main_rel_path);
        let saved_thumb = tmp_dir.join(&res.thumb_rel_path);
        assert!(saved_main.exists());
        assert!(saved_thumb.exists());

        let reloaded = image::open(&saved_main).unwrap();
        let decoded = decode_and_parse(&reloaded, "imou").expect("compressed image must still decode");
        assert_eq!(decoded.sn, "9A0123456");
        assert_eq!(decoded.sc.as_deref(), Some("ABCD1234"));
        assert_eq!(decoded.pid.as_deref(), Some("P12345"));

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
