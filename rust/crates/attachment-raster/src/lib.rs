//! Bounded raster decoding and verified, metadata-free still derivatives.
//! Input ownership, worker capacity, and authorization belong to the caller.

use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Limits};
use std::{
    io::{self, Cursor, Write},
    time::Instant,
};

pub const INPUT_BYTES: usize = 25 * 1024 * 1024;
const MAX_EDGE: u32 = 8192;
const MAX_PIXELS: u64 = 12 * 1024 * 1024;
const DECODE_BYTES: u64 = 128 * 1024 * 1024;
const PREVIEW_EDGE: u32 = 384;
pub const OUTPUT_BYTES: usize = 640 * 1024;

/// Signature classification for decoder selection only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentRasterFormat {
    Jpeg,
    Png,
    WebP,
    Gif,
}

#[derive(Debug, thiserror::Error)]
pub enum RasterError {
    #[error("The image exceeds a preview work limit")]
    Budget,
    #[error("The image could not produce a verified preview")]
    InvalidRaster,
    #[error("The preview deadline elapsed")]
    Deadline,
}

/// Identify formats by bytes, never by extension. Twelve bytes are enough.
pub fn classify(prefix: &[u8]) -> Option<AttachmentRasterFormat> {
    use AttachmentRasterFormat as Format;
    if prefix.starts_with(b"\xff\xd8\xff") {
        Some(Format::Jpeg)
    } else if prefix.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Format::Png)
    } else if prefix.starts_with(b"GIF87a") || prefix.starts_with(b"GIF89a") {
        Some(Format::Gif)
    } else if prefix.starts_with(b"RIFF") && prefix.get(8..12) == Some(b"WEBP") {
        Some(Format::WebP)
    } else {
        None
    }
}

fn check_deadline(cutoff: Instant) -> Result<(), RasterError> {
    if Instant::now() >= cutoff {
        Err(RasterError::Deadline)
    } else {
        Ok(())
    }
}

/// Synchronous bounded decode. Call under a permit that lasts until the work ends.
pub fn derive_png(
    bytes: &[u8],
    format: AttachmentRasterFormat,
    cutoff: Instant,
) -> Result<Vec<u8>, RasterError> {
    check_deadline(cutoff)?;
    if bytes.len() > INPUT_BYTES || classify(bytes) != Some(format) {
        return Err(if bytes.len() > INPUT_BYTES {
            RasterError::Budget
        } else {
            RasterError::InvalidRaster
        });
    }
    let format = match format {
        AttachmentRasterFormat::Jpeg => ImageFormat::Jpeg,
        AttachmentRasterFormat::Png => ImageFormat::Png,
        AttachmentRasterFormat::WebP => ImageFormat::WebP,
        AttachmentRasterFormat::Gif => ImageFormat::Gif,
    };
    check_deadline(cutoff)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(DECODE_BYTES);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(RasterError::Budget);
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
        .map_err(|_| RasterError::InvalidRaster)?;
    check_deadline(cutoff)?;
    let mut verifier = ImageReader::with_format(Cursor::new(&output.0), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(PREVIEW_EDGE);
    limits.max_image_height = Some(PREVIEW_EDGE);
    limits.max_alloc = Some(4 * 1024 * 1024);
    verifier.limits(limits);
    let verified = verifier.decode().map_err(decode_error)?.into_rgba8();
    if verified != still {
        return Err(RasterError::InvalidRaster);
    }
    check_deadline(cutoff)?;
    Ok(output.0)
}

fn decode_error(error: image::ImageError) -> RasterError {
    if matches!(error, image::ImageError::Limits(_)) {
        RasterError::Budget
    } else {
        RasterError::InvalidRaster
    }
}

/// Validate the wire derivative, not the original. Only the minimal still
/// PNG emitted by the shared encoder is accepted; no animation or metadata.
pub fn validate_preview_png(bytes: &[u8], cutoff: Instant) -> Result<(), RasterError> {
    check_deadline(cutoff)?;
    if bytes.len() > OUTPUT_BYTES {
        return Err(RasterError::Budget);
    }
    let mut chunks = bytes
        .strip_prefix(b"\x89PNG\r\n\x1a\n")
        .ok_or(RasterError::InvalidRaster)?;
    let mut header = false;
    let mut data = false;
    loop {
        check_deadline(cutoff)?;
        let (length, kind) = chunks
            .split_at_checked(4)
            .and_then(|(length, rest)| {
                Some((u32::from_be_bytes(length.try_into().ok()?), rest.get(..4)?))
            })
            .ok_or(RasterError::InvalidRaster)?;
        let framed = usize::try_from(length)
            .ok()
            .and_then(|value| value.checked_add(12))
            .ok_or(RasterError::InvalidRaster)?;
        chunks = chunks.get(framed..).ok_or(RasterError::InvalidRaster)?;
        match kind {
            b"IHDR" if !header && length == 13 => header = true,
            b"IDAT" if header => data = true,
            b"IEND" if data && length == 0 && chunks.is_empty() => break,
            _ => return Err(RasterError::InvalidRaster),
        }
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(PREVIEW_EDGE);
    limits.max_image_height = Some(PREVIEW_EDGE);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);
    if !matches!(
        reader.decode().map_err(decode_error)?,
        DynamicImage::ImageRgba8(_)
    ) {
        return Err(RasterError::InvalidRaster);
    }
    check_deadline(cutoff)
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

    #[test]
    fn preview_ingress_decodes_bounded_static_rgba_png() -> Result<(), Box<dyn std::error::Error>> {
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png).write_image(
            &[50, 80, 100, 255],
            1,
            1,
            image::ExtendedColorType::Rgba8,
        )?;
        validate_preview_png(&png, deadline)?;
        assert!(validate_preview_png(&png[..20], deadline).is_err());
        png.extend_from_slice(b"not part of the derivative");
        assert!(validate_preview_png(&png, deadline).is_err());
        assert!(validate_preview_png(b"arbitrary bytes", deadline).is_err());
        let mut wide = Vec::new();
        image::codecs::png::PngEncoder::new(&mut wide).write_image(
            &vec![0; (PREVIEW_EDGE as usize + 1) * 4],
            PREVIEW_EDGE + 1,
            1,
            image::ExtendedColorType::Rgba8,
        )?;
        assert!(matches!(
            validate_preview_png(&wide, deadline),
            Err(RasterError::Budget)
        ));
        Ok(())
    }
}
