//! A minimal PNG encoder. Pixels are stored uncompressed, so files are large but writing is fast.

use std::{fs, io, path::Path};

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

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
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

fn adler32(data: &[u8]) -> u32 {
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
}
