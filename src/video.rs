//! Streaming, pure-Rust MJPEG AVI export.
//!
//! Each frame is encoded by `image`'s JPEG encoder and written as a `00dc`
//! chunk in a seekable RIFF/AVI file.  The writer patches every RIFF/LIST size
//! after streaming and emits an `idx1` index whose offsets are relative to the
//! `movi` fourcc (therefore the first chunk has offset 4).

use std::error::Error;
use std::fmt;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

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
    InvalidDuration {
        slide: usize,
        duration: f32,
    },
    /// The export input and output paths refer to the same file.
    SameFile {
        input: PathBuf,
        output: PathBuf,
    },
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
            Self::SameFile { input, output } => write!(
                formatter,
                "refusing to export: input {} and output {} refer to the same file",
                input.display(),
                output.display()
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

/// Export a project to a file, writing to a unique temporary sibling first and
/// then atomically replacing the destination where the platform supports it.
///
/// On any failure the temporary file is removed and any pre-existing
/// destination file is left untouched.
pub fn export_video_to_path<F: FnMut(ExportProgress)>(
    project: &Project,
    path: &Path,
    options: VideoOptions,
    progress: F,
) -> Result<(), VideoError> {
    // Prepare before creating the temp file so invalid options/durations do
    // not leave any files behind.
    let prepared = prepare_export(project, options)?;

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("export.avi"));

    // Create a uniquely-named temporary file in the destination directory so
    // the final persist is a same-filesystem rename that never clobbers
    // unrelated files.  If the temp file is not persisted it is deleted
    // automatically when dropped.
    let mut temp = tempfile::Builder::new()
        .prefix(&format!(".{}.", file_name.to_string_lossy()))
        .suffix(".tmp")
        .tempfile_in(parent)?;

    // Write and sync.  On any error the `?` early-returns, `temp` is dropped,
    // the temporary file is removed, and any existing destination is
    // preserved.
    {
        let writer = BufWriter::new(&mut temp);
        write_prepared(project, writer, options, &prepared, progress)?;
    }
    temp.as_file().sync_all()?;
    match std::fs::metadata(path) {
        Ok(metadata) => temp.as_file().set_permissions(metadata.permissions())?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    // Atomically replace the destination: rename(2) on Unix and
    // MoveFileExW(MOVEFILE_REPLACE_EXISTING) on Windows.
    temp.persist(path).map_err(|error| {
        // Drop the returned temp file so it is removed on persist failure.
        drop(error.file);
        VideoError::Io(error.error)
    })?;
    Ok(())
}

fn canonical_prospective_path(path: &Path) -> Option<PathBuf> {
    let file_name = path.file_name()?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    Some(parent.canonicalize().ok()?.join(file_name))
}

fn prospective_paths_equal(input: &Path, output: &Path) -> bool {
    let (Some(input), Some(output)) = (
        canonical_prospective_path(input),
        canonical_prospective_path(output),
    ) else {
        return false;
    };
    #[cfg(windows)]
    {
        input.as_os_str().to_string_lossy().to_lowercase()
            == output.as_os_str().to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        input == output
    }
}

/// Validate that export input and output paths do not refer to the same file.
///
/// Exact path equality is rejected immediately. When both paths exist,
/// `same-file` establishes file identity, resolving aliases, symlinks, hard
/// links, and case-insensitive names. If either path is missing, both parent
/// directories are canonicalized and joined with their file names for a
/// best-effort prospective-path comparison, including Windows case aliases.
pub fn validate_export_paths(input: &Path, output: &Path) -> Result<(), VideoError> {
    if input == output {
        return Err(VideoError::SameFile {
            input: input.to_path_buf(),
            output: output.to_path_buf(),
        });
    }
    match same_file::is_same_file(input, output) {
        Ok(true) => Err(VideoError::SameFile {
            input: input.to_path_buf(),
            output: output.to_path_buf(),
        }),
        Ok(false) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if prospective_paths_equal(input, output) {
                Err(VideoError::SameFile {
                    input: input.to_path_buf(),
                    output: output.to_path_buf(),
                })
            } else {
                Ok(())
            }
        }
        Err(error) => Err(error.into()),
    }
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

    fn temp_test_dir(tag: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "rustage-video-test-{}-{}-{unique}",
            std::process::id(),
            tag
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn count_temp_files(dir: &Path) -> usize {
        // tempfile names look like `.output.avi.<random>.tmp`.
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.starts_with('.') && name.ends_with(".tmp")
            })
            .count()
    }

    #[test]
    fn path_export_replaces_existing_destination() {
        let dir = temp_test_dir("replace");
        let path = dir.join("output.avi");
        // Pre-existing destination with sentinel content.
        std::fs::write(&path, b"sentinel-old-content").unwrap();

        let mut project = Project::new("replace test", 2, 2, 2);
        project.slides = vec![Slide::new(1, "frame", Color::BLACK, 0.5)];
        export_video_to_path(&project, &path, options(), |_| {}).unwrap();

        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(fourcc_at(&bytes, 0), b"RIFF");
        assert_ne!(&bytes[..8], b"sentinel");
        assert_eq!(count_temp_files(&dir), 0, "no temp files should remain");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn path_export_preserves_existing_permissions() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = temp_test_dir("permissions");
        let path = dir.join("output.avi");
        std::fs::write(&path, b"old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut project = Project::new("permissions test", 2, 2, 2);
        project.slides = vec![Slide::new(1, "frame", Color::BLACK, 0.5)];

        export_video_to_path(&project, &path, options(), |_| {}).unwrap();

        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o644
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_export_preserves_existing_destination_on_prepare_error() {
        let dir = temp_test_dir("preserve");
        let path = dir.join("output.avi");
        let sentinel = b"sentinel-old-content";
        std::fs::write(&path, sentinel).unwrap();

        // Invalid options cause prepare_export to fail before any file is made.
        let mut project = Project::new("preserve test", 2, 2, 2);
        project.slides = vec![Slide::new(1, "frame", Color::BLACK, 0.5)];
        let bad_options = VideoOptions {
            width: 0,
            ..options()
        };
        let result = export_video_to_path(&project, &path, bad_options, |_| {});
        assert!(matches!(result, Err(VideoError::InvalidOptions(_))));

        // Original destination must be untouched.
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes, sentinel);
        assert_eq!(count_temp_files(&dir), 0, "no temp files should remain");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_export_preserves_existing_destination_on_invalid_duration() {
        let dir = temp_test_dir("preserve-duration");
        let path = dir.join("output.avi");
        let sentinel = b"sentinel-old-content";
        std::fs::write(&path, sentinel).unwrap();

        let mut project = Project::new("preserve duration test", 2, 2, 2);
        project.slides = vec![Slide::new(1, "bad", Color::BLACK, f32::NAN)];
        let result = export_video_to_path(&project, &path, options(), |_| {});
        assert!(matches!(
            result,
            Err(VideoError::InvalidDuration { slide: 0, .. })
        ));

        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes, sentinel);
        assert_eq!(count_temp_files(&dir), 0, "no temp files should remain");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_export_persist_failure_preserves_destination_and_cleans_temp_file() {
        let dir = temp_test_dir("preserve-persist");
        let destination = dir.join("destination");
        std::fs::create_dir(&destination).unwrap();
        let sentinel = destination.join("sentinel");
        std::fs::write(&sentinel, b"keep me").unwrap();
        let mut project = Project::new("persist failure", 2, 2, 2);
        project.slides = vec![Slide::new(1, "frame", Color::BLACK, 0.5)];

        let result = export_video_to_path(&project, &destination, options(), |_| {});

        assert!(matches!(result, Err(VideoError::Io(_))));
        assert_eq!(std::fs::read(&sentinel).unwrap(), b"keep me");
        assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 1);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(count_temp_files(&dir), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_export_leaves_no_temp_file_on_success() {
        let dir = temp_test_dir("no-temp-success");
        let path = dir.join("output.avi");

        let mut project = Project::new("no temp success", 2, 2, 2);
        project.slides = vec![Slide::new(1, "frame", Color::BLACK, 0.5)];
        export_video_to_path(&project, &path, options(), |_| {}).unwrap();

        assert!(path.exists());
        assert_eq!(
            count_temp_files(&dir),
            0,
            "no temp files should remain after success"
        );
        // Only the destination file should exist in the directory.
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file_name().to_string_lossy(), "output.avi");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_export_does_not_clobber_unrelated_temp_pattern_files() {
        let dir = temp_test_dir("no-clobber");
        let path = dir.join("output.avi");
        // Create a file that resembles our temp naming pattern to ensure the
        // uniquely-named temp file never clobbers it.
        let pre_existing = dir.join(".output.avi.unrelated123.tmp");
        std::fs::write(&pre_existing, b"do-not-clobber").unwrap();

        let mut project = Project::new("no clobber", 2, 2, 2);
        project.slides = vec![Slide::new(1, "frame", Color::BLACK, 0.5)];
        export_video_to_path(&project, &path, options(), |_| {}).unwrap();

        // The pre-existing file must be untouched.
        let bytes = std::fs::read(&pre_existing).unwrap();
        assert_eq!(bytes, b"do-not-clobber");
        // The export must have succeeded.
        assert!(path.exists());
        assert_eq!(fourcc_at(&std::fs::read(&path).unwrap(), 0), b"RIFF");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_rejects_exact_same_path() {
        let dir = temp_test_dir("validate-exact");
        let path = dir.join("project.rustage");
        std::fs::write(&path, b"{}").unwrap();

        let result = validate_export_paths(&path, &path);
        assert!(matches!(result, Err(VideoError::SameFile { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_rejects_exact_same_path_when_missing() {
        let dir = temp_test_dir("validate-exact-missing");
        let path = dir.join("missing.rustage");

        // Exact equality is rejected even when neither file exists.
        let result = validate_export_paths(&path, &path);
        assert!(matches!(result, Err(VideoError::SameFile { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_rejects_parent_dir_alias_when_both_paths_are_missing() {
        let dir = temp_test_dir("validate-prospective-parent-alias");
        std::fs::create_dir(dir.join("sub")).unwrap();
        let input = dir.join("sub").join("..").join("movie.avi");
        let output = dir.join("movie.avi");
        assert_ne!(input, output);
        assert!(!input.exists());
        assert!(!output.exists());

        let result = validate_export_paths(&input, &output);
        assert!(matches!(result, Err(VideoError::SameFile { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn validate_export_paths_rejects_case_alias_when_both_paths_are_missing() {
        let dir = temp_test_dir("validate-prospective-case-alias");
        let input = dir.join("Movie.avi");
        let output = dir.join("movie.avi");
        assert_ne!(input, output);

        let result = validate_export_paths(&input, &output);
        assert!(matches!(result, Err(VideoError::SameFile { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_allows_distinct_missing_files() {
        let dir = temp_test_dir("validate-distinct-missing");
        let input = dir.join("input.avi");
        let output = dir.join("output.avi");

        assert!(validate_export_paths(&input, &output).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_rejects_dot_alias_of_existing_input() {
        let dir = temp_test_dir("validate-dot-alias");
        let input = dir.join("project.rustage");
        std::fs::write(&input, b"{}").unwrap();

        // Rust Path equality normalizes interior `.` components away, so this
        // alias is caught by the exact-path check.
        let output = dir.join(".").join("project.rustage");
        assert_eq!(input, output);

        let result = validate_export_paths(&input, &output);
        assert!(matches!(result, Err(VideoError::SameFile { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_rejects_parent_dir_alias_of_existing_input() {
        let dir = temp_test_dir("validate-parent-alias");
        let input = dir.join("project.rustage");
        std::fs::write(&input, b"{}").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();

        // `dir/sub/../project.rustage` is textually different (Path equality
        // keeps the `..` component) but resolves to the same file, so the
        // same-file identity check must catch it.
        let output = dir.join("sub").join("..").join("project.rustage");
        assert_ne!(input, output);

        let result = validate_export_paths(&input, &output);
        assert!(matches!(result, Err(VideoError::SameFile { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_rejects_hard_link_alias() {
        let dir = temp_test_dir("validate-hardlink");
        let input = dir.join("project.rustage");
        std::fs::write(&input, b"{}").unwrap();
        let output = dir.join("alias.rustage");
        std::fs::hard_link(&input, &output).unwrap();
        assert_ne!(input, output);

        let result = validate_export_paths(&input, &output);
        assert!(matches!(result, Err(VideoError::SameFile { .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_allows_new_output_file() {
        let dir = temp_test_dir("validate-new-output");
        let input = dir.join("project.rustage");
        std::fs::write(&input, b"{}").unwrap();
        let output = dir.join("output.avi");

        // Output does not exist yet (NotFound) and is genuinely distinct.
        let result = validate_export_paths(&input, &output);
        assert!(result.is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_allows_distinct_existing_files() {
        let dir = temp_test_dir("validate-distinct");
        let input = dir.join("project.rustage");
        let output = dir.join("output.avi");
        std::fs::write(&input, b"{}").unwrap();
        std::fs::write(&output, b"old video").unwrap();

        assert!(validate_export_paths(&input, &output).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn validate_export_paths_allows_same_filename_in_different_directories() {
        let dir_a = temp_test_dir("validate-dir-a");
        let dir_b = temp_test_dir("validate-dir-b");
        let input = dir_a.join("project.rustage");
        let output = dir_b.join("project.rustage");
        std::fs::write(&input, b"{}").unwrap();
        std::fs::write(&output, b"{}").unwrap();

        assert!(validate_export_paths(&input, &output).is_ok());
        std::fs::remove_dir_all(&dir_a).unwrap();
        std::fs::remove_dir_all(&dir_b).unwrap();
    }
}
