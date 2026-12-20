//! Streaming, pure-Rust MJPEG AVI export.
//!
//! Each frame is encoded by `image`'s JPEG encoder and written as a `00dc`
//! chunk in a seekable RIFF/AVI file.  The writer patches every RIFF/LIST size
//! after streaming and emits an `idx1` index whose offsets are relative to the
//! `movi` fourcc (therefore the first chunk has offset 4).

use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;

use crate::model::Project;
use crate::render::{MAX_OUTPUT_DIMENSION, MAX_OUTPUT_PIXELS, RenderError, render_slide};

/// Output and encoding settings for an AVI export.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VideoOptions {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub jpeg_quality: u8,
}

impl Default for VideoOptions {
    fn default() -> Self {
        Self {
            width: 640,
            height: 360,
            fps: 24,
            jpeg_quality: 80,
        }
    }
}

/// Progress reported after a frame and its padding have been written.
///
/// `frame` is the one-based number of completed frames.  Consequently the
/// final callback has `frame == total_frames`; an empty project emits no
/// callbacks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExportProgress {
    pub frame: usize,
    pub total_frames: usize,
}

/// Failures produced while preparing, rendering, encoding, or writing video.
#[derive(Debug)]
pub enum VideoError {
    InvalidOptions(&'static str),
    InvalidDuration { slide: usize, duration: f32 },
    RiffTooLarge,
    PositionOverflow,
    FrameMapping,
    AllocationFailed,
    Render(RenderError),
    Jpeg(image::ImageError),
    Io(std::io::Error),
}

impl fmt::Display for VideoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOptions(message) => write!(formatter, "invalid video options: {message}"),
            Self::InvalidDuration { slide, duration } => write!(
                formatter,
                "slide {slide} has an invalid duration ({duration}); expected a finite non-negative value"
            ),
            Self::RiffTooLarge => write!(formatter, "the RIFF/AVI file would exceed u32 sizes"),
            Self::PositionOverflow => write!(formatter, "the output stream position overflowed"),
            Self::FrameMapping => write!(formatter, "internal frame-to-slide mapping failed"),
            Self::AllocationFailed => {
                write!(formatter, "could not allocate video export bookkeeping")
            }
            Self::Render(error) => write!(formatter, "frame rendering failed: {error}"),
            Self::Jpeg(error) => write!(formatter, "JPEG encoding failed: {error}"),
            Self::Io(error) => write!(formatter, "video I/O failed: {error}"),
        }
    }
}

impl Error for VideoError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Render(error) => Some(error),
            Self::Jpeg(error) => Some(error),
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<RenderError> for VideoError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}

impl From<image::ImageError> for VideoError {
    fn from(error: image::ImageError) -> Self {
        Self::Jpeg(error)
    }
}

impl From<std::io::Error> for VideoError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Export a project to any seekable byte sink.
///
/// The sink is written starting at its current stream position.  This permits
/// embedding an AVI in another container while keeping all RIFF offsets
/// relative to the beginning of this AVI.
pub fn export_video<W: Write + Seek, F: FnMut(ExportProgress)>(
    project: &Project,
    writer: W,
    options: VideoOptions,
    progress: F,
) -> Result<(), VideoError> {
    let prepared = prepare_export(project, options)?;
    write_prepared(project, writer, options, &prepared, progress)
}

/// Export a project to a newly created file.
pub fn export_video_to_path<F: FnMut(ExportProgress)>(
    project: &Project,
    path: &Path,
    options: VideoOptions,
    progress: F,
) -> Result<(), VideoError> {
    // Prepare before creating the file so invalid options/durations do not
    // leave a newly truncated output behind.
    let prepared = prepare_export(project, options)?;
    let file = File::create(path)?;
    let writer = BufWriter::new(file);
    write_prepared(project, writer, options, &prepared, progress)
}

struct PreparedExport {
    frame_counts: Vec<usize>,
    total_frames: usize,
}

fn prepare_export(project: &Project, options: VideoOptions) -> Result<PreparedExport, VideoError> {
    validate_options(options)?;
    if project.width == 0 || project.height == 0 {
        return Err(RenderError::InvalidLogicalDimensions {
            width: f64::from(project.width),
            height: f64::from(project.height),
        }
        .into());
    }

    let mut frame_counts = Vec::new();
    frame_counts
        .try_reserve_exact(project.slides.len())
        .map_err(|_| VideoError::AllocationFailed)?;
    let mut total_frames = 0usize;
    for (index, slide) in project.slides.iter().enumerate() {
        let count = slide_frame_count(slide.duration, options.fps, index)?;
        total_frames = total_frames
            .checked_add(count)
            .ok_or(VideoError::RiffTooLarge)?;
        frame_counts.push(count);
    }
    preflight_frame_count(total_frames)?;
    Ok(PreparedExport {
        frame_counts,
        total_frames,
    })
}

fn validate_options(options: VideoOptions) -> Result<(), VideoError> {
    if options.width == 0 || options.height == 0 {
        return Err(VideoError::InvalidOptions(
            "width and height must be non-zero",
        ));
    }
    let pixels = u64::from(options.width) * u64::from(options.height);
    if options.width > MAX_OUTPUT_DIMENSION
        || options.height > MAX_OUTPUT_DIMENSION
        || pixels > MAX_OUTPUT_PIXELS
    {
        return Err(VideoError::InvalidOptions(
            "output dimensions exceed the renderer safety limits",
        ));
    }
    if options.fps == 0 {
        return Err(VideoError::InvalidOptions("fps must be non-zero"));
    }
    if !(1..=100).contains(&options.jpeg_quality) {
        return Err(VideoError::InvalidOptions(
            "jpeg_quality must be in the range 1..=100",
        ));
    }
    Ok(())
}

fn slide_frame_count(duration: f32, fps: u32, slide: usize) -> Result<usize, VideoError> {
    if !duration.is_finite() || duration < 0.0 {
        return Err(VideoError::InvalidDuration { slide, duration });
    }
    // Use the model's f32 arithmetic for the specified ceil(duration * fps)
    // rule, then check the result before converting to usize.
    let scaled = duration * fps as f32;
    if !scaled.is_finite() || scaled < 0.0 {
        return Err(VideoError::InvalidDuration { slide, duration });
    }
    let rounded = scaled.ceil();
    if !rounded.is_finite() || rounded > usize::MAX as f32 {
        return Err(VideoError::RiffTooLarge);
    }
    Ok(rounded as usize)
}

// Fixed RIFF bytes plus the minimum per-frame chunk/index overhead.  JPEG
// payloads only increase this lower bound, so this rejects impossible exports
// before rendering the first frame.
const FIXED_RIFF_SIZE: u64 = 224;
const MIN_FRAME_OVERHEAD: u64 = 24; // 8-byte chunk header + 16-byte idx1 entry

fn preflight_frame_count(total_frames: usize) -> Result<(), VideoError> {
    let total = u64::try_from(total_frames).map_err(|_| VideoError::RiffTooLarge)?;
    let overhead = total
        .checked_mul(MIN_FRAME_OVERHEAD)
        .ok_or(VideoError::RiffTooLarge)?;
    let minimum = FIXED_RIFF_SIZE
        .checked_add(overhead)
        .ok_or(VideoError::RiffTooLarge)?;
    if minimum > u64::from(u32::MAX) || total > u64::from(u32::MAX) {
        return Err(VideoError::RiffTooLarge);
    }
    Ok(())
}

fn write_prepared<W: Write + Seek, F: FnMut(ExportProgress)>(
    project: &Project,
    writer: W,
    options: VideoOptions,
    prepared: &PreparedExport,
    progress: F,
) -> Result<(), VideoError> {
    let total_frames = prepared.total_frames;
    let mut slide_index = 0usize;
    let mut local_frame = 0usize;
    let mut next_frame = |_global_frame: usize| -> Result<Vec<u8>, VideoError> {
        while slide_index < project.slides.len()
            && local_frame >= prepared.frame_counts[slide_index]
        {
            slide_index += 1;
            local_frame = 0;
        }
        let slide = project
            .slides
            .get(slide_index)
            .ok_or(VideoError::FrameMapping)?;
        let time = local_frame as f32 / options.fps as f32;
        let image = render_slide(
            slide,
            project.width,
            project.height,
            time,
            options.width,
            options.height,
        )?;
        local_frame = local_frame.checked_add(1).ok_or(VideoError::FrameMapping)?;
        encode_jpeg(&image, options.jpeg_quality)
    };
    write_avi(writer, options, total_frames, &mut next_frame, progress)
}

fn encode_jpeg(image: &RgbImage, quality: u8) -> Result<Vec<u8>, VideoError> {
    let mut bytes = Vec::new();
    {
        let mut encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
        encoder.encode_image(image)?;
    }
    Ok(bytes)
}

#[derive(Clone, Copy, Debug)]
struct IndexEntry {
    offset: u32,
    size: u32,
}

/// Write an AVI from a frame source.  Keeping this separate from project
/// traversal makes the binary format testable with tiny deterministic frames.
fn write_avi<
    W: Write + Seek,
    F: FnMut(usize) -> Result<Vec<u8>, VideoError>,
    P: FnMut(ExportProgress),
>(
    writer: W,
    options: VideoOptions,
    total_frames: usize,
    mut next_frame: F,
    mut progress: P,
) -> Result<(), VideoError> {
    validate_options(options)?;
    preflight_frame_count(total_frames)?;
    let total_frames_u32 = u32::try_from(total_frames).map_err(|_| VideoError::RiffTooLarge)?;
    let raw_frame_size = u64::from(options.width) * u64::from(options.height) * 3;
    let raw_frame_size = u32::try_from(raw_frame_size).map_err(|_| VideoError::RiffTooLarge)?;
    let mut avi = AviWriter::new(writer)?;

    avi.write_all(b"RIFF")?;
    let riff_size_position = avi.position();
    avi.write_u32(0)?;
    avi.write_all(b"AVI ")?;

    avi.write_all(b"LIST")?;
    let hdrl_size_position = avi.position();
    avi.write_u32(0)?;
    avi.write_all(b"hdrl")?;
    let avih_data_position = write_main_header(&mut avi, options, total_frames_u32)?;

    avi.write_all(b"LIST")?;
    let strl_size_position = avi.position();
    avi.write_u32(0)?;
    avi.write_all(b"strl")?;
    let strh_data_position = write_stream_header(&mut avi, options, total_frames_u32)?;
    write_bitmap_info_header(&mut avi, options, raw_frame_size)?;
    let hdrl_end = avi.position();

    avi.write_all(b"LIST")?;
    let movi_size_position = avi.position();
    avi.write_u32(0)?;
    let movi_fourcc_position = avi.position();
    avi.write_all(b"movi")?;

    let mut index = Vec::new();
    let mut largest_frame = 0u32;
    let mut completed = 0usize;
    for frame_index in 0..total_frames {
        let jpeg = next_frame(frame_index)?;
        let jpeg_size = u32::try_from(jpeg.len()).map_err(|_| VideoError::RiffTooLarge)?;
        let chunk_offset = avi
            .position()
            .checked_sub(movi_fourcc_position)
            .ok_or(VideoError::PositionOverflow)?;
        let chunk_offset = u32::try_from(chunk_offset).map_err(|_| VideoError::RiffTooLarge)?;
        index
            .try_reserve(1)
            .map_err(|_| VideoError::AllocationFailed)?;

        avi.write_all(b"00dc")?;
        avi.write_u32(jpeg_size)?;
        avi.write_all(&jpeg)?;
        if jpeg_size & 1 == 1 {
            avi.write_all(&[0])?;
        }
        index.push(IndexEntry {
            offset: chunk_offset,
            size: jpeg_size,
        });
        largest_frame = largest_frame.max(jpeg_size);
        completed = completed.checked_add(1).ok_or(VideoError::RiffTooLarge)?;
        progress(ExportProgress {
            frame: completed,
            total_frames,
        });
    }
    let movi_end = avi.position();

    let index_size = index
        .len()
        .checked_mul(16)
        .ok_or(VideoError::RiffTooLarge)?;
    let index_size = u32::try_from(index_size).map_err(|_| VideoError::RiffTooLarge)?;
    avi.write_all(b"idx1")?;
    avi.write_u32(index_size)?;
    for entry in &index {
        avi.write_all(b"00dc")?;
        avi.write_u32(0x10)?; // AVIIF_KEYFRAME
        avi.write_u32(entry.offset)?;
        avi.write_u32(entry.size)?;
    }
    let end = avi.position();

    let suggested_buffer = if largest_frame == 0 {
        raw_frame_size
    } else {
        largest_frame
    };
    let max_bytes_per_second =
        (u64::from(largest_frame) * u64::from(options.fps)).min(u64::from(u32::MAX)) as u32;

    // All sizes are relative to the field following the size itself.  The
    // helper restores the end position after each seek/patch pair.
    avi.patch_u32(riff_size_position, checked_u32(end - 8)?)?;
    avi.patch_u32(
        hdrl_size_position,
        checked_u32(hdrl_end - (hdrl_size_position + 4))?,
    )?;
    avi.patch_u32(
        strl_size_position,
        checked_u32(hdrl_end - (strl_size_position + 4))?,
    )?;
    avi.patch_u32(
        movi_size_position,
        checked_u32(movi_end - (movi_size_position + 4))?,
    )?;
    avi.patch_u32(avih_data_position + 4, max_bytes_per_second)?;
    avi.patch_u32(avih_data_position + 28, suggested_buffer)?;
    avi.patch_u32(strh_data_position + 36, suggested_buffer)?;
    avi.flush()
}

fn checked_u32(value: u64) -> Result<u32, VideoError> {
    u32::try_from(value).map_err(|_| VideoError::RiffTooLarge)
}

fn write_main_header<W: Write + Seek>(
    avi: &mut AviWriter<W>,
    options: VideoOptions,
    total_frames: u32,
) -> Result<u64, VideoError> {
    avi.write_all(b"avih")?;
    avi.write_u32(56)?;
    let data_position = avi.position();
    let fps = u64::from(options.fps);
    let microseconds = (1_000_000u64 / fps).max(1);
    avi.write_u32(microseconds as u32)?;
    avi.write_u32(0)?; // dwMaxBytesPerSec, patched after framing
    avi.write_u32(0)?; // dwPaddingGranularity
    avi.write_u32(0x10)?; // AVIF_HASINDEX
    avi.write_u32(total_frames)?;
    avi.write_u32(0)?; // dwInitialFrames
    avi.write_u32(1)?; // dwStreams
    avi.write_u32(0)?; // dwSuggestedBufferSize, patched after framing
    avi.write_u32(options.width)?;
    avi.write_u32(options.height)?;
    for _ in 0..4 {
        avi.write_u32(0)?;
    }
    Ok(data_position)
}

fn write_stream_header<W: Write + Seek>(
    avi: &mut AviWriter<W>,
    options: VideoOptions,
    total_frames: u32,
) -> Result<u64, VideoError> {
    avi.write_all(b"strh")?;
    avi.write_u32(56)?;
    let data_position = avi.position();
    avi.write_all(b"vids")?;
    avi.write_all(b"MJPG")?;
    avi.write_u32(0)?; // dwFlags
    avi.write_u16(0)?; // wPriority
    avi.write_u16(0)?; // wLanguage
    avi.write_u32(0)?; // dwInitialFrames
    avi.write_u32(1)?; // dwScale
    avi.write_u32(options.fps)?; // dwRate
    avi.write_u32(0)?; // dwStart
    avi.write_u32(total_frames)?; // dwLength
    avi.write_u32(0)?; // dwSuggestedBufferSize, patched after framing
    avi.write_u32(u32::from(options.jpeg_quality))?;
    avi.write_u32(0)?; // dwSampleSize
    avi.write_i16(0)?; // rcFrame.left
    avi.write_i16(0)?; // rcFrame.top
    avi.write_i16(
        i16::try_from(options.width).map_err(|_| {
            VideoError::InvalidOptions("width does not fit the AVI stream rectangle")
        })?,
    )?;
    avi.write_i16(i16::try_from(options.height).map_err(|_| {
        VideoError::InvalidOptions("height does not fit the AVI stream rectangle")
    })?)?;
    Ok(data_position)
}

fn write_bitmap_info_header<W: Write + Seek>(
    avi: &mut AviWriter<W>,
    options: VideoOptions,
    raw_frame_size: u32,
) -> Result<(), VideoError> {
    avi.write_all(b"strf")?;
    avi.write_u32(40)?;
    avi.write_u32(40)?; // biSize
    avi.write_i32(options.width as i32)?;
    avi.write_i32(options.height as i32)?;
    avi.write_u16(1)?; // biPlanes
    avi.write_u16(24)?; // biBitCount
    avi.write_u32(u32::from_le_bytes(*b"MJPG"))?;
    avi.write_u32(raw_frame_size)?;
    avi.write_i32(0)?; // biXPelsPerMeter
    avi.write_i32(0)?; // biYPelsPerMeter
    avi.write_u32(0)?; // biClrUsed
    avi.write_u32(0)?; // biClrImportant
    Ok(())
}

struct AviWriter<W> {
    inner: W,
    base: u64,
    position: u64,
}

impl<W: Write + Seek> AviWriter<W> {
    fn new(mut inner: W) -> Result<Self, VideoError> {
        let base = inner.stream_position()?;
        Ok(Self {
            inner,
            base,
            position: 0,
        })
    }

    fn position(&self) -> u64 {
        self.position
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), VideoError> {
        let length = u64::try_from(bytes.len()).map_err(|_| VideoError::RiffTooLarge)?;
        let new_position = self
            .position
            .checked_add(length)
            .ok_or(VideoError::RiffTooLarge)?;
        if new_position.saturating_sub(8) > u64::from(u32::MAX) {
            return Err(VideoError::RiffTooLarge);
        }
        self.inner.write_all(bytes)?;
        self.position = new_position;
        Ok(())
    }

    fn write_u16(&mut self, value: u16) -> Result<(), VideoError> {
        self.write_all(&value.to_le_bytes())
    }

    fn write_i16(&mut self, value: i16) -> Result<(), VideoError> {
        self.write_all(&value.to_le_bytes())
    }

    fn write_u32(&mut self, value: u32) -> Result<(), VideoError> {
        self.write_all(&value.to_le_bytes())
    }

    fn write_i32(&mut self, value: i32) -> Result<(), VideoError> {
        self.write_all(&value.to_le_bytes())
    }

    fn seek_to(&mut self, position: u64) -> Result<(), VideoError> {
        let absolute = self
            .base
            .checked_add(position)
            .ok_or(VideoError::PositionOverflow)?;
        self.inner.seek(SeekFrom::Start(absolute))?;
        self.position = position;
        Ok(())
    }

    fn patch_u32(&mut self, position: u64, value: u32) -> Result<(), VideoError> {
        let restore = self.position;
        self.seek_to(position)?;
        self.write_u32(value)?;
        self.seek_to(restore)
    }

    fn flush(mut self) -> Result<(), VideoError> {
        self.inner.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{Rgb, RgbImage};

    use super::*;
    use crate::model::{Color, Slide};

    fn options() -> VideoOptions {
        VideoOptions {
            width: 2,
            height: 2,
            fps: 2,
            jpeg_quality: 80,
        }
    }

    fn u16_at(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn u32_at(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    fn fourcc_at(bytes: &[u8], offset: usize) -> &[u8] {
        &bytes[offset..offset + 4]
    }

    fn find_fourcc(bytes: &[u8], fourcc: &[u8; 4], start: usize) -> usize {
        bytes[start..]
            .windows(4)
            .position(|window| window == fourcc)
            .map(|position| start + position)
            .expect("test fourcc must exist")
    }

    #[derive(Debug)]
    struct Chunk {
        kind: [u8; 4],
        data: usize,
        size: usize,
        next: usize,
    }

    fn chunk_at(bytes: &[u8], offset: usize) -> Chunk {
        let kind = bytes[offset..offset + 4].try_into().unwrap();
        let size = u32_at(bytes, offset + 4) as usize;
        let data = offset + 8;
        Chunk {
            kind,
            data,
            size,
            next: data + size + (size & 1),
        }
    }

    #[test]
    fn default_options_are_the_mvp_defaults() {
        assert_eq!(
            VideoOptions::default(),
            VideoOptions {
                width: 640,
                height: 360,
                fps: 24,
                jpeg_quality: 80,
            }
        );
    }

    #[test]
    fn invalid_options_are_rejected_before_frame_source_is_called() {
        for invalid in [
            VideoOptions {
                width: 0,
                ..options()
            },
            VideoOptions {
                height: 0,
                ..options()
            },
            VideoOptions {
                fps: 0,
                ..options()
            },
            VideoOptions {
                jpeg_quality: 0,
                ..options()
            },
            VideoOptions {
                jpeg_quality: 101,
                ..options()
            },
            VideoOptions {
                width: u32::MAX,
                height: u32::MAX,
                ..options()
            },
        ] {
            let mut cursor = Cursor::new(Vec::new());
            let mut called = false;
            let result = write_avi(
                &mut cursor,
                invalid,
                1,
                |_| {
                    called = true;
                    Ok(vec![0xff, 0xd8, 0xff, 0xd9])
                },
                |_| {},
            );
            assert!(matches!(result, Err(VideoError::InvalidOptions(_))));
            assert!(!called);
            assert!(cursor.into_inner().is_empty());
        }
    }

    #[test]
    fn writes_riff_headers_chunks_padding_and_index() {
        let frames = [vec![0xff, 0xd8, 0xff], vec![0xff, 0xd8, 0xff, 0xd9]];
        let mut cursor = Cursor::new(Vec::new());
        let mut progress = Vec::new();
        let mut frame_index = 0usize;
        write_avi(
            &mut cursor,
            options(),
            frames.len(),
            |_| {
                let frame = frames[frame_index].clone();
                frame_index += 1;
                Ok(frame)
            },
            |value| progress.push(value),
        )
        .unwrap();
        let bytes = cursor.into_inner();

        assert_eq!(fourcc_at(&bytes, 0), b"RIFF");
        assert_eq!(u32_at(&bytes, 4) as usize, bytes.len() - 8);
        assert_eq!(fourcc_at(&bytes, 8), b"AVI ");
        let hdrl = find_fourcc(&bytes, b"hdrl", 12);
        assert_eq!(fourcc_at(&bytes, hdrl - 8), b"LIST");
        let avih = find_fourcc(&bytes, b"avih", hdrl);
        assert_eq!(u32_at(&bytes, avih + 4), 56);
        assert_eq!(u32_at(&bytes, avih + 8 + 16), 2); // dwTotalFrames
        assert_eq!(u32_at(&bytes, avih + 8 + 32), 2); // width
        assert_eq!(u32_at(&bytes, avih + 8 + 36), 2); // height

        let strh = find_fourcc(&bytes, b"strh", avih);
        assert_eq!(u32_at(&bytes, strh + 4), 56);
        assert_eq!(fourcc_at(&bytes, strh + 8), b"vids");
        assert_eq!(fourcc_at(&bytes, strh + 12), b"MJPG");
        assert_eq!(u32_at(&bytes, strh + 8 + 20), 1); // dwScale
        assert_eq!(u32_at(&bytes, strh + 8 + 24), 2); // dwRate
        assert_eq!(u32_at(&bytes, strh + 8 + 32), 2); // dwLength
        let strf = find_fourcc(&bytes, b"strf", strh);
        assert_eq!(u32_at(&bytes, strf + 4), 40);
        assert_eq!(u32_at(&bytes, strf + 8), 40); // biSize
        assert_eq!(u16_at(&bytes, strf + 8 + 12), 1); // planes
        assert_eq!(u16_at(&bytes, strf + 8 + 14), 24); // bit count
        assert_eq!(fourcc_at(&bytes, strf + 8 + 16), b"MJPG");

        let movi = find_fourcc(&bytes, b"movi", strf);
        let movi_list = movi - 8;
        let first = movi + 4;
        let first_chunk = chunk_at(&bytes, first);
        assert_eq!(&first_chunk.kind, b"00dc");
        assert_eq!(first_chunk.size, 3);
        assert_eq!(bytes[first_chunk.data + 3], 0); // odd payload padding
        let second_chunk = chunk_at(&bytes, first_chunk.next);
        assert_eq!(&second_chunk.kind, b"00dc");
        assert_eq!(second_chunk.size, 4);
        assert_eq!(
            second_chunk.next,
            find_fourcc(&bytes, b"idx1", second_chunk.next)
        );

        let idx1 = find_fourcc(&bytes, b"idx1", second_chunk.next);
        assert_eq!(u32_at(&bytes, idx1 + 4), 32);
        let index_data = idx1 + 8;
        assert_eq!(fourcc_at(&bytes, index_data), b"00dc");
        assert_eq!(u32_at(&bytes, index_data + 4), 0x10);
        assert_eq!(u32_at(&bytes, index_data + 8), 4); // relative to movi fourcc
        assert_eq!(u32_at(&bytes, index_data + 12), 3);
        let second_entry = index_data + 16;
        assert_eq!(u32_at(&bytes, second_entry + 8), 16); // 4 + 8 + 3 + 1
        assert_eq!(u32_at(&bytes, second_entry + 12), 4);
        assert_eq!(
            u32_at(&bytes, movi_list + 4) as usize,
            second_chunk.next - (movi_list + 8)
        );
        assert_eq!(
            progress,
            vec![
                ExportProgress {
                    frame: 1,
                    total_frames: 2
                },
                ExportProgress {
                    frame: 2,
                    total_frames: 2
                },
            ]
        );
    }

    #[test]
    fn list_sizes_cover_their_complete_contents() {
        let mut cursor = Cursor::new(Vec::new());
        write_avi(
            &mut cursor,
            options(),
            0,
            |_| unreachable!("no frames expected"),
            |_| {},
        )
        .unwrap();
        let bytes = cursor.into_inner();
        let hdrl = find_fourcc(&bytes, b"hdrl", 12);
        let hdrl_list = hdrl - 8;
        let strl = find_fourcc(&bytes, b"strl", hdrl);
        let strl_list = strl - 8;
        let movi = find_fourcc(&bytes, b"movi", strl);
        let movi_list = movi - 8;
        let idx1 = find_fourcc(&bytes, b"idx1", movi);
        assert_eq!(
            u32_at(&bytes, strl_list + 4) as usize,
            movi_list - (strl_list + 8)
        );
        assert_eq!(
            u32_at(&bytes, hdrl_list + 4) as usize,
            movi_list - (hdrl_list + 8)
        );
        assert_eq!(u32_at(&bytes, movi_list + 4), 4);
        assert_eq!(u32_at(&bytes, idx1 + 4), 0);
        assert_eq!(u32_at(&bytes, 4) as usize, bytes.len() - 8);
    }

    #[test]
    fn jpeg_encoder_emits_real_jpeg_markers() {
        let mut image = RgbImage::new(2, 2);
        for pixel in image.pixels_mut() {
            *pixel = Rgb([20, 40, 60]);
        }
        let jpeg = encode_jpeg(&image, 80).unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8]));
        assert!(jpeg.ends_with(&[0xff, 0xd9]));
        assert!(jpeg.len() > 4);

        let mut cursor = Cursor::new(Vec::new());
        write_avi(&mut cursor, options(), 1, |_| Ok(jpeg.clone()), |_| {}).unwrap();
        let bytes = cursor.into_inner();
        let movi = find_fourcc(&bytes, b"movi", 12);
        let chunk = chunk_at(&bytes, movi + 4);
        assert_eq!(&bytes[chunk.data..chunk.data + chunk.size], jpeg.as_slice());
        assert_eq!(&bytes[chunk.data..chunk.data + 2], &[0xff, 0xd8]);
        assert_eq!(
            &bytes[chunk.data + chunk.size - 2..chunk.data + chunk.size],
            &[0xff, 0xd9]
        );
    }

    #[test]
    fn rejects_impossible_riff_sizes_before_encoding() {
        let too_many = ((u64::from(u32::MAX) - FIXED_RIFF_SIZE) / MIN_FRAME_OVERHEAD + 1) as usize;
        let mut cursor = Cursor::new(Vec::new());
        let mut called = false;
        let result = write_avi(
            &mut cursor,
            options(),
            too_many,
            |_| {
                called = true;
                Ok(Vec::new())
            },
            |_| {},
        );
        assert!(matches!(result, Err(VideoError::RiffTooLarge)));
        assert!(!called);
        assert!(cursor.into_inner().is_empty());
    }

    #[test]
    fn frame_count_uses_ceiling_and_rejects_bad_durations() {
        assert_eq!(slide_frame_count(0.0, 24, 0).unwrap(), 0);
        assert_eq!(slide_frame_count(0.01, 24, 0).unwrap(), 1);
        assert_eq!(slide_frame_count(1.0, 24, 0).unwrap(), 24);
        assert_eq!(slide_frame_count(1.01, 24, 0).unwrap(), 25);
        assert!(matches!(
            slide_frame_count(-0.1, 24, 3),
            Err(VideoError::InvalidDuration { slide: 3, .. })
        ));
        assert!(matches!(
            slide_frame_count(f32::NAN, 24, 0),
            Err(VideoError::InvalidDuration { .. })
        ));
        assert!(matches!(
            slide_frame_count(f32::INFINITY, 24, 0),
            Err(VideoError::InvalidDuration { .. })
        ));
    }

    #[test]
    fn public_export_renders_every_slide_and_reports_completed_frames() {
        let mut project = Project::new("export test", 2, 2, 2);
        project.slides = vec![
            Slide::new(1, "half second", Color::rgb(255, 0, 0), 0.5),
            Slide::new(2, "one second", Color::rgb(0, 0, 255), 1.0),
        ];
        let mut cursor = Cursor::new(Vec::new());
        let mut progress = Vec::new();
        export_video(&project, &mut cursor, options(), |value| {
            progress.push(value);
        })
        .unwrap();
        let bytes = cursor.into_inner();
        assert_eq!(fourcc_at(&bytes, 0), b"RIFF");
        assert_eq!(u32_at(&bytes, 4) as usize, bytes.len() - 8);
        let movi = find_fourcc(&bytes, b"movi", 12);
        let movi_list = movi - 8;
        let idx1 = movi_list + 8 + u32_at(&bytes, movi_list + 4) as usize;
        assert_eq!(fourcc_at(&bytes, idx1), b"idx1");
        assert_eq!(u32_at(&bytes, idx1 + 4), 3 * 16);

        let mut position = movi + 4;
        let mut chunks = 0usize;
        while position < idx1 {
            let chunk = chunk_at(&bytes, position);
            assert_eq!(&chunk.kind, b"00dc");
            assert_eq!(&bytes[chunk.data..chunk.data + 2], &[0xff, 0xd8]);
            assert_eq!(
                &bytes[chunk.data + chunk.size - 2..chunk.data + chunk.size],
                &[0xff, 0xd9]
            );
            position = chunk.next;
            chunks += 1;
        }
        assert_eq!(position, idx1);
        assert_eq!(chunks, 3);
        assert_eq!(
            progress,
            vec![
                ExportProgress {
                    frame: 1,
                    total_frames: 3,
                },
                ExportProgress {
                    frame: 2,
                    total_frames: 3,
                },
                ExportProgress {
                    frame: 3,
                    total_frames: 3,
                },
            ]
        );
    }

    #[test]
    fn public_export_rejects_invalid_project_before_writing() {
        let mut project = Project::new("invalid", 2, 2, 2);
        project.slides = vec![Slide::new(1, "bad", Color::BLACK, f32::NAN)];
        let mut cursor = Cursor::new(Vec::new());
        let result = export_video(&project, &mut cursor, options(), |_| {});
        assert!(matches!(
            result,
            Err(VideoError::InvalidDuration { slide: 0, .. })
        ));
        assert!(cursor.into_inner().is_empty());
    }

    #[test]
    fn path_export_creates_a_seekable_avi_file() {
        let mut project = Project::new("path test", 2, 2, 2);
        project.slides = vec![Slide::new(1, "frame", Color::BLACK, 0.5)];
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("rustage-video-{}-{unique}.avi", std::process::id()));
        export_video_to_path(&project, &path, options(), |_| {}).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(fourcc_at(&bytes, 0), b"RIFF");
        assert_eq!(u32_at(&bytes, 4) as usize, bytes.len() - 8);
    }
}
