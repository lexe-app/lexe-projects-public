//! Tight, as the community's RFB specification describes it, but for
//! one cap: the specification holds a rect to 2048 pixels wide, while
//! TigerVNC sends a fill as wide as the screen, so the screen is the only
//! bound.

use miniz_oxide::{
    DataFormat, MZError, MZFlush,
    inflate::stream::{self, InflateState},
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    },
};

use super::{Cursor, Place, Rect, RfbError, Screen};

/// Pixel data shorter than this is sent as is, without zlib.
const MIN_TO_COMPRESS: usize = 12;

/// Each bit of a byte, the leftmost pixel's first.
const BITS: [u8; 8] = [0x80, 0x40, 0x20, 0x10, 0x08, 0x04, 0x02, 0x01];

/// What Tight keeps from rect to rect.
pub(super) struct Tight {
    /// The four zlib streams, each its own dictionary.
    zlib: [Box<InflateState>; 4],
    /// Room for a rect's pixel data, kept to spare an allocation a rect.
    data: Vec<u8>,
    /// The kinds of rect painted, which the fixtures' tests check.
    #[cfg(test)]
    pub(super) seen: std::collections::BTreeSet<&'static str>,
}

/// How a rect's pixel data was filtered before zlib.
enum Filter<'a> {
    /// Each pixel's 3 bytes.
    Copy,
    /// Indexes into the colours, of 3 bytes each: a bit a pixel for 2
    /// colours, else a byte.
    Palette(&'a [[u8; 3]]),
    /// Each pixel's difference from the one the gradient predicts.
    Gradient,
}

impl Tight {
    pub(super) fn new() -> Self {
        Self {
            zlib: std::array::from_fn(|_| {
                InflateState::new_boxed(DataFormat::Zlib)
            }),
            data: Vec::new(),
            #[cfg(test)]
            seen: Default::default(),
        }
    }

    /// Reads the Tight rect `rect` from `c` and paints it, or `None` to wait
    /// for the rest of it.
    pub(super) fn rect(
        &mut self,
        c: &mut Cursor<'_>,
        rect: Rect,
        screen: &mut Screen,
    ) -> Result<Option<()>, RfbError> {
        let place = screen.place(rect)?;

        // The low 4 bits reset zlib streams, whatever the method.
        let control = need!(c.u8());
        let resets = control & 0x0f;
        match control >> 4 {
            // Fill
            0x8 => {
                let [r, g, b] = need!(c.array::<3>());
                self.reset(resets);
                screen.fill(place, [r, g, b, 255]);
                #[cfg(test)]
                self.seen.insert("fill");
            }
            // JPEG
            0x9 => {
                let length = need!(c.compact_length());
                let jpeg = need!(c.take(length));
                self.reset(resets);
                self.jpeg(jpeg, rect)?;
                screen.paint(place, rgb(&self.data));
                #[cfg(test)]
                self.seen.insert("jpeg");
            }
            // Basic: zlib on the stream the low 2 bits name, unless the data
            // is short, and with a filter if the third bit says so.
            method @ 0..=7 => {
                let filter = match method & 0b100 {
                    0 => 0,
                    _ => need!(c.u8()),
                };
                let filter = match filter {
                    0 => Filter::Copy,
                    1 => {
                        let colours =
                            usize::from(need!(c.u8())).saturating_add(1);
                        let palette = need!(c.take(colours.saturating_mul(3)));
                        Filter::Palette(palette.as_chunks::<3>().0)
                    }
                    2 => Filter::Gradient,
                    _ => return Err(RfbError::Tight("an unknown filter")),
                };
                let size = filter.data_size(rect);
                let zlib = size >= MIN_TO_COMPRESS;
                let data = match zlib {
                    true => {
                        let length = need!(c.compact_length());
                        need!(c.take(length))
                    }
                    false => need!(c.take(size)),
                };

                self.reset(resets);
                match zlib {
                    true =>
                        self.inflate(usize::from(method & 0b11), data, size)?,
                    false => {
                        self.data.clear();
                        self.data.extend_from_slice(data);
                    }
                }
                #[cfg(test)]
                self.seen.insert(match filter {
                    Filter::Copy => "copy",
                    Filter::Palette(_) => "palette",
                    Filter::Gradient => "gradient",
                });
                self.paint(filter, rect, place, screen)?;
            }
            _ => return Err(RfbError::Tight("an unknown method")),
        }
        Ok(Some(()))
    }

    /// Resets the zlib streams whose bits `resets` sets.
    fn reset(&mut self, resets: u8) {
        for (zlib, bit) in self.zlib.iter_mut().zip([1, 2, 4, 8]) {
            if resets & bit != 0 {
                zlib.reset(DataFormat::Zlib);
            }
        }
    }

    /// Inflates `input` into the data, on zlib stream `stream`, which must
    /// give `size` bytes from all of it: no fewer, and no more.
    fn inflate(
        &mut self,
        stream: usize,
        input: &[u8],
        size: usize,
    ) -> Result<(), RfbError> {
        let zlib = self.zlib.get_mut(stream).ok_or(RfbError::Zlib)?;
        self.data.clear();
        self.data.resize(size, 0);
        let (mut read, mut written) = (0, 0);
        // Once the data is full, a spare byte catches any more output, while
        // the input's last bytes, which may give none, are read.
        let mut spare = [0; 1];
        loop {
            let input = input.get(read..).unwrap_or_default();
            let full = written >= size;
            let output = match full {
                true => spare.as_mut_slice(),
                false => self.data.get_mut(written..).unwrap_or_default(),
            };
            let result = stream::inflate(zlib, input, output, MZFlush::None);
            // `Buf` says no progress could be made, which the counts show.
            if let Err(error) = result.status
                && error != MZError::Buf
            {
                return Err(RfbError::Zlib);
            }
            let (took, gave) = (result.bytes_consumed, result.bytes_written);
            if full && gave > 0 {
                return Err(RfbError::Zlib);
            }
            if took == 0 && gave == 0 {
                break;
            }
            read = read.saturating_add(took);
            written = written.saturating_add(gave);
        }
        match read == input.len() && written == size {
            true => Ok(()),
            false => Err(RfbError::Zlib),
        }
    }

    /// Decodes `jpeg` into the data as RGB, which must fill `rect` exactly.
    fn jpeg(&mut self, jpeg: &[u8], rect: Rect) -> Result<(), RfbError> {
        let width = usize::from(rect.width);
        let height = usize::from(rect.height);
        let size = width.saturating_mul(height).saturating_mul(3);
        let options = DecoderOptions::default()
            .set_max_width(width)
            .set_max_height(height)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder =
            JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
        decoder.decode_headers().map_err(|_| RfbError::Jpeg)?;

        // As libjpeg-turbo writes TigerVNC's: sequential, so decoded in one
        // pass, and of 3 components, which give the rect's RGB.
        let info = decoder.info().ok_or(RfbError::Jpeg)?;
        let exact = (info.width, info.height) == (rect.width, rect.height)
            && info.sof.is_sequential_dct()
            && info.components == 3
            && decoder.output_buffer_size() == Some(size);
        if !exact {
            return Err(RfbError::Jpeg);
        }

        self.data.clear();
        self.data.resize(size, 0);
        decoder
            .decode_into(&mut self.data)
            .map_err(|_| RfbError::Jpeg)
    }

    /// Paints the data, filtered by `filter`, into `rect` at `place`.
    fn paint(
        &mut self,
        filter: Filter<'_>,
        rect: Rect,
        place: Place,
        screen: &mut Screen,
    ) -> Result<(), RfbError> {
        let width = usize::from(rect.width);
        match filter {
            Filter::Copy => screen.paint(place, rgb(&self.data)),
            Filter::Gradient => {
                ungradient(&mut self.data, width);
                screen.paint(place, rgb(&self.data));
            }
            Filter::Palette(palette) => {
                let colour = |index: usize| {
                    let [r, g, b] =
                        palette.get(index).copied().unwrap_or_default();
                    [r, g, b, 255]
                };
                match palette.len() {
                    2 => {
                        // Each row's bits, to the end of its last byte.
                        let rows =
                            self.data.chunks_exact(width.div_ceil(8).max(1));
                        let bits = rows.flat_map(|row| {
                            let bits = row.iter().flat_map(|&byte| {
                                BITS.map(|bit| usize::from(byte & bit != 0))
                            });
                            bits.take(width)
                        });
                        screen.paint(place, bits.map(colour));
                    }
                    colours => {
                        let indexes =
                            self.data.iter().map(|&index| usize::from(index));
                        if indexes.clone().any(|index| index >= colours) {
                            return Err(RfbError::Tight(
                                "a colour beyond its palette",
                            ));
                        }
                        screen.paint(place, indexes.map(colour));
                    }
                }
            }
        }
        Ok(())
    }
}

impl Filter<'_> {
    /// The bytes of `rect`'s pixel data, so filtered.
    fn data_size(&self, rect: Rect) -> usize {
        let width = usize::from(rect.width);
        let height = usize::from(rect.height);
        match self {
            Self::Palette(palette) if palette.len() == 2 =>
                width.div_ceil(8).saturating_mul(height),
            Self::Palette(_) => width.saturating_mul(height),
            Self::Copy | Self::Gradient =>
                width.saturating_mul(height).saturating_mul(3),
        }
    }
}

/// The pixels of RGB `data`.
fn rgb(data: &[u8]) -> impl Iterator<Item = [u8; 4]> {
    data.as_chunks::<3>()
        .0
        .iter()
        .map(|&[r, g, b]| [r, g, b, 255])
}

/// Turns the gradient filter's differences in `data`, of rows `width`
/// pixels wide, into the pixels, in place. Each pixel is its difference
/// plus the prediction from the pixels left of, above and above left of it,
/// all 0 outside the rect.
fn ungradient(data: &mut [u8], width: usize) {
    let pixels = data.as_chunks_mut::<3>().0;
    let mut above: Option<&mut [[u8; 3]]> = None;
    for row in pixels.chunks_exact_mut(width.max(1)) {
        let mut ups = above.as_deref().unwrap_or_default().iter().copied();
        let (mut left, mut above_left) = ([0; 3], [0; 3]);
        for pixel in row.iter_mut() {
            let up = ups.next().unwrap_or_default();
            *pixel = plus(predict(left, up, above_left), *pixel);
            (left, above_left) = (*pixel, up);
        }
        above = Some(row);
    }
}

/// The gradient's prediction of a pixel from those `left` of, `up` above
/// and `up_left` above left of it: `left + up - up_left`, in bounds.
fn predict(left: [u8; 3], up: [u8; 3], up_left: [u8; 3]) -> [u8; 3] {
    let channel = |left: u8, up: u8, up_left: u8| {
        let predicted = i16::from(left)
            .saturating_add(i16::from(up))
            .saturating_sub(i16::from(up_left));
        predicted.clamp(0, 255) as u8
    };
    let ([l0, l1, l2], [u0, u1, u2], [c0, c1, c2]) = (left, up, up_left);
    [
        channel(l0, u0, c0),
        channel(l1, u1, c1),
        channel(l2, u2, c2),
    ]
}

/// Adds `difference` to `pixel`, each channel wrapping.
fn plus(pixel: [u8; 3], difference: [u8; 3]) -> [u8; 3] {
    let ([p0, p1, p2], [d0, d1, d2]) = (pixel, difference);
    [
        p0.wrapping_add(d0),
        p1.wrapping_add(d1),
        p2.wrapping_add(d2),
    ]
}
