use image::DynamicImage;
use rxing::common::HybridBinarizer;
use rxing::multi::{GenericMultipleBarcodeReader, MultipleBarcodeReader};
use rxing::{
    BarcodeFormat, BinaryBitmap, BufferedImageLuminanceSource, DecodeHints, MultiFormatReader,
    Reader,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParsedScan {
    pub brand: String,
    pub sn: String,
    pub sc: Option<String>,
    pub pid: Option<String>,
    pub raw_text: String,
    #[serde(default)]
    pub rotation: u16,
}

pub fn parse_imou_qr(qr_string: &str) -> Option<ParsedScan> {
    let trimmed = qr_string.trim().trim_start_matches('{').trim_end_matches('}');
    let items: Vec<&str> = trimmed.split(',').collect();
    if items.len() < 3 {
        return None;
    }

    let mut map = HashMap::new();
    for item in items {
        let (k, v) = item.split_once(':')?;
        map.insert(k.trim().to_uppercase(), v.trim().to_string());
    }

    let sn = map.get("SN")?.clone();
    let sc = map.get("SC")?.clone();
    let pid = map.get("PID")?.clone();
    if sn.is_empty() || sc.is_empty() || pid.is_empty() {
        return None;
    }

    Some(ParsedScan {
        brand: "imou".to_string(),
        sn,
        sc: Some(sc),
        pid: Some(pid),
        raw_text: qr_string.to_string(),
        rotation: 0,
    })
}

pub fn parse_barcode(raw: &str, brand: &str) -> Result<ParsedScan, String> {
    let content = raw.trim();
    if content.is_empty() {
        return Err("Nội dung Barcode rỗng.".to_string());
    }
    if ['{', '}', ':', ','].iter().any(|c| content.contains(*c)) {
        return Err("Nội dung Barcode không đúng định dạng (chứa ký tự QR IMOU).".to_string());
    }
    Ok(ParsedScan {
        brand: brand.to_string(),
        sn: content.to_string(),
        sc: None,
        pid: None,
        raw_text: raw.to_string(),
        rotation: 0,
    })
}

pub fn decode_and_parse(img: &DynamicImage, brand: &str) -> Result<ParsedScan, String> {
    let brand_norm = brand.trim().to_lowercase();
    if !["imou", "hik", "dahua"].contains(&brand_norm.as_str()) {
        return Err(format!("Thương hiệu không hợp lệ: {brand}"));
    }

    let mut hints = DecodeHints::default();
    hints.TryHarder = Some(true);

    let mut formats = HashSet::new();
    if brand_norm == "imou" {
        formats.insert(BarcodeFormat::QR_CODE);
    } else {
        formats.insert(BarcodeFormat::CODE_128);
        formats.insert(BarcodeFormat::CODE_39);
        formats.insert(BarcodeFormat::CODE_93);
        formats.insert(BarcodeFormat::EAN_13);
        formats.insert(BarcodeFormat::EAN_8);
        formats.insert(BarcodeFormat::UPC_A);
        formats.insert(BarcodeFormat::ITF);
        formats.insert(BarcodeFormat::DATA_MATRIX);
        formats.insert(BarcodeFormat::QR_CODE);
    }
    hints.PossibleFormats = Some(formats);

    let candidates: [(u16, DynamicImage); 4] = [
        (0, img.clone()),
        (90, img.rotate90()),
        (180, img.rotate180()),
        (270, img.rotate270()),
    ];

    let mut found_any_code = false;

    for (rot, candidate) in &candidates {
        // 1. Try multi-barcode detection first (handles labels with multiple QR/Barcodes)
        let source_multi = BufferedImageLuminanceSource::new(candidate.clone());
        let mut bitmap_multi = BinaryBitmap::new(HybridBinarizer::new(source_multi));
        let mut multi_reader = GenericMultipleBarcodeReader::new(MultiFormatReader::default());
        if let Ok(results) = multi_reader.decode_multiple_with_hints(&mut bitmap_multi, &mut hints) {
            for res in results {
                found_any_code = true;
                let text = res.getText().to_string();
                match brand_norm.as_str() {
                    "imou" => {
                        if let Some(mut parsed) = parse_imou_qr(&text) {
                            parsed.rotation = *rot;
                            return Ok(parsed);
                        }
                    }
                    "hik" | "dahua" => {
                        if let Ok(mut parsed) = parse_barcode(&text, &brand_norm) {
                            parsed.rotation = *rot;
                            return Ok(parsed);
                        }
                    }
                    _ => {}
                }
            }
        }

        // 2. Fallback to single-barcode reader
        let source = BufferedImageLuminanceSource::new(candidate.clone());
        let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
        let mut reader = MultiFormatReader::default();
        if let Ok(res) = reader.decode_with_hints(&mut bitmap, &mut hints) {
            found_any_code = true;
            let text = res.getText().to_string();
            match brand_norm.as_str() {
                "imou" => {
                    if let Some(mut parsed) = parse_imou_qr(&text) {
                        parsed.rotation = *rot;
                        return Ok(parsed);
                    }
                }
                "hik" | "dahua" => {
                    if let Ok(mut parsed) = parse_barcode(&text, &brand_norm) {
                        parsed.rotation = *rot;
                        return Ok(parsed);
                    }
                }
                _ => {}
            }
        }
    }

    if found_any_code {
        Err(if brand_norm == "imou" {
            "Tìm thấy mã nhưng không đúng định dạng QR IMOU {SN:...,SC:...,PID:...}.".to_string()
        } else {
            "Tìm thấy mã nhưng không đúng định dạng Barcode.".to_string()
        })
    } else {
        Err(if brand_norm == "imou" {
            "Không tìm thấy mã QR trong ảnh.".to_string()
        } else {
            "Không tìm thấy mã Barcode trong ảnh.".to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_imou_qr_valid() {
        let res = parse_imou_qr("{SN:8J12345,SC:L123ABCD,PID:IPC-A22EP}").unwrap();
        assert_eq!(res.sn, "8J12345");
        assert_eq!(res.sc.as_deref(), Some("L123ABCD"));
        assert_eq!(res.pid.as_deref(), Some("IPC-A22EP"));
    }

    #[test]
    fn test_parse_imou_qr_missing_key() {
        assert!(parse_imou_qr("{SN:8J12345,SC:L123ABCD}").is_none());
    }

    #[test]
    fn test_parse_barcode_valid_and_reject_imou_format() {
        let ok = parse_barcode("GD8397879", "hik").unwrap();
        assert_eq!(ok.sn, "GD8397879");
        assert!(parse_barcode("{SN:1,SC:2,PID:3}", "hik").is_err());
        assert!(parse_barcode("   ", "dahua").is_err());
    }
}
