use base64::{Engine, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use std::{
    borrow::Cow,
    fs::File,
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
};

const MAX_FILE: usize = 16 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;
const WIDTH: u32 = 320;
const HEIGHT: u32 = 200;
// Normalized RGBA8 needs at most 256 kB of pixels plus PNG framing.
const MAX_BASE64: usize = 512 * 1024;

#[derive(Clone, PartialEq)]
pub struct Artwork(Arc<Picture>);

#[derive(PartialEq)]
struct Picture {
    png: String,
    width: usize,
    height: usize,
    pixels: Vec<u32>,
}

impl std::fmt::Debug for Artwork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Artwork")
            .field("width", &self.width())
            .field("height", &self.height())
            .finish_non_exhaustive()
    }
}

impl Artwork {
    pub fn load(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > MAX_FILE {
            return Err("Image exceeds 16 MiB".into());
        }
        let format = image::guess_format(&bytes).map_err(|e| e.to_string())?;
        if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
            return Err("Expected PNG or JPEG".into());
        }
        let image = decode(&bytes, format, MAX_SIDE, MAX_SIDE)?;
        let small = if image.width() > WIDTH || image.height() > HEIGHT {
            image.thumbnail(WIDTH, HEIGHT)
        } else {
            image
        };
        Self::normalize(small)
    }

    fn normalize(image: DynamicImage) -> Result<Self, String> {
        let rgba = image.into_rgba8();
        let mut png = Cursor::new(Vec::new());
        rgba.write_to(&mut png, ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let pixels = rgba
            .pixels()
            .map(|pixel| {
                let [r, g, b, a] = pixel.0.map(u32::from);
                let blend = |v, bg| (v * a + bg * (255 - a) + 127) / 255;
                (blend(r, 0x10) << 16) | (blend(g, 0x15) << 8) | blend(b, 0x1e)
            })
            .collect();
        Ok(Self(Arc::new(Picture {
            png: STANDARD.encode(png.into_inner()),
            width: rgba.width() as usize,
            height: rgba.height() as usize,
            pixels,
        })))
    }

    pub fn pixels(&self) -> &[u32] {
        &self.0.pixels
    }
    pub fn width(&self) -> usize {
        self.0.width
    }
    pub fn height(&self) -> usize {
        self.0.height
    }
}

fn decode(
    bytes: &[u8],
    format: ImageFormat,
    width: u32,
    height: u32,
) -> Result<DynamicImage, String> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(u64::from(width) * u64::from(height) * 8 + 4 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader.decode().map_err(|e| e.to_string())
}

impl Serialize for Artwork {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0.png)
    }
}

impl<'de> Deserialize<'de> for Artwork {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = Cow::<str>::deserialize(deserializer)?;
        if text.len() > MAX_BASE64 {
            return Err(D::Error::custom("Embedded artwork too large"));
        }
        let bytes = STANDARD.decode(text.as_bytes()).map_err(D::Error::custom)?;
        let image = decode(&bytes, ImageFormat::Png, WIDTH, HEIGHT).map_err(D::Error::custom)?;
        Self::normalize(image).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{RgbImage, Rgba, RgbaImage};

    // SPEC.md §5 – Egna bilder och taggar i biblioteket
    #[test]
    fn jpeg_is_fitted_and_embedded_as_standalone_png() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        RgbImage::new(800, 200).save(&path).unwrap();
        let art = Artwork::load(&path).unwrap();
        assert_eq!((art.width(), art.height()), (320, 80));
        dir.close().unwrap();
        let text = serde_json::to_value(&art).unwrap();
        let bytes = STANDARD.decode(text.as_str().unwrap()).unwrap();
        assert_eq!(image::guess_format(&bytes).unwrap(), ImageFormat::Png);
        assert_eq!(serde_json::from_value::<Artwork>(text).unwrap(), art);
    }

    // SPEC.md §5 – Egna bilder och taggar i biblioteket
    #[test]
    fn transparent_png_uses_library_background_and_retains_aspect_ratio() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tall.png");
        RgbaImage::from_pixel(100, 400, Rgba([255, 0, 0, 0]))
            .save(&path)
            .unwrap();
        let art = Artwork::load(&path).unwrap();
        assert_eq!((art.width(), art.height()), (50, 200));
        assert_eq!(art.pixels(), vec![0x10151e; 50 * 200]);
    }

    // SPEC.md §5 – Egna bilder och taggar i biblioteket
    #[test]
    fn rejects_invalid_or_oversized_imports_and_embedded_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.png");
        RgbImage::new(4097, 1).save(&path).unwrap();
        assert!(Artwork::load(&path).is_err());
        RgbImage::new(321, 1).save(&path).unwrap();
        let png = STANDARD.encode(std::fs::read(&path).unwrap());
        for bad in [png, "%%%".to_string(), STANDARD.encode(b"bad PNG")] {
            assert!(serde_json::from_value::<Artwork>(bad.into()).is_err());
        }
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(MAX_FILE as u64 + 1)
            .unwrap();
        assert!(Artwork::load(&path).is_err());
    }
}
