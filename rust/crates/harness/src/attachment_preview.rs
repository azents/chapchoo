//! Bounded still-image derivative work from a retained original.

use crate::{AttachmentRasterFormat, OpenAttachmentFile};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits};
use std::{
    fmt,
    io::{self, Cursor, Write},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

const INPUT_BYTES: usize = 25 * 1024 * 1024;
const MAX_EDGE: u32 = 8192;
const MAX_PIXELS: u64 = 12 * 1024 * 1024;
const DECODE_BYTES: u64 = 128 * 1024 * 1024;
const PREVIEW_EDGE: u32 = 384;
const OUTPUT_BYTES: usize = 640 * 1024;
const DEADLINE: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum AttachmentPreviewError {
    #[error("Could not verify the original file during preview generation")]
    Source(#[source] io::Error),
    #[error("The image exceeds a preview work limit")]
    Budget,
    #[error("The image could not produce a verified preview")]
    InvalidRaster,
    #[error("Preview worker capacity is unavailable")]
    Busy,
    #[error("The preview deadline elapsed")]
    Deadline,
    #[error("The preview worker did not finish normally")]
    Worker,
}

/// Only re-encoded PNG bytes, with no original metadata or source body.
pub struct AttachmentPreview(Vec<u8>);
impl fmt::Debug for AttachmentPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachmentPreview([REDACTED])")
    }
}
impl AttachmentPreview {
    pub fn into_png(self) -> Vec<u8> {
        self.0
    }
}

/// The composition owner shares one pool across its attachment preparations.
#[derive(Debug, Clone)]
pub struct AttachmentPreviewWorkers(Arc<Semaphore>);

impl Default for AttachmentPreviewWorkers {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(2)))
    }
}

impl AttachmentPreviewWorkers {
    /// Returns the same original descriptor. Only unrecognized formats return
    /// `None`; a failed decode of a recognized signature is a separate error.
    pub async fn prepare(
        &self,
        original: OpenAttachmentFile,
    ) -> Result<(OpenAttachmentFile, Option<AttachmentPreview>), AttachmentPreviewError> {
        let permit = self
            .0
            .clone()
            .try_acquire_owned()
            .map_err(|_| AttachmentPreviewError::Busy)?;
        let cutoff = Instant::now() + DEADLINE;
        tokio::time::timeout(
            DEADLINE,
            tokio::task::spawn_blocking(move || {
                // Waiter cancellation does not make an active decoder stop.
                let _permit = permit;
                let preview = derive_preview(&original, cutoff)?;
                check_deadline(cutoff)?;
                Ok((original, preview))
            }),
        )
        .await
        .map_err(|_| AttachmentPreviewError::Deadline)?
        .map_err(|_| AttachmentPreviewError::Worker)?
    }
}

fn check_deadline(cutoff: Instant) -> Result<(), AttachmentPreviewError> {
    if Instant::now() >= cutoff {
        Err(AttachmentPreviewError::Deadline)
    } else {
        Ok(())
    }
}

fn derive_preview(
    original: &OpenAttachmentFile,
    cutoff: Instant,
) -> Result<Option<AttachmentPreview>, AttachmentPreviewError> {
    check_deadline(cutoff)?;
    let Some(format) = original
        .raster_format()
        .map_err(AttachmentPreviewError::Source)?
    else {
        return Ok(None);
    };
    if original.size_bytes() > INPUT_BYTES as u64 {
        return Err(AttachmentPreviewError::Budget);
    }
    let bytes = original
        .read_bounded(INPUT_BYTES)
        .map_err(AttachmentPreviewError::Source)?;
    let format = match format {
        AttachmentRasterFormat::Jpeg => ImageFormat::Jpeg,
        AttachmentRasterFormat::Png => ImageFormat::Png,
        AttachmentRasterFormat::WebP => ImageFormat::WebP,
        AttachmentRasterFormat::Gif => ImageFormat::Gif,
    };
    check_deadline(cutoff)?;
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(DECODE_BYTES);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(AttachmentPreviewError::Budget);
    }
    limits
        .reserve(decoder.total_bytes())
        .map_err(decode_error)?;
    decoder.set_limits(limits).map_err(decode_error)?;
    check_deadline(cutoff)?;
    // The static decoder reads one image; never enumerate animation frames.
    let decoded = DynamicImage::from_decoder(decoder).map_err(decode_error)?;
    check_deadline(cutoff)?;
    let still = decoded.thumbnail(PREVIEW_EDGE, PREVIEW_EDGE).into_rgba8();
    let mut output = Output(Vec::new());
    image::codecs::png::PngEncoder::new(&mut output)
        .write_image(
            still.as_raw(),
            still.width(),
            still.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|_| AttachmentPreviewError::InvalidRaster)?;
    check_deadline(cutoff)?;
    let mut verifier = ImageReader::with_format(Cursor::new(&output.0), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(PREVIEW_EDGE);
    limits.max_image_height = Some(PREVIEW_EDGE);
    limits.max_alloc = Some(4 * 1024 * 1024);
    verifier.limits(limits);
    let verified = verifier.decode().map_err(decode_error)?.into_rgba8();
    if verified != still {
        return Err(AttachmentPreviewError::InvalidRaster);
    }
    original
        .check_unchanged()
        .map_err(AttachmentPreviewError::Source)?;
    Ok(Some(AttachmentPreview(output.0)))
}

fn decode_error(error: image::ImageError) -> AttachmentPreviewError {
    if matches!(error, image::ImageError::Limits(_)) {
        AttachmentPreviewError::Budget
    } else {
        AttachmentPreviewError::InvalidRaster
    }
}

struct Output(Vec<u8>);
impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > OUTPUT_BYTES.saturating_sub(self.0.len()) {
            return Err(io::Error::other("PNG preview exceeds output limit"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AttachmentDirectory;
    use std::{error::Error, fs};

    #[tokio::test]
    async fn all_four_formats_yield_bounded_png_from_the_retained_descriptor()
    -> Result<(), Box<dyn Error>> {
        let fixture = tempfile::tempdir()?;
        let root = AttachmentDirectory::from_authorized_directory(fs::File::open(fixture.path())?)?;
        let workers = AttachmentPreviewWorkers::default();
        let original = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            800,
            400,
            image::Rgb([231, 37, 11]),
        ));
        for format in [
            ImageFormat::Jpeg,
            ImageFormat::Png,
            ImageFormat::WebP,
            ImageFormat::Gif,
        ] {
            let mut bytes = Cursor::new(Vec::new());
            original.write_to(&mut bytes, format)?;
            fs::write(fixture.path().join("source.txt"), bytes.get_ref())?;
            let file = root.open_regular("source.txt")?;
            let (source, preview) = workers.prepare(file).await?;
            let png = preview.ok_or("missing derivative")?.into_png();
            let verified = image::load_from_memory_with_format(&png, ImageFormat::Png)?;
            assert_eq!((verified.width(), verified.height()), (384, 192));
            assert!(png.len() <= OUTPUT_BYTES);
            source.check_unchanged()?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn distinguishes_cards_damage_budget_and_capacity() -> Result<(), Box<dyn Error>> {
        let fixture = tempfile::tempdir()?;
        let root = AttachmentDirectory::from_authorized_directory(fs::File::open(fixture.path())?)?;
        let workers = AttachmentPreviewWorkers::default();
        fs::write(fixture.path().join("card.png"), b"document")?;
        fs::write(fixture.path().join("damage"), b"\x89PNG\r\n\x1a\n")?;
        let large = fixture.path().join("budget");
        fs::write(&large, b"GIF89a")?;
        fs::OpenOptions::new()
            .write(true)
            .open(large)?
            .set_len(INPUT_BYTES as u64 + 1)?;
        assert!(
            workers
                .prepare(root.open_regular("card.png")?)
                .await?
                .1
                .is_none()
        );
        assert!(matches!(
            workers.prepare(root.open_regular("damage")?).await,
            Err(AttachmentPreviewError::InvalidRaster)
        ));
        assert!(matches!(
            workers.prepare(root.open_regular("budget")?).await,
            Err(AttachmentPreviewError::Budget)
        ));
        let mut dimensions = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(MAX_EDGE + 1, 1).write_to(&mut dimensions, ImageFormat::Png)?;
        fs::write(fixture.path().join("wide"), dimensions.get_ref())?;
        assert!(matches!(
            workers.prepare(root.open_regular("wide")?).await,
            Err(AttachmentPreviewError::Budget)
        ));
        let _held = workers.0.acquire_many(2).await?;
        assert!(matches!(
            workers.prepare(root.open_regular("card.png")?).await,
            Err(AttachmentPreviewError::Busy)
        ));
        Ok(())
    }

    #[tokio::test]
    async fn an_animated_source_yields_one_still_image() -> Result<(), Box<dyn Error>> {
        let fixture = tempfile::tempdir()?;
        let root = AttachmentDirectory::from_authorized_directory(fs::File::open(fixture.path())?)?;
        let mut source = Vec::new();
        let first = image::Rgba([255, 0, 0, 255]);
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut source);
            for color in [first, image::Rgba([0, 0, 255, 255])] {
                encoder
                    .encode_frame(image::Frame::new(image::RgbaImage::from_pixel(2, 2, color)))?;
            }
        }
        fs::write(fixture.path().join("animated"), source)?;
        let (_, preview) = AttachmentPreviewWorkers::default()
            .prepare(root.open_regular("animated")?)
            .await?;
        let png = preview.ok_or("missing derivative")?.into_png();
        let still = image::load_from_memory_with_format(&png, ImageFormat::Png)?.into_rgba8();
        assert_eq!(*still.get_pixel(0, 0), first);
        Ok(())
    }
}
