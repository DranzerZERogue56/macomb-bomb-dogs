//! Uploaded photos and documents (design §7 and §23).
//!
//! Every upload is treated as hostile: the first bytes must really be a
//! JPEG, PNG or WebP; it is decoded with size and memory limits; it is shrunk
//! to at most 1600 px; and it is saved as a brand-new JPEG. Re-encoding drops
//! everything hidden in the original (GPS location, camera details, scripts
//! smuggled into metadata). Files get random names; the visitor's file name
//! is never used.
use axum::body::Body;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use object_store::aws::AmazonS3Builder;
use object_store::{ClientOptions, ObjectStore, ObjectStoreExt, RetryConfig};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::io::ReaderStream;

pub const MAX_SIDE: u32 = 1600;

/// Where uploaded files live: a folder (one machine) or a shared S3-style
/// store such as Cloudflare R2 (several machines). Chosen by settings.
#[derive(Clone)]
pub enum MediaStore {
    Local(PathBuf),
    Shared(Arc<dyn ObjectStore>),
}

/// The store's own `Debug` may print its key, so this one never does.
impl std::fmt::Debug for MediaStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MediaStore::Local(dir) => f.debug_tuple("Local").field(dir).finish(),
            MediaStore::Shared(_) => f.write_str("Shared(..)"),
        }
    }
}

/// How to reach the shared store.
#[derive(Clone)]
pub struct SharedStore {
    pub endpoint: String,
    pub bucket: String,
    /// "auto" for Cloudflare R2.
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

impl std::fmt::Debug for SharedStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedStore")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("region", &self.region)
            .finish_non_exhaustive()
    }
}

/// Only names we made: 32 hex characters plus `.jpg` or `.pdf`.
pub fn valid_key(key: &str) -> bool {
    key.len() == 36
        && (key.ends_with(".jpg") || key.ends_with(".pdf"))
        && key.get(..32).is_some_and(|h| {
            h.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

pub fn new_key() -> String {
    format!("{}.jpg", hex::encode(crate::crypto::random_bytes::<16>()))
}

fn name(key: &str) -> Result<object_store::path::Path, String> {
    if !valid_key(key) {
        return Err("bad key".into());
    }
    Ok(object_store::path::Path::from(key))
}

impl MediaStore {
    /// `plain_http` is only for the stand-in on a developer's computer.
    pub fn shared(c: &SharedStore, plain_http: bool) -> Result<Self, String> {
        if !plain_http && !c.endpoint.starts_with("https://") {
            return Err("the shared store's address must start with https://".into());
        }
        let store = AmazonS3Builder::new()
            .with_endpoint(&c.endpoint)
            .with_bucket_name(&c.bucket)
            .with_region(&c.region)
            .with_access_key_id(&c.access_key_id)
            .with_secret_access_key(&c.secret_access_key)
            .with_client_options(
                ClientOptions::new()
                    .with_allow_http(plain_http)
                    .with_connect_timeout(Duration::from_secs(5))
                    .with_timeout(Duration::from_secs(30)),
            )
            // Give up well before a visitor would; the job queue retries saves.
            .with_retry(RetryConfig {
                max_retries: 2,
                retry_timeout: Duration::from_secs(10),
                ..RetryConfig::default()
            })
            .build()
            .map_err(|e| e.to_string())?;
        Ok(MediaStore::Shared(Arc::new(store)))
    }

    /// A half-written file is never served: the folder writes to a temporary
    /// name and renames; the shared store only shows finished uploads.
    pub async fn save(&self, key: &str, bytes: &[u8]) -> Result<(), String> {
        let object = name(key)?;
        match self {
            MediaStore::Local(dir) => {
                tokio::fs::create_dir_all(dir)
                    .await
                    .map_err(|e| e.to_string())?;
                let path = dir.join(key);
                let tmp = path.with_extension("part");
                tokio::fs::write(&tmp, bytes)
                    .await
                    .map_err(|e| e.to_string())?;
                tokio::fs::rename(&tmp, &path)
                    .await
                    .map_err(|e| e.to_string())
            }
            MediaStore::Shared(store) => store
                .put(&object, bytes.to_vec().into())
                .await
                .map(|_| ())
                .map_err(|e| e.to_string()),
        }
    }

    /// The whole file. `None`: there's no such file. `Err`: couldn't tell.
    pub async fn read(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        let object = name(key)?;
        match self {
            MediaStore::Local(dir) => match tokio::fs::read(dir.join(key)).await {
                Ok(b) => Ok(Some(b)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            },
            MediaStore::Shared(store) => match store.get(&object).await {
                Ok(r) => r
                    .bytes()
                    .await
                    .map(|b| Some(b.to_vec()))
                    .map_err(|e| e.to_string()),
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(e.to_string()),
            },
        }
    }

    /// The file ready to send a piece at a time, with its size.
    pub async fn open(&self, key: &str) -> Result<Option<(Body, u64)>, String> {
        let object = name(key)?;
        match self {
            MediaStore::Local(dir) => match tokio::fs::File::open(dir.join(key)).await {
                Ok(file) => {
                    let size = file.metadata().await.map_err(|e| e.to_string())?.len();
                    Ok(Some((Body::from_stream(ReaderStream::new(file)), size)))
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            },
            MediaStore::Shared(store) => match store.get(&object).await {
                Ok(r) => {
                    let size = r.meta.size;
                    Ok(Some((Body::from_stream(r.into_stream()), size)))
                }
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(e.to_string()),
            },
        }
    }

    /// Removing a file that's already gone is fine.
    pub async fn delete(&self, key: &str) -> Result<(), String> {
        let object = name(key)?;
        match self {
            MediaStore::Local(dir) => match tokio::fs::remove_file(dir.join(key)).await {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            },
            MediaStore::Shared(store) => match store.delete(&object).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
                Err(e) => Err(e.to_string()),
            },
        }
    }
}

pub fn new_pdf_key() -> String {
    format!("{}.pdf", hex::encode(crate::crypto::random_bytes::<16>()))
}

/// Starts and ends like a PDF. Quick enough to run while the person waits.
pub fn looks_like_pdf(bytes: &[u8]) -> bool {
    let tail = bytes
        .get(bytes.len().saturating_sub(1024)..)
        .unwrap_or_default();
    bytes.starts_with(b"%PDF-") && tail.windows(5).any(|w| w == b"%%EOF")
}

/// Refuses PDFs that openly carry scripts or start other programs. This is a
/// basic filter, not a virus scan: documents are only ever offered as
/// downloads, never shown inside the site.
pub fn check_pdf(bytes: &[u8]) -> Result<(), &'static str> {
    if !looks_like_pdf(bytes) {
        return Err("That file isn't a PDF.");
    }
    let plain = decoded_names(bytes);
    let has = |needle: &[u8]| plain.windows(needle.len()).any(|w| w == needle);
    if has(b"/JavaScript") || has(b"/Launch") {
        return Err(
            "That PDF contains scripts, so it can't be shared. Save it as a plain PDF and try again.",
        );
    }
    Ok(())
}

/// PDF lets any letter of a name be written as `#4A`; turn those back.
fn decoded_names(bytes: &[u8]) -> Vec<u8> {
    let hex = |b: u8| char::from(b).to_digit(16);
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some((&first, tail)) = rest.split_first() {
        if first == b'#'
            && let [a, b, after @ ..] = tail
            && let (Some(a), Some(b)) = (hex(*a), hex(*b))
            && let Ok(byte) = u8::try_from(a * 16 + b)
        {
            out.push(byte);
            rest = after;
            continue;
        }
        out.push(first);
        rest = tail;
    }
    out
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
    fn the_store_key_is_never_printed() {
        let c = SharedStore {
            endpoint: "https://store.example.invalid".into(),
            bucket: "b".into(),
            region: "auto".into(),
            access_key_id: "AKIDVISIBLE".into(),
            secret_access_key: "SUPERSECRET".into(),
        };
        let store = MediaStore::shared(&c, false).unwrap();
        let printed = format!("{c:?} {store:?}");
        assert!(!printed.contains("SUPERSECRET") && !printed.contains("AKIDVISIBLE"));
    }

    #[test]
    fn a_live_store_must_be_https() {
        let c = SharedStore {
            endpoint: "http://store.example.invalid".into(),
            bucket: "b".into(),
            region: "auto".into(),
            access_key_id: "a".into(),
            secret_access_key: "s".into(),
        };
        assert!(MediaStore::shared(&c, false).is_err());
    }

    #[test]
    fn keys() {
        assert!(valid_key(&new_key()));
        assert!(!valid_key("../../etc/passwd"));
        assert!(!valid_key("0123456789abcdef0123456789ABCDEF.jpg"));
        assert!(!valid_key("0123456789abcdef0123456789abcdef.png"));
    }

    #[test]
    fn pdfs_are_checked() {
        assert!(check_pdf(b"%PDF-1.7\n1 0 obj<<>>endobj\n%%EOF\n").is_ok());
        assert!(check_pdf(b"<html>%%EOF").is_err());
        assert!(check_pdf(b"%PDF-1.7 cut off").is_err());
        assert!(check_pdf(b"%PDF-1.7 /OpenAction<</S/JavaScript>> %%EOF").is_err());
        assert!(valid_key(&new_pdf_key()));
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
