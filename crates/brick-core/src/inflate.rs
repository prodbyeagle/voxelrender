//! Unpacks data that was packed with zlib, which is what PNG files hold.

use crate::png::adler32;

/// What lengths and distances start at, and how many more bits follow that are added.
const LENGTHS: [(u16, u8); 29] = steps(3, 4);
const DISTANCES: [(u16, u8); 30] = steps(1, 2);
/// The order in which the lengths of the codes for code lengths are written.
const ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];
const LONGEST_CODE: usize = 15;

/// The first codes stand for one value each. After them, every `group` codes have one more bit.
const fn steps<const N: usize>(first: u16, group: usize) -> [(u16, u8); N] {
    let mut steps = [(0, 0); N];
    let mut start = first;
    let mut i = 0;
    while i < N {
        let bits = if i < 2 * group { 0 } else { i / group - 1 };
        steps[i] = (start, bits as u8);
        start = start.wrapping_add(1 << bits);
        i += 1;
    }
    // The longest match has a code of its own.
    if N == 29 {
        steps[N - 1] = (258, 0);
    }
    steps
}

/// Unpacks zlib data that must become exactly `size` bytes.
pub fn unpack(data: &[u8], size: usize) -> Result<Vec<u8>, String> {
    let is_zlib = |head: &[u8]| {
        let check = u16::from_be_bytes([head[0], head[1]]);
        head[0] & 0x0F == 8 && head[1] & 0x20 == 0 && check.is_multiple_of(31)
    };
    if data.len() < 6 || !is_zlib(data) {
        return Err("not zlib data".into());
    }
    let mut bits = Bits {
        data: &data[2..],
        at: 0,
    };
    let mut out = Vec::with_capacity(size);
    loop {
        let is_last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => stored(&mut bits, &mut out, size)?,
            1 => {
                let literals: [u8; 288] = std::array::from_fn(|i| match i {
                    0..144 => 8,
                    144..256 => 9,
                    256..280 => 7,
                    _ => 8,
                });
                let codes = [Codes::new(&literals)?, Codes::new(&[5; 30])?];
                packed(&mut bits, &codes, &mut out, size)?;
            }
            2 => {
                let codes = read_codes(&mut bits)?;
                packed(&mut bits, &codes, &mut out, size)?;
            }
            _ => return Err("unknown kind of block".into()),
        }
        if is_last {
            break;
        }
    }
    let sum = bits.bytes(4)?;
    if out.len() != size {
        return Err(format!("{} bytes instead of {size}", out.len()));
    }
    if sum != adler32(&out).to_be_bytes() {
        return Err("wrong checksum".into());
    }
    Ok(out)
}

struct Bits<'a> {
    data: &'a [u8],
    /// In bits.
    at: usize,
}

impl<'a> Bits<'a> {
    /// A number whose lowest bit comes first.
    fn take(&mut self, count: u8) -> Result<usize, String> {
        let mut value = 0;
        for bit in 0..count {
            let byte = self.data.get(self.at / 8).ok_or("the data ends early")?;
            value |= usize::from(byte >> (self.at % 8) & 1) << bit;
            self.at += 1;
        }
        Ok(value)
    }

    /// Whole bytes, from the next one on.
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], String> {
        let start = self.at.div_ceil(8);
        let bytes = self.data.get(start..start + count);
        self.at = (start + count) * 8;
        bytes.ok_or_else(|| "the data ends early".into())
    }
}

/// Codes that are shorter for more common symbols. All of the same length follow each other, so
/// the number of each length is enough to tell them apart.
struct Codes {
    count: [usize; LONGEST_CODE + 1],
    symbols: Vec<usize>,
}

impl Codes {
    /// From the length of the code of each symbol. 0 is for those that do not appear.
    fn new(lengths: &[u8]) -> Result<Self, String> {
        let mut count = [0; LONGEST_CODE + 1];
        let mut symbols = Vec::new();
        for length in 1..=LONGEST_CODE {
            let same = lengths
                .iter()
                .enumerate()
                .filter(|(_, l)| usize::from(**l) == length);
            symbols.extend(same.map(|(symbol, _)| symbol));
            count[length] = symbols.len() - count[..length].iter().sum::<usize>();
        }
        let used = (1..=LONGEST_CODE).map(|length| count[length] << (LONGEST_CODE - length));
        if used.sum::<usize>() > 1 << LONGEST_CODE {
            return Err("more codes than there can be".into());
        }
        Ok(Self { count, symbols })
    }

    fn read(&self, bits: &mut Bits) -> Result<usize, String> {
        // The first code of a length, and its place among the symbols.
        let (mut code, mut first, mut place) = (0, 0, 0);
        for count in &self.count[1..] {
            code |= bits.take(1)?;
            if code < first + count {
                return Ok(self.symbols[place + code - first]);
            }
            place += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("unknown code".into())
    }
}

fn stored(bits: &mut Bits, out: &mut Vec<u8>, size: usize) -> Result<(), String> {
    let head = bits.bytes(4)?;
    let length = u16::from_le_bytes([head[0], head[1]]);
    if length != !u16::from_le_bytes([head[2], head[3]]) {
        return Err("wrong length of a block".into());
    }
    if out.len() + usize::from(length) > size {
        return Err("more data than expected".into());
    }
    out.extend(bits.bytes(length.into())?);
    Ok(())
}

/// The codes for bytes and lengths, and those for distances, at the start of a block.
fn read_codes(bits: &mut Bits) -> Result<[Codes; 2], String> {
    let literals = bits.take(5)? + 257;
    let distances = bits.take(5)? + 1;
    let count = bits.take(4)? + 4;
    let mut lengths = [0; ORDER.len()];
    for place in &ORDER[..count] {
        lengths[*place] = bits.take(3)? as u8;
    }
    let codes = Codes::new(&lengths)?;
    let mut lengths = Vec::new();
    while lengths.len() < literals + distances {
        let (length, times) = match codes.read(bits)? {
            16 => {
                let last = lengths.last().ok_or("nothing to repeat")?;
                (*last, 3 + bits.take(2)?)
            }
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            length => (length as u8, 1),
        };
        lengths.resize(lengths.len() + times, length);
    }
    if lengths.len() > literals + distances {
        return Err("more codes than announced".into());
    }
    let (literals, distances) = lengths.split_at(literals);
    Ok([Codes::new(literals)?, Codes::new(distances)?])
}

/// Bytes, and copies of what came before, until the block ends.
fn packed(
    bits: &mut Bits,
    [literals, distances]: &[Codes; 2],
    out: &mut Vec<u8>,
    size: usize,
) -> Result<(), String> {
    const END: usize = 256;
    let number = |bits: &mut Bits, steps: &[(u16, u8)], symbol: usize| {
        let (start, more) = *steps.get(symbol).ok_or("unknown code")?;
        Ok::<_, String>(usize::from(start) + bits.take(more)?)
    };
    loop {
        let symbol = literals.read(bits)?;
        if symbol == END {
            return Ok(());
        }
        let length = match symbol.checked_sub(END + 1) {
            Some(symbol) => number(bits, &LENGTHS, symbol)?,
            None => 1,
        };
        if out.len() + length > size {
            return Err("more data than expected".into());
        }
        if symbol < END {
            out.push(symbol as u8);
            continue;
        }
        let symbol = distances.read(bits)?;
        let distance = number(bits, &DISTANCES, symbol)?;
        let from = out.len().checked_sub(distance);
        let from = from.ok_or("a copy of what is not there")?;
        // Copies may overlap with what they write.
        for i in from..from + length {
            out.push(out[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From Python's zlib, like the short one below. It has codes of its own.
    const WITH_CODES: &[u8] = &[
        0x78, 0xda, 0x3d, 0xd2, 0xc9, 0x0d, 0xc4, 0x30, 0x0c, 0x03, 0x40, 0xdd, 0x45, 0xfa, 0x4c,
        0xff, 0x55, 0xac, 0x4c, 0xcb, 0x9b, 0x20, 0xd0, 0x73, 0x40, 0x32, 0x8d, 0xce, 0xc3, 0x2c,
        0xa2, 0xd3, 0x3c, 0x88, 0x45, 0xf3, 0x74, 0x31, 0x27, 0x56, 0x27, 0xb1, 0xef, 0x1c, 0x75,
        0xd6, 0xe0, 0x45, 0x1a, 0xe2, 0x6c, 0xa4, 0x34, 0xf3, 0x53, 0x32, 0x76, 0x89, 0x99, 0x27,
        0x94, 0x5d, 0xc9, 0x27, 0x87, 0x09, 0xb9, 0x32, 0xf9, 0x12, 0x0e, 0x37, 0x15, 0xa6, 0xd8,
        0xa6, 0x2a, 0xc2, 0x9c, 0x4e, 0x23, 0x7a, 0xde, 0x50, 0x7d, 0xde, 0x0e, 0x7e, 0xde, 0xb0,
        0x78, 0xde, 0x77, 0xa0, 0xeb, 0x5d, 0x0d, 0xde, 0x08, 0x7d, 0x5e, 0x4b, 0xa8, 0xbc, 0xe6,
        0xf6, 0xbc, 0x76, 0xce, 0xf5, 0x9e, 0x96, 0x5e, 0xcf, 0x7c, 0xe5, 0x9d, 0x98, 0xe5, 0xed,
        0xcc, 0x57, 0x5e, 0xcf, 0x7c, 0xe5, 0xad, 0xd2, 0x12, 0xea, 0x99, 0xaf, 0xbc, 0xad, 0xf4,
        0xbc, 0x99, 0xf9, 0xca, 0x1b, 0x99, 0xaf, 0xbc, 0xfe, 0xd7, 0xa8, 0xa1, 0x4f, 0x78, 0x1d,
        0x7d, 0xc2, 0xeb, 0xe8, 0x13, 0xde, 0x44, 0x9f, 0xf0, 0x36, 0xfa, 0xc4, 0xdb, 0xd0, 0x27,
        0xbc, 0x89, 0x3e, 0xe1, 0x35, 0xf4, 0x09, 0x6f, 0xa1, 0x4f, 0x78, 0x03, 0x7d, 0x5e, 0xad,
        0xf6, 0x4b, 0xe8, 0xab, 0xfd, 0xd2, 0xdb, 0xb5, 0x5f, 0x9c, 0x98, 0xfa, 0xbc, 0xaf, 0xf6,
        0x3b, 0x5a, 0xed, 0x77, 0x62, 0xd6, 0x7e, 0xe9, 0xad, 0xda, 0x2f, 0xbd, 0xaf, 0xf6, 0xcb,
        0x33, 0x6b, 0xbf, 0x37, 0xe1, 0xf5, 0xd6, 0xff, 0x7f, 0xe1, 0xf1, 0xff, 0x5f, 0xa2, 0xa3,
        0xcf, 0x1f, 0xc3, 0x43, 0x19, 0x31,
    ];

    #[test]
    fn what_zlib_packed_is_unpacked() {
        let packed =
            b"\x78\x01\x4b\x2a\xca\x4c\xce\x56\x48\xaa\x54\x48\x42\x61\x00\x00\x64\x0b\x08\x58";
        assert_eq!(unpack(packed, 23).unwrap(), b"brick by brick by brick");
        let expected = (0..600).map(|i| (((i * i) >> 5) % 7 + i32::from(i % 11 == 0) * 90) as u8);
        assert!(unpack(WITH_CODES, 600).unwrap().into_iter().eq(expected));
    }

    #[test]
    fn mistakes_never_panic() {
        assert!(unpack(WITH_CODES, 599).unwrap_err().contains("more data"));
        assert!(unpack(WITH_CODES, 601).unwrap_err().contains("instead of"));
        for i in 0..WITH_CODES.len() {
            assert!(unpack(&WITH_CODES[..i], 600).is_err(), "{i}");
            for bit in 0..8 {
                let mut bad = WITH_CODES.to_vec();
                bad[i] ^= 1 << bit;
                let _ = unpack(&bad, 600);
            }
        }
    }
}
