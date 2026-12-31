//! Keep codestreams and rendering data in an already decoded image.
//! Walk the whole container, including blocks after the first image or scan.

use image::ImageFormat;

/// Returns `None` if a format is unsupported or a container can't be parsed.
pub(super) fn strip(format: ImageFormat, data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len());
    match format {
        ImageFormat::Jpeg => jpeg(data, &mut out)?,
        ImageFormat::Png => png(data, &mut out)?,
        ImageFormat::WebP => webp(data, &mut out)?,
        ImageFormat::Gif => gif(data, &mut out)?,
        _ => return None,
    }
    Some(out)
}

fn take<'a>(rest: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (head, tail) = rest.split_at_checked(len)?;
    *rest = tail;
    Some(head)
}

/// Keeps JPEG scans, coding markers, JFIF density, ICC and Adobe color data.
fn jpeg(data: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let mut rest = data.strip_prefix(b"\xff\xd8")?;
    out.extend_from_slice(&data[..2]);
    loop {
        let start = rest;
        rest = skip_ff(rest.strip_prefix(b"\xff")?);
        let (&marker, tail) = rest.split_first()?;
        rest = tail;
        let marker_len = start.len() - rest.len();
        if marker == 0xd9 {
            out.extend_from_slice(&start[..marker_len]);
            return Some(());
        }

        // All markers we handle here have a length that includes itself.
        let (size, _) = rest.split_first_chunk::<2>()?;
        let size = usize::from(u16::from_be_bytes(*size));
        let payload = take(&mut rest, size)?.get(2..)?;
        let segment = &start[..start.len() - rest.len()];

        match marker {
            0xda => {
                let scan = jpeg_scan_len(rest)?;
                out.extend_from_slice(segment);
                out.extend_from_slice(take(&mut rest, scan)?);
            }
            0xc0..=0xc7 | 0xc9..=0xcf | 0xdb..=0xdf =>
                out.extend_from_slice(segment),
            0xe0 if payload.starts_with(b"JFIF\0") && payload.len() >= 14 => {
                // Keep the density and version, omitting any thumbnail.
                out.extend_from_slice(&start[..marker_len]);
                out.extend_from_slice(&[0, 16]);
                out.extend_from_slice(&payload[..12]);
                out.extend_from_slice(&[0, 0]);
            }
            0xe2 if payload.starts_with(b"ICC_PROFILE\0")
                && payload.len() >= 14 =>
                out.extend_from_slice(segment),
            0xee if payload.starts_with(b"Adobe") && payload.len() >= 12 => {
                out.extend_from_slice(&start[..marker_len]);
                out.extend_from_slice(&[0, 14]);
                out.extend_from_slice(&payload[..12]);
            }
            0xe0..=0xef | 0xfe => (),
            _ => return None,
        }
    }
}

/// Encoded scans escape FF as FF 00 and may contain standalone restart markers.
fn jpeg_scan_len(mut rest: &[u8]) -> Option<usize> {
    let len = rest.len();
    loop {
        let ff = rest.iter().position(|&byte| byte == 0xff)?;
        let marker = &rest[ff..];
        let (&code, tail) = skip_ff(marker).split_first()?;
        if !matches!(code, 0 | 0xd0..=0xd7) {
            return Some(len - marker.len());
        }
        rest = tail;
    }
}

fn skip_ff(data: &[u8]) -> &[u8] {
    let count = data.iter().take_while(|&&byte| byte == 0xff).count();
    &data[count..]
}

/// Keeps PNG pixel, color, transparency, display and animation chunks.
fn png(data: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let mut rest = data.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    out.extend_from_slice(&data[..8]);
    loop {
        let start = rest;
        let (size, tail) = rest.split_first_chunk::<4>()?;
        let (kind, tail) = tail.split_first_chunk::<4>()?;
        rest = tail;
        take(&mut rest, usize::try_from(u32::from_be_bytes(*size)).ok()?)?;
        take(&mut rest, 4)?; // CRC

        match kind {
            b"IHDR" | b"PLTE" | b"IDAT" | b"IEND" | b"tRNS" | b"bKGD"
            | b"pHYs" | b"cHRM" | b"gAMA" | b"iCCP" | b"sBIT" | b"sRGB"
            | b"cICP" | b"mDCV" | b"cLLI" | b"acTL" | b"fcTL" | b"fdAT" =>
                out.extend_from_slice(&start[..start.len() - rest.len()]),
            _ if kind[0].is_ascii_lowercase() => (),
            _ => return None,
        }
        if kind == b"IEND" {
            return (size == &[0; 4]).then_some(());
        }
    }
}

/// Keeps WebP pixels, alpha, ICC profile and animation chunks.
fn webp(data: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let (size, rest) = data.strip_prefix(b"RIFF")?.split_first_chunk::<4>()?;
    let size = usize::try_from(u32::from_le_bytes(*size)).ok()?;
    let mut rest = rest.get(..size)?.strip_prefix(b"WEBP")?;
    out.extend_from_slice(b"RIFF\0\0\0\0WEBP");
    while !rest.is_empty() {
        let (kind, payload) = riff_chunk(&mut rest)?;
        match kind {
            b"VP8X" => {
                let mut header: [u8; 10] = payload.try_into().ok()?;
                // Only the ICC, alpha and animation flags can remain set.
                header[0] &= 0x32;
                header[1..4].fill(0);
                write_riff_chunk(out, kind, &header);
            }
            b"ALPH" | b"VP8 " | b"VP8L" | b"ICCP" =>
                write_riff_chunk(out, kind, payload),
            b"ANIM" => write_riff_chunk(out, kind, payload.get(..6)?),
            b"ANMF" => {
                let (header, mut frame) = payload.split_first_chunk::<16>()?;
                let mut cleaned = header.to_vec();
                cleaned[15] &= 0x03;
                while !frame.is_empty() {
                    let (kind, payload) = riff_chunk(&mut frame)?;
                    if matches!(kind, b"ALPH" | b"VP8 " | b"VP8L") {
                        write_riff_chunk(&mut cleaned, kind, payload);
                    }
                }
                write_riff_chunk(out, kind, &cleaned);
            }
            _ => (),
        }
    }
    let size = riff_size(out.len() - 8);
    out[4..8].copy_from_slice(&size);
    Some(())
}

fn riff_chunk<'a>(rest: &mut &'a [u8]) -> Option<(&'a [u8; 4], &'a [u8])> {
    let (kind, tail) = rest.split_first_chunk::<4>()?;
    let (size, tail) = tail.split_first_chunk::<4>()?;
    let size = usize::try_from(u32::from_le_bytes(*size)).ok()?;
    *rest = tail;
    let payload = take(rest, size)?;
    take(rest, size % 2)?; // RIFF aligns chunks on even offsets.
    Some((kind, payload))
}

fn write_riff_chunk(out: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(kind);
    out.extend_from_slice(&riff_size(payload.len()));
    out.extend_from_slice(payload);
    if !payload.len().is_multiple_of(2) {
        out.push(0);
    }
}

fn riff_size(len: usize) -> [u8; 4] {
    u32::try_from(len)
        .expect("An image within MAX_SENT")
        .to_le_bytes()
}

/// Keeps GIF palettes, frames, graphic controls and loop counts.
/// Drops the ICC profile in the `ICCRGBG1012` application extension.
fn gif(data: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let mut rest = data;
    let header = take(&mut rest, 13)?;
    if !matches!(&header[..6], b"GIF87a" | b"GIF89a") {
        return None;
    }
    gif_palette(&mut rest, header[10])?;
    out.extend_from_slice(&data[..data.len() - rest.len()]);

    let mut control = None;
    loop {
        let (&kind, tail) = rest.split_first()?;
        let start = rest;
        rest = tail;
        match kind {
            0x2c => {
                let descriptor = take(&mut rest, 9)?;
                gif_palette(&mut rest, descriptor[8])?;
                take(&mut rest, 1)?; // LZW minimum code size
                gif_subblocks(&mut rest)?;
                out.extend_from_slice(&start[..start.len() - rest.len()]);
                control = None;
            }
            0x21 => {
                let (&label, tail) = rest.split_first()?;
                rest = tail;
                let blocks = gif_subblocks(&mut rest)?;
                let extension = &start[..start.len() - rest.len()];
                match (label, blocks) {
                    (0xf9, [4, _, _, _, _, 0]) => {
                        control = Some(out.len());
                        out.extend_from_slice(extension);
                    }
                    (0xf9, _) => return None,
                    (0xff, _) => {
                        let loop_count =
                            blocks.strip_prefix(b"\x0bNETSCAPE2.0").or_else(
                                || blocks.strip_prefix(b"\x0bANIMEXTS1.0"),
                            );
                        if matches!(loop_count, Some([3, 1, _, _, 0])) {
                            out.extend_from_slice(extension);
                        }
                    }
                    (0x01, _) => {
                        // A graphic control applies to the next rendering
                        // block, including a plain text extension we drop.
                        if let Some(at) = control.take() {
                            out.drain(at..at + 8);
                        }
                    }
                    _ => (),
                }
            }
            0x3b => {
                out.push(kind);
                return Some(());
            }
            _ => return None,
        }
    }
}

fn gif_palette(rest: &mut &[u8], flags: u8) -> Option<()> {
    if flags & 0x80 != 0 {
        let colors = 2 << (flags & 7);
        take(rest, 3 * colors)?;
    }
    Some(())
}

fn gif_subblocks<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let start = *rest;
    loop {
        let (&size, tail) = rest.split_first()?;
        *rest = tail;
        if size == 0 {
            return Some(&start[..start.len() - rest.len()]);
        }
        take(rest, usize::from(size))?;
    }
}
