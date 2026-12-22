//! Team photos (design §7, Phase 3 decision "local now, R2 later").
//!
//! Every upload is treated as hostile: the first bytes must really be a
//! JPEG, PNG or WebP; it is decoded with size and memory limits; it is shrunk
//! to at most 1600 px; and it is saved as a brand-new JPEG. Re-encoding drops
//! everything hidden in the original (GPS location, camera details, scripts
//! smuggled into metadata). Files get random names; the visitor's file name
//! is never used.
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;
use std::path::PathBuf;

pub const MAX_SIDE: u32 = 1600;

/// Where photo files live. Only `Local` exists now; Cloudflare R2 is added
/// in Phase 5 as a second kind, chosen by settings.
#[derive(Debug, Clone)]
pub enum MediaStore {
    Local(PathBuf),
}

/// Only names we made: 32 hex characters plus `.jpg`.
pub fn valid_key(key: &str) -> bool {
    key.len() == 36
        && key.ends_with(".jpg")
        && key.get(..32).is_some_and(|h| {
            h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

pub fn new_key() -> String {
    format!("{}.jpg", hex::encode(crate::crypto::random_bytes::<16>()))
}

impl MediaStore {
    fn path(&self, key: &str) -> Option<PathBuf> {
        if !valid_key(key) {
            return None;
        }
        match self {
            MediaStore::Local(dir) => Some(dir.join(key)),
        }
    }

    /// Writes to a temporary name first, then renames, so a half-written
    /// file is never served.
    pub async fn save(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let path = self.path(key).ok_or("bad key")?;
        let MediaStore::Local(dir) = self;
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| e.to_string())?;
        let tmp = path.with_extension("part");
        tokio::fs::write(&tmp, bytes)
            .await
            .map_err(|e| e.to_string())?;
        tokio::fs::rename(&tmp, &path)
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn read(&self, key: &str) -> Option<Vec<u8>> {
        tokio::fs::read(self.path(key)?).await.ok()
    }

    pub async fn delete(&self, key: &str) -> Result<(), String> {
        let path = self.path(key).ok_or("bad key")?;
        match tokio::fs::remove_file(path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// What the first bytes say the file is.
pub fn sniff(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some(ImageFormat::Png)
    } else if bytes.len() >= 12
        && bytes.get(..4) == Some(b"RIFF")
        && bytes.get(8..12) == Some(b"WEBP")
    {
        Some(ImageFormat::WebP)
    } else {
        None
    }
}

pub struct Processed {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Decodes, straightens, shrinks and re-encodes a photo. Slow and
/// memory-hungry: run it on the blocking pool, a couple at a time.
pub fn process(bytes: &[u8], claimed: ImageFormat) -> Result<Processed, &'static str> {
    let format = sniff(bytes).ok_or("That file isn't a JPEG, PNG or WebP photo.")?;
    if format != claimed {
        return Err("The file's contents don't match its type.");
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8000);
    limits.max_image_height = Some(8000);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|_| "That photo couldn't be read.")?;
    let orientation = decoder
        .orientation()
        .map_err(|_| "That photo couldn't be read.")?;
    let mut img = DynamicImage::from_decoder(decoder)
        .map_err(|_| "That photo couldn't be read, or is too large (8000 px at most).")?;
    img.apply_orientation(orientation);
    if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        img = img.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Triangle);
    }
    let rgb = DynamicImage::ImageRgb8(img.to_rgb8());
    let mut jpeg = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 82);
    rgb.write_with_encoder(encoder)
        .map_err(|_| "That photo couldn't be saved.")?;
    Ok(Processed {
        jpeg,
        width: rgb.width(),
        height: rgb.height(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            w,
            h,
            image::Rgba([200, 150, 20, 255]),
        ));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn keys() {
        assert!(valid_key(&new_key()));
        assert!(!valid_key("../../etc/passwd"));
        assert!(!valid_key("0123456789abcdef0123456789ABCDEF.jpg"));
        assert!(!valid_key("0123456789abcdef0123456789abcdef.png"));
    }

    #[test]
    fn photos_are_checked_shrunk_and_reencoded() {
        let big = png(3200, 1000);
        let out = process(&big, ImageFormat::Png).unwrap();
        assert_eq!((out.width, out.height), (1600, 500));
        assert_eq!(sniff(&out.jpeg), Some(ImageFormat::Jpeg));
        assert!(
            process(&big, ImageFormat::Jpeg).is_err(),
            "type must match contents"
        );
        assert!(process(b"<svg onload=alert(1)>", ImageFormat::Png).is_err());
        let mut broken = big.clone();
        broken.truncate(200);
        assert!(process(&broken, ImageFormat::Png).is_err());
    }
}
