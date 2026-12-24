//! Reads and writes PNG files. Pixels are written uncompressed, so files are large but writing is
//! fast.

use crate::inflate::unpack;
use std::{fs, io, path::Path};

const START: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
/// Pixels along each side of an image that is read. Larger ones are more likely a mistake.
const LARGEST: usize = 4096;

/// Pixels row by row from the top: red, green, blue and alpha, as on screen (sRGB).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub pixels: Vec<[u8; 4]>,
}

impl Image {
    pub fn height(&self) -> usize {
        self.pixels.len() / self.width
    }
}

/// Writes opaque RGB from RGBA pixels, dropping alpha.
pub fn write(path: &Path, width: usize, pixels: &[[u8; 4]]) -> io::Result<()> {
    fs::write(path, encode(width, pixels))
}

pub fn encode(width: usize, pixels: &[[u8; 4]]) -> Vec<u8> {
    assert!(width > 0 && !pixels.is_empty() && pixels.len().is_multiple_of(width));
    let height = pixels.len() / width;

    let mut raw = Vec::with_capacity(height * (1 + width * 3));
    for row in pixels.chunks(width) {
        raw.push(0); // Filter type: none.
        raw.extend(row.iter().flat_map(|p| &p[..3]));
    }

    let mut header = Vec::new();
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, 2, 0, 0, 0]); // 8 bits per channel, RGB, no interlacing.

    let mut png = START.to_vec();
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib_stored(&raw));
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend((data.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend(kind);
    png.extend(data);
    let crc = crc32(&png[start..]);
    png.extend(crc.to_be_bytes());
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    const MAX_BLOCK: usize = 0xFFFF;
    let mut out = vec![0x78, 0x01];
    let mut blocks = data.chunks(MAX_BLOCK).peekable();
    while let Some(block) = blocks.next() {
        out.push(blocks.peek().is_none().into());
        out.extend((block.len() as u16).to_le_bytes());
        out.extend((!(block.len() as u16)).to_le_bytes());
        out.extend(block);
    }
    out.extend(adler32(data).to_be_bytes());
    out
}

/// Reads every kind of PNG but interlaced ones. Color profiles are ignored.
pub fn decode(png: &[u8]) -> Result<Image, String> {
    let mut rest = png.strip_prefix(START).ok_or("not a PNG file")?;
    let (mut header, mut palette, mut clear, mut packed) = (None, &[][..], None, Vec::new());
    loop {
        let (kind, data) = take_chunk(&mut rest)?;
        match kind {
            b"IHDR" => header = Some(Header::read(data)?),
            b"PLTE" => palette = data,
            b"tRNS" => clear = Some(data),
            b"IDAT" => packed.extend(data),
            b"IEND" => break,
            // Those with a small letter first are not needed to show the image.
            _ if kind[0].is_ascii_lowercase() => {}
            _ => return Err("unknown chunk".into()),
        }
    }
    let header = header.ok_or("no header")?;
    let row = (header.width * header.channels * header.depth).div_ceil(8);
    let mut raw = unpack(&packed, (row + 1) * header.height)?;
    unfilter(&mut raw, row, (header.channels * header.depth).div_ceil(8))?;
    let mut pixels = Vec::with_capacity(header.width * header.height);
    for line in raw.chunks(row + 1) {
        for x in 0..header.width {
            pixels.push(header.pixel(&line[1..], x, palette, clear)?);
        }
    }
    Ok(Image {
        width: header.width,
        pixels,
    })
}

/// The next chunk: its kind, and what is in it.
fn take_chunk<'a>(rest: &mut &'a [u8]) -> Result<(&'a [u8; 4], &'a [u8]), String> {
    const CUT: &str = "the file ends early";
    let (length, after) = rest.split_first_chunk().ok_or(CUT)?;
    let length = u32::from_be_bytes(*length) as usize;
    let (checked, after) = after.split_at_checked(length + 4).ok_or(CUT)?;
    let (sum, after) = after.split_first_chunk().ok_or(CUT)?;
    if crc32(checked) != u32::from_be_bytes(*sum) {
        return Err("wrong checksum".into());
    }
    *rest = after;
    checked.split_first_chunk().ok_or_else(|| CUT.into())
}

struct Header {
    width: usize,
    height: usize,
    /// Bits per channel.
    depth: usize,
    channels: usize,
    has_palette: bool,
}

impl Header {
    fn read(data: &[u8]) -> Result<Self, String> {
        let data: &[u8; 13] = data.try_into().map_err(|_| "wrong header")?;
        let side = |at: usize| u32::from_be_bytes(std::array::from_fn(|i| data[at + i])) as usize;
        let (width, height) = (side(0), side(4));
        if ![width, height].iter().all(|s| (1..=LARGEST).contains(s)) {
            return Err(format!("{width}x{height} pixels, not 1 to {LARGEST}"));
        }
        let (channels, depths): (_, &[u8]) = match data[9] {
            0 => (1, &[1, 2, 4, 8, 16]),
            2 => (3, &[8, 16]),
            3 => (1, &[1, 2, 4, 8]),
            4 => (2, &[8, 16]),
            6 => (4, &[8, 16]),
            _ => return Err("unknown kind of color".into()),
        };
        if !depths.contains(&data[8]) || data[10] != 0 || data[11] != 0 {
            return Err("wrong header".into());
        }
        if data[12] != 0 {
            return Err("interlaced, which is not supported".into());
        }
        Ok(Self {
            width,
            height,
            depth: data[8].into(),
            channels,
            has_palette: data[9] == 3,
        })
    }

    /// `clear` says which colors are transparent, for images without alpha.
    fn pixel(
        &self,
        line: &[u8],
        x: usize,
        palette: &[u8],
        clear: Option<&[u8]>,
    ) -> Result<[u8; 4], String> {
        let sample = |channel: usize| {
            let i = x * self.channels + channel;
            match self.depth {
                16 => u16::from_be_bytes([line[i * 2], line[i * 2 + 1]]),
                8 => line[i].into(),
                depth => {
                    let bit = i * depth;
                    let right = 8 - depth - bit % 8;
                    (line[bit / 8] >> right & ((1 << depth) - 1)).into()
                }
            }
        };
        if self.has_palette {
            let i = usize::from(sample(0));
            let color = palette.get(i * 3..i * 3 + 3).ok_or("no such color")?;
            let alpha = clear.and_then(|clear| clear.get(i)).unwrap_or(&255);
            return Ok([color[0], color[1], color[2], *alpha]);
        }
        let byte = |channel| {
            let most = (1 << self.depth) - 1;
            ((u32::from(sample(channel)) * 255 + most / 2) / most) as u8
        };
        let is_clear = clear.is_some_and(|clear| {
            let clear = clear.as_chunks().0.iter();
            let clear = clear.map(|v| u16::from_be_bytes(*v));
            clear.eq((0..self.channels).map(sample))
        });
        let alpha = if is_clear { 0 } else { 255 };
        Ok(match self.channels {
            1 => [byte(0), byte(0), byte(0), alpha],
            2 => [byte(0), byte(0), byte(0), byte(1)],
            3 => [byte(0), byte(1), byte(2), alpha],
            _ => [byte(0), byte(1), byte(2), byte(3)],
        })
    }
}

/// Rows only say how they differ from what is around them. Every one starts with a byte for how.
/// `row` and `pixel` are sizes in bytes.
fn unfilter(raw: &mut [u8], row: usize, pixel: usize) -> Result<(), String> {
    let mut above = vec![0; row];
    for line in raw.chunks_mut(row + 1) {
        let (filter, line) = line.split_first_mut().ok_or("an empty row")?;
        for i in 0..row {
            let before = |line: &[u8]| i.checked_sub(pixel).map_or(0, |i| line[i]);
            let (left, up, corner) = (before(line), above[i], before(&above));
            let guess = match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => u8::midpoint(left, up),
                4 => closest(left, up, corner),
                _ => return Err("unknown filter".into()),
            };
            line[i] = line[i].wrapping_add(guess);
        }
        above.copy_from_slice(line);
    }
    Ok(())
}

/// The one of three neighbors that is closest to where a slope through them would go on.
fn closest(left: u8, up: u8, corner: u8) -> u8 {
    let goal = i16::from(left) + i16::from(up) - i16::from(corner);
    let away = |value: u8| (goal - i16::from(value)).abs();
    if away(left) <= away(up) && away(left) <= away(corner) {
        left
    } else if away(up) <= away(corner) {
        up
    } else {
        corner
    }
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut value = i as u32;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ (0xEDB8_8320 * (value & 1));
            bit += 1;
        }
        table[i] = value;
        i += 1;
    }
    table
};

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, byte| {
        (crc >> 8) ^ CRC_TABLE[((crc ^ u32::from(*byte)) & 0xFF) as usize]
    })
}

pub(crate) fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1, 0);
    for byte in data {
        a = (a + u32::from(*byte)) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_published_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn splits_large_images_into_blocks() {
        // 200 rows of 601 bytes each need two 65,535-byte blocks.
        let png = encode(200, &vec![[1, 2, 3, 4]; 200 * 200]);
        let idat = 8 + 25 + 8;
        assert_eq!(png[idat..idat + 7], [0x78, 0x01, 0, 0xFF, 0xFF, 0, 0]);
        let second = idat + 2 + 5 + 0xFFFF;
        let length = (200 * 601 - 0xFFFF) as u16;
        assert_eq!(png[second], 1);
        assert_eq!(png[second + 1..second + 3], length.to_le_bytes());
    }

    /// Puts together an image of 8 pixels in two rows.
    fn small(depth: u8, color: u8, extra: &[(&[u8; 4], &[u8])], raw: &[u8]) -> Vec<u8> {
        let mut png = START.to_vec();
        let header = [0, 0, 0, 4, 0, 0, 0, 2, depth, color, 0, 0, 0];
        chunk(&mut png, b"IHDR", &header);
        for (kind, data) in extra {
            chunk(&mut png, kind, data);
        }
        chunk(&mut png, b"IDAT", &zlib_stored(raw));
        chunk(&mut png, b"IEND", &[]);
        png
    }

    #[test]
    fn what_is_written_can_be_read() {
        let pixels: Vec<_> = (0..200 * 200).map(|i| [i as u8, 2, 3, 255]).collect();
        let image = decode(&encode(200, &pixels)).unwrap();
        assert_eq!((image.width, image.height()), (200, 200));
        assert!(image.pixels == pixels);
    }

    #[test]
    fn colors_can_be_kept_in_several_ways() {
        // Two bits for each pixel. The second color is half transparent.
        let palette: &[u8] = &[1, 2, 3, 4, 5, 6, 7, 8, 9];
        let extra: [(_, &[u8]); 2] = [(b"PLTE", palette), (b"tRNS", &[255, 128])];
        let image = decode(&small(2, 3, &extra, &[0, 0b00_01_10_00, 0, 0])).unwrap();
        let [a, b, c] = [[1, 2, 3, 255], [4, 5, 6, 128], [7, 8, 9, 255]];
        assert_eq!(image.pixels, [a, b, c, a, a, a, a, a]);
        // Gray, of which one shade is transparent.
        let gray = small(
            8,
            0,
            &[(b"tRNS", &[0, 9])],
            &[0, 0, 9, 80, 255, 0, 0, 0, 0, 0],
        );
        let image = decode(&gray).unwrap();
        let shades = [[0, 0, 0, 255], [9, 9, 9, 0], [80, 80, 80, 255], [255; 4]];
        assert_eq!(image.pixels[..4], shades);
    }

    #[test]
    fn rows_can_depend_on_their_neighbors() {
        // Gray and alpha. The first row adds up from the left, the second one from above.
        let raw = [1, 10, 255, 1, 0, 1, 0, 1, 0, 2, 5, 0, 5, 0, 5, 0, 5, 1];
        let shades = decode(&small(8, 4, &[], &raw)).unwrap().pixels;
        let expected = [10, 11, 12, 13, 15, 16, 17, 18].map(|v| [v, v, v, 255]);
        assert_eq!(shades[..7], expected[..7]);
        assert_eq!(shades[7], [18, 18, 18, 0]);
        let guesses = [(9, 4, 3), (4, 9, 3), (9, 4, 6)].map(|(l, u, c)| closest(l, u, c));
        assert_eq!(guesses, [9, 9, 6]);
    }

    #[test]
    fn files_with_mistakes_are_refused() {
        let good = encode(3, &[[1, 2, 3, 255]; 9]);
        assert!(decode(b"GIF89a").unwrap_err().contains("not a PNG"));
        for end in 0..good.len() {
            assert!(decode(&good[..end]).is_err(), "{end}");
        }
        // Every byte counts, as there are checksums.
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 4;
            assert!(decode(&bad).is_err(), "{i}");
        }
        let missing_color = small(
            8,
            3,
            &[(b"PLTE", &[1, 2, 3])],
            &[0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
        );
        assert!(decode(&missing_color).unwrap_err().contains("color"));
    }
}
