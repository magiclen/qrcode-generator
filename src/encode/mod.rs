#[cfg(any(feature = "qr", feature = "rmqr"))]
use alloc::borrow::Cow;
#[cfg(feature = "qr")]
use alloc::collections::BTreeMap;
#[cfg(feature = "qr")]
use alloc::vec;
use alloc::{string::String, vec::Vec};
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
use core::ops::RangeInclusive;

mod bits;
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
mod reed_solomon;

#[cfg(feature = "micro-qr")]
mod micro;
#[cfg(feature = "qr")]
mod model2;
#[cfg(any(feature = "qr", feature = "rmqr"))]
mod optimizer;
#[cfg(feature = "rmqr")]
mod rmqr;

use bits::BitBuffer;

use crate::EncodeError;

#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[inline]
const fn numeric_character_capacity(capacity_bits: usize, overhead_bits: usize) -> usize {
    let payload_bits = capacity_bits.saturating_sub(overhead_bits);

    payload_bits / 10 * 3
        + match payload_bits % 10 {
            4..=6 => 1,
            7..=9 => 2,
            _ => 0,
        }
}

#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[inline]
const fn ensure_input_length(
    length: usize,
    per_symbol_capacity: usize,
    capacity_bits: usize,
    symbol_count: usize,
) -> Result<(), EncodeError> {
    if length > per_symbol_capacity.saturating_mul(symbol_count) {
        Err(EncodeError::DataTooLong {
            required_bits: None,
            capacity_bits: capacity_bits.saturating_mul(symbol_count),
        })
    } else {
        Ok(())
    }
}

/// The error correction level written to an encoded symbol.
///
/// The available variants depend on the enabled symbol family features.
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum SymbolErrorCorrection {
    /// Detects errors in a Micro QR M1 symbol without correcting them.
    #[cfg(feature = "micro-qr")]
    DetectionOnly,
    /// Uses the Low error correction level.
    Low,
    /// Uses the Medium error correction level.
    Medium,
    /// Uses the Quartile error correction level.
    Quartile,
    /// Uses the High error correction level.
    #[cfg(any(feature = "qr", feature = "rmqr"))]
    High,
}

/// An error correction level for a Model 2 QR Code.
#[cfg(feature = "qr")]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum QrErrorCorrection {
    /// Uses the Low error correction level.
    Low,
    /// Uses the Medium error correction level.
    Medium,
    /// Uses the Quartile error correction level.
    Quartile,
    /// Uses the High error correction level.
    High,
}

#[cfg(feature = "qr")]
impl QrErrorCorrection {
    #[inline]
    pub(crate) const fn qr_ordinal(self) -> usize {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::Quartile => 2,
            Self::High => 3,
        }
    }

    #[inline]
    pub(crate) const fn qr_format_bits(self) -> u8 {
        match self {
            Self::Low => 1,
            Self::Medium => 0,
            Self::Quartile => 3,
            Self::High => 2,
        }
    }
}

#[cfg(feature = "qr")]
impl From<QrErrorCorrection> for SymbolErrorCorrection {
    #[inline]
    fn from(value: QrErrorCorrection) -> Self {
        match value {
            QrErrorCorrection::Low => Self::Low,
            QrErrorCorrection::Medium => Self::Medium,
            QrErrorCorrection::Quartile => Self::Quartile,
            QrErrorCorrection::High => Self::High,
        }
    }
}

/// An error correction level for a Micro QR Code.
#[cfg(feature = "micro-qr")]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum MicroErrorCorrection {
    /// Detects errors in an M1 symbol without correcting them.
    DetectionOnly,
    /// Uses the Low error correction level.
    Low,
    /// Uses the Medium error correction level.
    Medium,
    /// Uses the Quartile error correction level.
    Quartile,
}

#[cfg(feature = "micro-qr")]
impl From<MicroErrorCorrection> for SymbolErrorCorrection {
    #[inline]
    fn from(value: MicroErrorCorrection) -> Self {
        match value {
            MicroErrorCorrection::DetectionOnly => Self::DetectionOnly,
            MicroErrorCorrection::Low => Self::Low,
            MicroErrorCorrection::Medium => Self::Medium,
            MicroErrorCorrection::Quartile => Self::Quartile,
        }
    }
}

/// An error correction level for a Rectangular Micro QR Code.
#[cfg(feature = "rmqr")]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RmqrErrorCorrection {
    /// Uses the Medium error correction level.
    Medium,
    /// Uses the High error correction level.
    High,
}

#[cfg(feature = "rmqr")]
impl From<RmqrErrorCorrection> for SymbolErrorCorrection {
    #[inline]
    fn from(value: RmqrErrorCorrection) -> Self {
        match value {
            RmqrErrorCorrection::Medium => Self::Medium,
            RmqrErrorCorrection::High => Self::High,
        }
    }
}

/// A validated Model 2 QR Code version.
#[cfg(feature = "qr")]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct QrVersion(u8);

#[cfg(feature = "qr")]
impl QrVersion {
    /// The largest Model 2 QR Code version.
    pub const MAX: Self = Self(40);
    /// The smallest Model 2 QR Code version.
    pub const MIN: Self = Self(1);

    /// Creates a Model 2 version from a value in `1..=40`.
    #[inline]
    pub const fn new(value: u8) -> Result<Self, EncodeError> {
        if value >= 1 && value <= 40 {
            Ok(Self(value))
        } else {
            Err(EncodeError::InvalidVersionRange)
        }
    }

    /// Returns the numeric version value.
    #[inline]
    pub const fn value(self) -> u8 {
        self.0
    }

    /// Returns the number of modules on each side.
    #[inline]
    pub const fn size(self) -> usize {
        self.0 as usize * 4 + 17
    }
}

/// A Micro QR Code version.
#[cfg(feature = "micro-qr")]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum MicroVersion {
    /// An 11 by 11 Micro QR Code symbol.
    M1,
    /// A 13 by 13 Micro QR Code symbol.
    M2,
    /// A 15 by 15 Micro QR Code symbol.
    M3,
    /// A 17 by 17 Micro QR Code symbol.
    M4,
}

#[cfg(feature = "micro-qr")]
impl MicroVersion {
    /// The largest Micro QR Code version.
    pub const MAX: Self = Self::M4;
    /// The smallest Micro QR Code version.
    pub const MIN: Self = Self::M1;

    /// Returns the number of modules on each side.
    #[inline]
    pub const fn size(self) -> usize {
        match self {
            Self::M1 => 11,
            Self::M2 => 13,
            Self::M3 => 15,
            Self::M4 => 17,
        }
    }
}

/// A Rectangular Micro QR Code version.
#[cfg(feature = "rmqr")]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum RmqrVersion {
    /// A 7 by 43 rMQR symbol.
    R7x43,
    /// A 7 by 59 rMQR symbol.
    R7x59,
    /// A 7 by 77 rMQR symbol.
    R7x77,
    /// A 7 by 99 rMQR symbol.
    R7x99,
    /// A 7 by 139 rMQR symbol.
    R7x139,
    /// A 9 by 43 rMQR symbol.
    R9x43,
    /// A 9 by 59 rMQR symbol.
    R9x59,
    /// A 9 by 77 rMQR symbol.
    R9x77,
    /// A 9 by 99 rMQR symbol.
    R9x99,
    /// A 9 by 139 rMQR symbol.
    R9x139,
    /// An 11 by 27 rMQR symbol.
    R11x27,
    /// An 11 by 43 rMQR symbol.
    R11x43,
    /// An 11 by 59 rMQR symbol.
    R11x59,
    /// An 11 by 77 rMQR symbol.
    R11x77,
    /// An 11 by 99 rMQR symbol.
    R11x99,
    /// An 11 by 139 rMQR symbol.
    R11x139,
    /// A 13 by 27 rMQR symbol.
    R13x27,
    /// A 13 by 43 rMQR symbol.
    R13x43,
    /// A 13 by 59 rMQR symbol.
    R13x59,
    /// A 13 by 77 rMQR symbol.
    R13x77,
    /// A 13 by 99 rMQR symbol.
    R13x99,
    /// A 13 by 139 rMQR symbol.
    R13x139,
    /// A 15 by 43 rMQR symbol.
    R15x43,
    /// A 15 by 59 rMQR symbol.
    R15x59,
    /// A 15 by 77 rMQR symbol.
    R15x77,
    /// A 15 by 99 rMQR symbol.
    R15x99,
    /// A 15 by 139 rMQR symbol.
    R15x139,
    /// A 17 by 43 rMQR symbol.
    R17x43,
    /// A 17 by 59 rMQR symbol.
    R17x59,
    /// A 17 by 77 rMQR symbol.
    R17x77,
    /// A 17 by 99 rMQR symbol.
    R17x99,
    /// A 17 by 139 rMQR symbol.
    R17x139,
}

#[cfg(feature = "rmqr")]
impl RmqrVersion {
    pub(crate) const ALL: [Self; 32] = [
        Self::R7x43,
        Self::R7x59,
        Self::R7x77,
        Self::R7x99,
        Self::R7x139,
        Self::R9x43,
        Self::R9x59,
        Self::R9x77,
        Self::R9x99,
        Self::R9x139,
        Self::R11x27,
        Self::R11x43,
        Self::R11x59,
        Self::R11x77,
        Self::R11x99,
        Self::R11x139,
        Self::R13x27,
        Self::R13x43,
        Self::R13x59,
        Self::R13x77,
        Self::R13x99,
        Self::R13x139,
        Self::R15x43,
        Self::R15x59,
        Self::R15x77,
        Self::R15x99,
        Self::R15x139,
        Self::R17x43,
        Self::R17x59,
        Self::R17x77,
        Self::R17x99,
        Self::R17x139,
    ];
    // Versions ordered by area, then height, then width; sorted once at compile time for candidate search.
    pub(crate) const ALL_BY_AREA: [Self; 32] = Self::sorted_by_area();
    /// The last rMQR version in format indicator order.
    pub const MAX: Self = Self::R17x139;
    /// The first rMQR version in format indicator order.
    pub const MIN: Self = Self::R7x43;

    const fn sorted_by_area() -> [Self; 32] {
        let mut versions = Self::ALL;
        let length = versions.len();
        let mut index = 0;

        // A selection sort is enough for a const array of thirty-two versions.
        while index < length {
            let mut smallest = index;
            let mut candidate = index + 1;

            while candidate < length {
                if versions[candidate].area_key() < versions[smallest].area_key() {
                    smallest = candidate;
                }

                candidate += 1;
            }

            versions.swap(index, smallest);
            index += 1;
        }

        versions
    }

    // Packs area, height and width into one number that orders the same way as the (area, height, width) tuple.
    const fn area_key(self) -> u64 {
        let width = self.width() as u64;
        let height = self.height() as u64;

        (width * height) * 1_000_000 + height * 1_000 + width
    }

    /// Returns the five-bit version indicator value.
    #[inline]
    pub const fn value(self) -> u8 {
        self as u8
    }

    /// Returns the symbol width in modules.
    #[inline]
    pub const fn width(self) -> usize {
        match self {
            Self::R11x27 | Self::R13x27 => 27,
            Self::R7x43
            | Self::R9x43
            | Self::R11x43
            | Self::R13x43
            | Self::R15x43
            | Self::R17x43 => 43,
            Self::R7x59
            | Self::R9x59
            | Self::R11x59
            | Self::R13x59
            | Self::R15x59
            | Self::R17x59 => 59,
            Self::R7x77
            | Self::R9x77
            | Self::R11x77
            | Self::R13x77
            | Self::R15x77
            | Self::R17x77 => 77,
            Self::R7x99
            | Self::R9x99
            | Self::R11x99
            | Self::R13x99
            | Self::R15x99
            | Self::R17x99 => 99,
            Self::R7x139
            | Self::R9x139
            | Self::R11x139
            | Self::R13x139
            | Self::R15x139
            | Self::R17x139 => 139,
        }
    }

    /// Returns the symbol height in modules.
    #[inline]
    pub const fn height(self) -> usize {
        match self {
            Self::R7x43 | Self::R7x59 | Self::R7x77 | Self::R7x99 | Self::R7x139 => 7,
            Self::R9x43 | Self::R9x59 | Self::R9x77 | Self::R9x99 | Self::R9x139 => 9,
            Self::R11x27
            | Self::R11x43
            | Self::R11x59
            | Self::R11x77
            | Self::R11x99
            | Self::R11x139 => 11,
            Self::R13x27
            | Self::R13x43
            | Self::R13x59
            | Self::R13x77
            | Self::R13x99
            | Self::R13x139 => 13,
            Self::R15x43 | Self::R15x59 | Self::R15x77 | Self::R15x99 | Self::R15x139 => 15,
            Self::R17x43 | Self::R17x59 | Self::R17x77 | Self::R17x99 | Self::R17x139 => 17,
        }
    }
}

/// The version of an encoded symbol.
///
/// The available variants depend on the enabled symbol family features.
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum SymbolVersion {
    /// A Model 2 QR Code version.
    #[cfg(feature = "qr")]
    Qr(QrVersion),
    /// A Micro QR Code version.
    #[cfg(feature = "micro-qr")]
    Micro(MicroVersion),
    /// A Rectangular Micro QR Code version.
    #[cfg(feature = "rmqr")]
    Rmqr(RmqrVersion),
}

/// A validated Model 2 mask number.
#[cfg(feature = "qr")]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct QrMask(u8);

#[cfg(feature = "qr")]
impl QrMask {
    /// Creates a Model 2 mask from a value in `0..=7`.
    #[inline]
    pub const fn new(value: u8) -> Result<Self, EncodeError> {
        if value < 8 { Ok(Self(value)) } else { Err(EncodeError::InvalidMask) }
    }

    /// Returns the mask value.
    #[inline]
    pub const fn value(self) -> u8 {
        self.0
    }
}

/// A validated Micro QR Code mask number.
#[cfg(feature = "micro-qr")]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct MicroMask(u8);

#[cfg(feature = "micro-qr")]
impl MicroMask {
    /// Creates a Micro QR Code mask from a value in `0..=3`.
    #[inline]
    pub const fn new(value: u8) -> Result<Self, EncodeError> {
        if value < 4 { Ok(Self(value)) } else { Err(EncodeError::InvalidMask) }
    }

    /// Returns the mask value.
    #[inline]
    pub const fn value(self) -> u8 {
        self.0
    }
}

/// An Extended Channel Interpretation assignment number.
#[cfg(any(feature = "qr", feature = "rmqr"))]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct EciAssignment(u32);

#[cfg(any(feature = "qr", feature = "rmqr"))]
impl EciAssignment {
    /// The default ISO-8859-1 character set assignment.
    pub const ISO_8859_1: Self = Self(3);
    /// The Shift JIS character set assignment.
    pub const SHIFT_JIS: Self = Self(20);
    /// The UTF-8 character set assignment.
    pub const UTF_8: Self = Self(26);

    /// Creates an ECI assignment from a value in `0..=999999`.
    #[inline]
    pub const fn new(value: u32) -> Result<Self, EncodeError> {
        if value <= 999_999 {
            Ok(Self(value))
        } else {
            Err(EncodeError::InvalidEciAssignment(value))
        }
    }

    /// Returns the ECI assignment number.
    #[inline]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// A validated FNC1 second-position application indicator.
#[cfg(any(feature = "qr", feature = "rmqr"))]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ApplicationIndicator(u8);

#[cfg(any(feature = "qr", feature = "rmqr"))]
impl ApplicationIndicator {
    /// Creates a numeric application indicator from a value in `0..=99`.
    #[inline]
    pub const fn numeric(value: u8) -> Result<Self, EncodeError> {
        if value <= 99 { Ok(Self(value)) } else { Err(EncodeError::InvalidApplicationIndicator) }
    }

    /// Creates an application indicator from one ASCII letter.
    #[inline]
    pub const fn letter(value: char) -> Result<Self, EncodeError> {
        if value.is_ascii_alphabetic() {
            Ok(Self(value as u8 + 100))
        } else {
            Err(EncodeError::InvalidApplicationIndicator)
        }
    }

    /// Returns the encoded application indicator byte.
    #[inline]
    pub const fn value(self) -> u8 {
        self.0
    }
}

/// The FNC1 header applied to a Model 2 or rMQR symbol.
#[cfg(any(feature = "qr", feature = "rmqr"))]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Fnc1 {
    /// Marks the symbol as GS1 data using FNC1 in first position.
    Gs1,
    /// Marks the symbol as industry data using FNC1 in second position.
    Industry(ApplicationIndicator),
}

/// Metadata carried by a Structured Append symbol.
#[cfg(feature = "qr")]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct StructuredAppendInfo {
    index:  u8,
    total:  u8,
    parity: u8,
}

#[cfg(feature = "qr")]
impl StructuredAppendInfo {
    /// Returns the zero-based symbol index.
    #[inline]
    pub const fn index(self) -> u8 {
        self.index
    }

    /// Returns the total number of symbols.
    #[inline]
    pub const fn total(self) -> u8 {
        self.total
    }

    /// Returns the parity byte shared by the symbol sequence.
    #[inline]
    pub const fn parity(self) -> u8 {
        self.parity
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Numeric,
    Alphanumeric,
    Byte,
    #[cfg_attr(not(feature = "kanji"), allow(dead_code))]
    Kanji,
    #[cfg_attr(not(any(feature = "qr", feature = "rmqr")), allow(dead_code))]
    Eci,
}

impl Mode {
    #[cfg(feature = "qr")]
    #[inline]
    const fn qr_bits(self) -> u8 {
        match self {
            Self::Numeric => 0b0001,
            Self::Alphanumeric => 0b0010,
            Self::Byte => 0b0100,
            Self::Kanji => 0b1000,
            Self::Eci => 0b0111,
        }
    }

    #[cfg(feature = "qr")]
    #[inline]
    const fn cci_bits(self, version: QrVersion) -> u8 {
        let group = version_group(version);

        match self {
            Self::Numeric => [10, 12, 14][group],
            Self::Alphanumeric => [9, 11, 13][group],
            Self::Byte => [8, 16, 16][group],
            Self::Kanji => [8, 10, 12][group],
            Self::Eci => 0,
        }
    }
}

/// An explicitly constructed QR Code data or control segment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Segment {
    mode:            Mode,
    character_count: usize,
    bits:            BitBuffer,
    source:          Vec<u8>,
}

impl Segment {
    /// Creates a Numeric segment from ASCII digits.
    pub fn numeric(data: impl AsRef<str>) -> Result<Self, EncodeError> {
        let data = data.as_ref();
        let mut bits = BitBuffer::with_capacity(data.len() * 10 / 3 + 4);
        let bytes = data.as_bytes();

        for (offset, byte) in bytes.iter().enumerate() {
            if !byte.is_ascii_digit() {
                return Err(EncodeError::InvalidData {
                    mode:        "numeric",
                    byte_offset: offset,
                });
            }
        }

        for chunk in bytes.chunks(3) {
            let value = chunk.iter().fold(0, |value, byte| value * 10 + u32::from(byte - b'0'));
            bits.append(value, [0, 4, 7, 10][chunk.len()]);
        }

        Ok(Self {
            mode: Mode::Numeric,
            character_count: bytes.len(),
            bits,
            source: bytes.to_vec(),
        })
    }

    /// Creates an Alphanumeric segment from the standard 45-character set.
    pub fn alphanumeric(data: impl AsRef<str>) -> Result<Self, EncodeError> {
        let data = data.as_ref();
        let mut values = Vec::with_capacity(data.len());

        for (offset, byte) in data.bytes().enumerate() {
            let Some(value) = alphanumeric_value(byte) else {
                return Err(EncodeError::InvalidData {
                    mode:        "alphanumeric",
                    byte_offset: offset,
                });
            };
            values.push(value);
        }

        Ok(Self::from_alphanumeric_values(&values, data.as_bytes()))
    }

    // Packs every two values into 11 bits and a leftover value into 6 bits.
    fn from_alphanumeric_values(values: &[u8], source: &[u8]) -> Self {
        let mut bits = BitBuffer::with_capacity(values.len() * 11 / 2 + 6);

        for chunk in values.chunks(2) {
            if chunk.len() == 2 {
                bits.append(u32::from(chunk[0]) * 45 + u32::from(chunk[1]), 11);
            } else {
                bits.append(u32::from(chunk[0]), 6);
            }
        }

        Self {
            mode: Mode::Alphanumeric,
            character_count: values.len(),
            bits,
            source: source.to_vec(),
        }
    }

    #[cfg(any(feature = "qr", feature = "rmqr"))]
    fn fnc1_alphanumeric(data: &[u8]) -> Result<Self, EncodeError> {
        let mut values = Vec::with_capacity(data.len());

        for (offset, &byte) in data.iter().enumerate() {
            // A group separator becomes percent and a literal percent is escaped by doubling it.
            if byte == 0x1D {
                values.push(alphanumeric_value(b'%').expect("percent is alphanumeric"));
            } else if byte == b'%' {
                let value = alphanumeric_value(byte).expect("percent is alphanumeric");
                values.extend_from_slice(&[value, value]);
            } else if let Some(value) = alphanumeric_value(byte) {
                values.push(value);
            } else {
                return Err(EncodeError::InvalidData {
                    mode:        "FNC1 alphanumeric",
                    byte_offset: offset,
                });
            }
        }

        Ok(Self::from_alphanumeric_values(&values, data))
    }

    /// Creates a Byte segment without adding an ECI header.
    pub fn bytes(data: impl AsRef<[u8]>) -> Self {
        let data = data.as_ref();

        // A Byte segment stores its payload once in `bits`, so `source` stays empty and is read back from there.
        Self {
            mode:            Mode::Byte,
            character_count: data.len(),
            bits:            BitBuffer::from_bytes(data.to_vec()),
            source:          Vec::new(),
        }
    }

    // Returns the original bytes a segment was built from, reading a Byte segment back from its bit buffer.
    #[cfg(any(feature = "qr", feature = "rmqr"))]
    fn source_bytes(&self) -> &[u8] {
        match self.mode {
            Mode::Byte => self.bits.as_bytes(),
            _ => &self.source,
        }
    }

    /// Creates an ECI control segment.
    #[cfg(any(feature = "qr", feature = "rmqr"))]
    pub fn eci(assignment: EciAssignment) -> Self {
        let mut bits = BitBuffer::with_capacity(24);
        let value = assignment.0;

        // Prefix bits select the shortest one, two or three-codeword ECI representation.
        if value < 128 {
            bits.append(value, 8);
        } else if value < 16_384 {
            bits.append(0b10, 2);
            bits.append(value, 14);
        } else {
            bits.append(0b110, 3);
            bits.append(value, 21);
        }

        Self {
            mode: Mode::Eci,
            character_count: 0,
            bits,
            source: Vec::new(),
        }
    }

    #[cfg(feature = "kanji")]
    /// Creates a Kanji segment from JIS X 0208 characters.
    ///
    /// The eight JIS X 0208 positions whose Unicode mapping is disputed are rejected, as are characters outside JIS X 0208.
    pub fn kanji(data: impl AsRef<str>) -> Result<Self, EncodeError> {
        let data = data.as_ref();
        let mut bits = BitBuffer::with_capacity(data.chars().count() * 13);
        let mut source = Vec::with_capacity(data.len() * 2);
        let mut count = 0;

        for (offset, character) in data.char_indices() {
            let Some((value, encoded)) = kanji_encoding(character) else {
                return Err(EncodeError::InvalidData {
                    mode: "Kanji", byte_offset: offset
                });
            };

            bits.append(u32::from(value), 13);
            source.extend_from_slice(&encoded);
            count += 1;
        }
        Ok(Self {
            mode: Mode::Kanji,
            character_count: count,
            bits,
            source,
        })
    }

    /// Returns the character count stored in this segment.
    #[inline]
    pub const fn character_count(&self) -> usize {
        self.character_count
    }
}

// Reports whether a character is in the ISO/IEC 18004 Table 6 byte set, which leaves 80 to 9F undefined.
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[inline]
pub(crate) const fn is_latin1_character(character: char) -> bool {
    matches!(character as u32, 0x00..=0x7F | 0xA0..=0xFF)
}

// Reports whether a character keeps its Table 6 byte in a symbol that uses Kanji mode without any ECI header.
// ISO/IEC 18004 warns that readers cannot tell such bytes in E0 to EB from Shift JIS lead bytes, and 80 to 9F are already outside Table 6.
#[cfg(any(feature = "micro-qr", all(feature = "kanji", any(feature = "qr", feature = "rmqr"))))]
#[inline]
pub(crate) const fn is_legacy_byte_character(character: char) -> bool {
    is_latin1_character(character) && !matches!(character as u32, 0xE0..=0xEB)
}

// Rewrites explicit Alphanumeric segments for FNC1, where a literal percent is doubled, and borrows the segments otherwise.
#[cfg(any(feature = "qr", feature = "rmqr"))]
fn normalize_fnc1_segments(
    segments: &[Segment],
    fnc1: bool,
) -> Result<Cow<'_, [Segment]>, EncodeError> {
    if !fnc1 {
        return Ok(Cow::Borrowed(segments));
    }

    segments
        .iter()
        .map(|segment| {
            if segment.mode == Mode::Alphanumeric {
                Segment::fnc1_alphanumeric(segment.source_bytes())
            } else {
                Ok(segment.clone())
            }
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Cow::Owned)
}

// Encodes a character as the JIS8 byte or the JIS X 0208 byte pair that ISO/IEC 18004 defines for ECI 000020.
#[cfg(feature = "kanji")]
fn shift_jis_encoding(character: char) -> Option<([u8; 2], usize)> {
    let mut utf8 = [0; 4];
    let mut encoded = [0; 2];
    // The streaming encoder writes into the stack buffer, while `Encoding::encode` allocates for every non-ASCII character.
    let (result, _, length) = encoding_rs::SHIFT_JIS
        .new_encoder()
        .encode_from_utf8_without_replacement(character.encode_utf8(&mut utf8), &mut encoded, true);

    if result != encoding_rs::EncoderResult::InputEmpty {
        return None;
    }

    match encoded[..length] {
        // JIS8 reads 5C and 7E as the yen sign and the overline, so ASCII backslash and tilde have no JIS8 byte.
        [byte @ (0x5C | 0x7E)] => (!character.is_ascii()).then_some(([byte, 0], 1)),
        // JIS8 reserves 80, which WHATWG uses for U+0080.
        [byte @ (0x00..=0x7F | 0xA1..=0xDF)] => Some(([byte, 0], 1)),
        [lead, trail] if is_unambiguous_jis_x_0208(u16::from_be_bytes([lead, trail])) => {
            Some(([lead, trail], 2))
        },
        _ => None,
    }
}

// Reports whether a Shift JIS byte pair is a JIS X 0208 character with one agreed Unicode mapping.
// NEC row 13 and the IBM extensions are not JIS X 0208 characters, so ISO/IEC 18004 defines no character for them.
// ISO/IEC 18004 gives no Unicode mapping, and the published JIS and Windows tables disagree on the eight listed pairs.
#[cfg(feature = "kanji")]
#[inline]
const fn is_unambiguous_jis_x_0208(value: u16) -> bool {
    matches!(value, 0x8140..=0x84BE | 0x889F..=0x9FFC | 0xE040..=0xEAA4)
        && !matches!(value, 0x815C | 0x815F | 0x8160 | 0x8161 | 0x817C | 0x8191 | 0x8192 | 0x81CA)
}

#[cfg(feature = "kanji")]
fn kanji_encoding(character: char) -> Option<(u16, [u8; 2])> {
    let (bytes, length) = shift_jis_encoding(character)?;

    if length != 2 {
        return None;
    }

    let value = u16::from_be_bytes(bytes);

    // The two valid Shift JIS ranges are shifted into one compact 13-bit index space.
    let adjusted = match value {
        0x8140..=0x9FFC => value - 0x8140,
        0xE040..=0xEBBF => value - 0xC140,
        _ => return None,
    };

    Some(((adjusted >> 8) * 0xC0 + (adjusted & 0xFF), bytes))
}

// Orders the modes used for deterministic tie-breaking in the segment optimizers.
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[inline]
const fn mode_rank(mode: Mode) -> u8 {
    match mode {
        Mode::Numeric => 0,
        Mode::Alphanumeric => 1,
        Mode::Kanji => 2,
        Mode::Byte => 3,
        Mode::Eci => 4,
    }
}

#[inline]
pub(crate) const fn alphanumeric_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'Z' => Some(byte - b'A' + 10),
        b' ' => Some(36),
        b'$' => Some(37),
        b'%' => Some(38),
        b'*' => Some(39),
        b'+' => Some(40),
        b'-' => Some(41),
        b'.' => Some(42),
        b'/' => Some(43),
        b':' => Some(44),
        _ => None,
    }
}

// Computes the BCH remainder of the data polynomial times x^degree, reduced by the generator.
// The generator includes its leading term, and degree is the number of parity bits.
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[inline]
pub(crate) const fn bch_remainder(data: u32, generator: u32, degree: u32) -> u32 {
    let mut remainder = data;
    let mut round = 0;

    while round < degree {
        remainder = (remainder << 1) ^ ((remainder >> (degree - 1)) * generator);
        round += 1;
    }

    remainder
}

/// An immutable encoded QR Code, Micro QR Code or rMQR symbol.
#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Symbol {
    pub(crate) version:           SymbolVersion,
    pub(crate) error_correction:  SymbolErrorCorrection,
    pub(crate) mask:              u8,
    pub(crate) modules:           Vec<bool>,
    #[cfg(feature = "qr")]
    pub(crate) structured_append: Option<StructuredAppendInfo>,
}

#[cfg(any(feature = "qr", feature = "micro-qr", feature = "rmqr"))]
impl Symbol {
    /// Returns the symbol width in modules.
    ///
    /// The square QR Code and Micro QR Code families use this as the height as well, but Rectangular Micro QR Code symbols are not square, so read [`width`](Self::width) and [`height`](Self::height) separately for them.
    #[inline]
    pub const fn size(&self) -> usize {
        self.width()
    }

    /// Returns the symbol width in modules.
    #[inline]
    pub const fn width(&self) -> usize {
        match self.version {
            #[cfg(feature = "qr")]
            SymbolVersion::Qr(version) => version.size(),
            #[cfg(feature = "micro-qr")]
            SymbolVersion::Micro(version) => version.size(),
            #[cfg(feature = "rmqr")]
            SymbolVersion::Rmqr(version) => version.width(),
        }
    }

    /// Returns the symbol height in modules.
    #[inline]
    pub const fn height(&self) -> usize {
        match self.version {
            #[cfg(feature = "qr")]
            SymbolVersion::Qr(version) => version.size(),
            #[cfg(feature = "micro-qr")]
            SymbolVersion::Micro(version) => version.size(),
            #[cfg(feature = "rmqr")]
            SymbolVersion::Rmqr(version) => version.height(),
        }
    }

    /// Returns the encoded symbol version.
    #[inline]
    pub const fn version(&self) -> SymbolVersion {
        self.version
    }

    /// Returns the error correction level written to the symbol.
    #[inline]
    pub const fn error_correction(&self) -> SymbolErrorCorrection {
        self.error_correction
    }

    /// Returns the selected mask number, which is always 0 for Rectangular Micro QR Code because it has one fixed mask.
    #[inline]
    pub const fn mask(&self) -> u8 {
        self.mask
    }

    /// Returns Structured Append metadata when this symbol belongs to a sequence.
    #[cfg(feature = "qr")]
    #[inline]
    pub const fn structured_append(&self) -> Option<StructuredAppendInfo> {
        self.structured_append
    }

    /// Returns a module or `None` when the coordinates are outside the symbol.
    #[inline]
    pub fn module(&self, x: usize, y: usize) -> Option<bool> {
        let width = self.width();
        (x < width && y < self.height()).then(|| self.modules[y * width + x])
    }

    /// Returns every module as one row-major slice without copying.
    ///
    /// A dark module is `true`, and the module at `(x, y)` is at index `y * width + x`.
    #[inline]
    pub fn modules(&self) -> &[bool] {
        &self.modules
    }

    /// Copies the symbol into a row-major Boolean matrix.
    pub fn to_matrix(&self) -> Vec<Vec<bool>> {
        self.modules.chunks(self.width()).map(<[bool]>::to_vec).collect()
    }
}

/// Converts a value to text for QR Code encoding.
///
/// Implementations can use a shorter equivalent spelling when the value has more than one text representation.
/// The optional `url` feature implements this trait for `url::Url`.
pub trait ToQRText {
    /// Returns the text to encode.
    fn to_qr_text(&self) -> String;
}

/// Configures and encodes Model 2 QR Code symbols.
#[cfg(feature = "qr")]
#[derive(Clone, Debug)]
pub struct QrEncoder {
    error_correction:       QrErrorCorrection,
    versions:               RangeInclusive<QrVersion>,
    mask:                   Option<QrMask>,
    boost_error_correction: bool,
    fnc1:                   Option<Fnc1>,
}

#[cfg(feature = "qr")]
impl QrEncoder {
    /// Creates an encoder with automatic mask selection and Model 2 versions 1 through 40.
    #[inline]
    pub const fn new(error_correction: QrErrorCorrection) -> Self {
        Self {
            error_correction,
            versions: QrVersion::MIN..=QrVersion::MAX,
            mask: None,
            boost_error_correction: true,
            fnc1: None,
        }
    }

    /// Selects one exact Model 2 QR Code version.
    #[must_use]
    #[inline]
    pub const fn version(mut self, version: QrVersion) -> Self {
        self.versions = version..=version;
        self
    }

    /// Selects the inclusive Model 2 QR Code version range considered during encoding.
    #[must_use]
    #[inline]
    pub const fn version_range(mut self, versions: RangeInclusive<QrVersion>) -> Self {
        self.versions = versions;
        self
    }

    /// Forces an exact mask instead of selecting one automatically.
    #[must_use]
    #[inline]
    pub const fn mask(mut self, mask: QrMask) -> Self {
        self.mask = Some(mask);
        self
    }

    /// Enables or disables upgrading the error correction level when the selected version has room.
    #[must_use]
    #[inline]
    pub const fn boost_error_correction(mut self, boost: bool) -> Self {
        self.boost_error_correction = boost;
        self
    }

    /// Sets the FNC1 interpretation applied to the complete symbol.
    #[must_use]
    #[inline]
    pub const fn fnc1(mut self, fnc1: Option<Fnc1>) -> Self {
        self.fnc1 = fnc1;
        self
    }

    /// Encodes raw bytes with globally optimized Numeric, Alphanumeric and Byte segments.
    pub fn encode_bytes(&self, data: impl AsRef<[u8]>) -> Result<Symbol, EncodeError> {
        let data = data.as_ref();
        let (capacity, capacity_bits) = self.input_capacity_upper_bound(false)?;

        ensure_input_length(data.len(), capacity, capacity_bits, 1)?;

        self.encode_optimized_bytes(data, None)
    }

    /// Encodes text with globally optimized character modes and ECI transitions.
    pub fn encode_text(&self, text: impl AsRef<str>) -> Result<Symbol, EncodeError> {
        let text = text.as_ref();
        let (capacity, capacity_bits) = self.input_capacity_upper_bound(false)?;

        ensure_input_length(text.chars().count(), capacity, capacity_bits, 1)?;

        let tables = optimizer::TextTables::new(text, self.fnc1.is_some());

        self.encode_qr_range(
            |version, max_bits| {
                optimizer::text(
                    &tables,
                    optimizer::Profile::qr(version),
                    optimizer::Start::Free,
                    max_bits,
                )
            },
            None,
        )
    }

    /// Encodes a value after converting it to its QR Code text representation.
    #[inline]
    pub fn encode_to_qr_text<T: ToQRText + ?Sized>(
        &self,
        value: &T,
    ) -> Result<Symbol, EncodeError> {
        let text = value.to_qr_text();
        self.encode_text(&text)
    }

    /// Encodes explicit segments without changing their boundaries.
    ///
    /// The segments are written as given, so keep a Kanji segment after an explicit Shift JIS ECI segment unless the symbol has no ECI segment at all.
    /// With FNC1 set, a percent sign in an Alphanumeric segment is literal data and is written doubled, so put a GS separator (`0x1D`) in a Byte segment.
    pub fn encode_segments(&self, segments: &[Segment]) -> Result<Symbol, EncodeError> {
        self.encode_segments_with_header(segments, None)
    }

    /// Encodes caller-selected byte parts as one Structured Append sequence.
    pub fn encode_structured_append_bytes(
        &self,
        parts: &[&[u8]],
    ) -> Result<Vec<Symbol>, EncodeError> {
        validate_part_count(parts.len())?;
        let (capacity, capacity_bits) = self.input_capacity_upper_bound(true)?;

        for part in parts {
            ensure_input_length(part.len(), capacity, capacity_bits, 1)?;
        }

        let parity = parts
            .iter()
            .flat_map(|part| part.iter().copied())
            .fold(0, |parity, byte| parity ^ byte);

        parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                self.encode_optimized_bytes(
                    part,
                    Some(StructuredAppendInfo {
                        index: index as u8,
                        total: parts.len() as u8,
                        parity,
                    }),
                )
            })
            .collect()
    }

    /// Encodes caller-selected text parts as one Structured Append sequence.
    pub fn encode_structured_append_text(
        &self,
        parts: &[&str],
    ) -> Result<Vec<Symbol>, EncodeError> {
        validate_part_count(parts.len())?;
        let (capacity, capacity_bits) = self.input_capacity_upper_bound(true)?;

        for part in parts {
            ensure_input_length(part.chars().count(), capacity, capacity_bits, 1)?;
        }

        let total = parts.len() as u8;
        let mut selected: Option<SequencePlan> = None;

        // Ties keep the layout without ECI headers, which is listed first.
        for regime in SequenceRegime::ALL {
            if let Some(candidate) = self.structured_text_plans(parts, regime)
                && selected.as_ref().is_none_or(|selected| {
                    (candidate.version, candidate.area) < (selected.version, selected.area)
                })
            {
                selected = Some(candidate);
            }
        }

        let Some(SequencePlan {
            parts: plans, ..
        }) = selected
        else {
            return Err(self.structured_text_error(parts));
        };

        // Parity uses the byte representation selected by the optimizer, including Shift JIS or UTF-8 bytes.
        let parity = plans
            .iter()
            .flat_map(|(_, segments)| segments)
            .flat_map(|segment| segment.source_bytes().iter().copied())
            .fold(0, |parity, byte| parity ^ byte);

        plans
            .into_iter()
            .enumerate()
            .map(|(index, (version, segments))| {
                model2::encode(
                    &segments,
                    version,
                    self.error_correction,
                    self.mask,
                    self.boost_error_correction,
                    self.fnc1,
                    Some(StructuredAppendInfo {
                        index: index as u8,
                        total,
                        parity,
                    }),
                )
            })
            .collect()
    }

    // Picks the smallest version that fits one Structured Append part and returns its optimized segments, or `None` when no version fits.
    fn qr_structured_plan(
        &self,
        tables: &optimizer::TextTables<'_>,
        start: optimizer::Start,
    ) -> Option<(QrVersion, Vec<Segment>)> {
        for (versions, max_bits) in self.version_groups(true) {
            let profile = optimizer::Profile::qr(*versions.start());

            // An early group has no plan when the text exceeds its largest version.
            let Ok(segments) = optimizer::text(tables, profile, start, max_bits) else {
                continue;
            };

            for value in versions.start().0..=versions.end().0 {
                let version = QrVersion(value);

                if model2::used_bits(&segments, version, self.error_correction, self.fnc1, true)
                    .is_ok()
                {
                    return Some((version, segments));
                }
            }
        }

        None
    }

    // Plans every caller-selected part in one ECI layout, minimizing the largest version and then the total area.
    // A part that leaves an ECI in force makes every later part declare one again.
    fn structured_text_plans(
        &self,
        parts: &[&str],
        regime: SequenceRegime,
    ) -> Option<SequencePlan> {
        if !regime.suits(parts) {
            return None;
        }

        // Candidate plans of each part, indexed by whether an ECI is in force before it.
        let mut options = Vec::with_capacity(parts.len());

        for (index, part) in parts.iter().enumerate() {
            let tables = optimizer::TextTables::new(part, self.fnc1.is_some());
            let mut by_state: [Vec<(QrVersion, Vec<Segment>, bool)>; 2] = [Vec::new(), Vec::new()];

            for eci_in_force in [false, true] {
                // The first part never follows an ECI, and the layout without ECI headers never has one in force.
                if eci_in_force && (index == 0 || regime != SequenceRegime::Standard) {
                    continue;
                }

                for &(start, may_leave_eci) in regime.starts(eci_in_force) {
                    // Without a character that an ECI could help, a plan allowed to declare one is the same as the plan without ECI headers.
                    if may_leave_eci && !eci_in_force && !tables.eci_may_help(&(0..tables.len())) {
                        continue;
                    }

                    // This start never has a plan for a character that needs an ECI, so no version group is worth planning.
                    if start == optimizer::Start::DefaultEciFree && !tables.fits_latin1() {
                        continue;
                    }

                    if let Some((version, segments)) = self.qr_structured_plan(&tables, start) {
                        let leaves_eci = eci_in_force
                            || segments.iter().any(|segment| segment.mode == Mode::Eci);

                        by_state[usize::from(eci_in_force)].push((version, segments, leaves_eci));
                    }
                }
            }

            options.push(by_state);
        }

        let mut caps: Vec<QrVersion> = options
            .iter()
            .flat_map(|by_state| by_state.iter().flatten().map(|(version, ..)| *version))
            .collect();

        caps.sort_unstable();
        caps.dedup();

        for cap in caps {
            // Each entry holds the smallest area to reach the part boundary with or without an ECI in force, and its back pointer.
            let mut best: Vec<[Option<(usize, usize, usize)>; 2]> =
                vec![[None; 2]; parts.len() + 1];

            best[0][0] = Some((0, 0, 0));

            for (index, by_state) in options.iter().enumerate() {
                for eci_in_force in [false, true] {
                    let Some((area, ..)) = best[index][usize::from(eci_in_force)] else {
                        continue;
                    };

                    for (choice, (version, _, leaves_eci)) in
                        by_state[usize::from(eci_in_force)].iter().enumerate()
                    {
                        if *version > cap {
                            continue;
                        }

                        let size = version.size();
                        let candidate = (area + size * size, usize::from(eci_in_force), choice);
                        let slot = &mut best[index + 1][usize::from(*leaves_eci)];

                        if slot.is_none_or(|current| candidate.0 < current.0) {
                            *slot = Some(candidate);
                        }
                    }
                }
            }

            let Some((mut state, area)) = (0..2)
                .filter_map(|state| best[parts.len()][state].map(|(area, ..)| (state, area)))
                .min_by_key(|&(_, area)| area)
            else {
                continue;
            };

            let mut plans = Vec::with_capacity(parts.len());

            for index in (0..parts.len()).rev() {
                let (_, previous, choice) = best[index + 1][state].expect("the path is reachable");
                let (version, segments, _) = options[index][previous][choice].clone();

                plans.push((version, segments));
                state = previous;
            }

            plans.reverse();

            return Some(SequencePlan {
                version: cap,
                area,
                parts: plans,
            });
        }

        None
    }

    // Reproduces the capacity error of the first part that no version can hold.
    // The layout without ECI headers has the cheapest plans whenever it suits the text, so only the first suitable layout is measured.
    fn structured_text_error(&self, parts: &[&str]) -> EncodeError {
        let version = *self.versions.end();
        let regime = SequenceRegime::ALL
            .into_iter()
            .find(|regime| regime.suits(parts))
            .expect("the standard layout suits every text");
        let mut eci_in_force = false;

        for part in parts {
            let tables = optimizer::TextTables::new(part, self.fnc1.is_some());
            let mut result = Ok(eci_in_force);

            // The starts that keep the sequence free of an ECI come first, and the last start has the cheapest plan.
            for &(start, leaves_eci) in regime.starts(eci_in_force) {
                result =
                    optimizer::text(&tables, optimizer::Profile::qr(version), start, usize::MAX)
                        .and_then(|segments| {
                            model2::used_bits(
                                &segments,
                                version,
                                self.error_correction,
                                self.fnc1,
                                true,
                            )
                        })
                        .map(|_| leaves_eci);

                if result.is_ok() {
                    break;
                }
            }

            match result {
                Ok(leaves_eci) => eci_in_force = leaves_eci,
                Err(error) => return error,
            }
        }

        EncodeError::DataTooLong {
            required_bits: None,
            capacity_bits: model2::data_codewords(version, self.error_correction) * 8,
        }
    }

    /// Encodes caller-selected segment parts as one Structured Append sequence.
    ///
    /// Each part must include its own ECI headers before the data that needs them; ECI state is not copied from earlier parts.
    /// A Kanji segment without a Shift JIS ECI segment before it reads as Shift JIS only when no part of the sequence has an ECI segment.
    /// With FNC1 set, a percent sign in an Alphanumeric segment is literal data and is written doubled, so put a GS separator (`0x1D`) in a Byte segment.
    ///
    /// ```rust
    /// use qrcode_generator::{Segment, qr::{EciAssignment, Encoder, ErrorCorrection}};
    ///
    /// let first = [Segment::eci(EciAssignment::UTF_8), Segment::bytes("café".as_bytes())];
    /// let second = [Segment::eci(EciAssignment::UTF_8), Segment::bytes("世界".as_bytes())];
    /// let symbols = Encoder::new(ErrorCorrection::Medium)
    ///     .encode_structured_append_segments(&[&first, &second])
    ///     .unwrap();
    /// assert_eq!(2, symbols.len());
    /// ```
    pub fn encode_structured_append_segments(
        &self,
        parts: &[&[Segment]],
    ) -> Result<Vec<Symbol>, EncodeError> {
        validate_part_count(parts.len())?;

        let parity = parts
            .iter()
            .flat_map(|part| part.iter())
            .flat_map(|segment| segment.source_bytes().iter().copied())
            .fold(0, |parity, byte| parity ^ byte);

        parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                self.encode_segments_with_header(
                    part,
                    Some(StructuredAppendInfo {
                        index: index as u8,
                        total: parts.len() as u8,
                        parity,
                    }),
                )
            })
            .collect()
    }

    /// Encodes bytes as one symbol or automatically splits them into at most 16 Structured Append symbols.
    ///
    /// When the data fits one symbol, that lone symbol is returned without Structured Append metadata, because a single symbol needs no sequence header.
    pub fn encode_bytes_with_structured_append(
        &self,
        data: impl AsRef<[u8]>,
    ) -> Result<Vec<Symbol>, EncodeError> {
        let data = data.as_ref();

        let range = self.versions.clone();
        let (capacity, capacity_bits) = self.input_capacity_upper_bound(true)?;

        ensure_input_length(data.len(), capacity, capacity_bits, 16)?;

        if let Some(symbol) = self.encode_single_symbol(data.len(), |version, max_bits| {
            optimizer::bytes(data, optimizer::Profile::qr(version), self.fnc1.is_some(), max_bits)
        })? {
            return Ok(vec![symbol]);
        }

        let sequence_capacity_error = || EncodeError::DataTooLong {
            required_bits: None,
            capacity_bits: model2::data_codewords(*range.end(), self.error_correction) * 8 * 16,
        };

        let mut lengths = PartLengths::new(self, |start: usize, version, (), max_bits| {
            let end = data.len().min(start.saturating_add(self.qr_character_upper_bound(version)));

            optimizer::byte_costs(
                &data[start..end],
                optimizer::Profile::qr(version),
                self.fnc1.is_some(),
                max_bits,
            )
        });

        // Greedy maximum-size parts determine the minimum possible symbol count.
        let minimum_parts = self
            .minimum_byte_parts(&mut lengths, data.len(), range.clone())
            .ok_or_else(sequence_capacity_error)?;

        let candidate = smallest_version_cap(&range, |candidate| {
            self.minimum_byte_parts(&mut lengths, data.len(), *range.start()..=candidate)
                == Some(minimum_parts)
        })
        .ok_or_else(sequence_capacity_error)?;
        let parts = self
            .minimum_area_byte_partition(
                &mut lengths,
                data.len(),
                minimum_parts,
                *range.start()..=candidate,
            )
            .ok_or_else(sequence_capacity_error)?;

        let slices: Vec<&[u8]> = parts.into_iter().map(|(start, end)| &data[start..end]).collect();

        self.encode_structured_append_bytes(&slices)
    }

    /// Encodes text as one symbol or automatically splits it into at most 16 Structured Append symbols.
    ///
    /// When the text fits one symbol, that lone symbol is returned without Structured Append metadata, because a single symbol needs no sequence header.
    pub fn encode_text_with_structured_append(
        &self,
        text: impl AsRef<str>,
    ) -> Result<Vec<Symbol>, EncodeError> {
        let text = text.as_ref();

        let range = self.versions.clone();
        let (capacity, capacity_bits) = self.input_capacity_upper_bound(true)?;

        ensure_input_length(text.chars().count(), capacity, capacity_bits, 16)?;

        let input = optimizer::TextTables::new(text, self.fnc1.is_some());

        if let Some(symbol) = self.encode_single_symbol(input.len(), |version, max_bits| {
            optimizer::text(
                &input,
                optimizer::Profile::qr(version),
                optimizer::Start::Free,
                max_bits,
            )
        })? {
            return Ok(vec![symbol]);
        }

        let mut lengths = PartLengths::new(self, |start: usize, version, mode, max_bits| {
            let end = input.len().min(start.saturating_add(self.qr_character_upper_bound(version)));

            optimizer::text_costs(
                &input,
                start..end,
                optimizer::Profile::qr(version),
                mode,
                max_bits,
            )
        });

        let sequence_capacity_error = || EncodeError::DataTooLong {
            required_bits: None,
            capacity_bits: model2::data_codewords(*range.end(), self.error_correction) * 8 * 16,
        };

        // Each ECI layout is searched on its own, because one ECI anywhere changes how Kanji mode reads in every part.
        // The sequence then minimizes the symbol count, the largest version and the total area, and ties keep the layout without ECI headers.
        let mut selected: Option<SequencePartition> = None;

        for regime in SequenceRegime::ALL {
            if !regime.suits(&[text]) {
                continue;
            }

            // Text partitions use scalar boundaries so no UTF-8 character is split between symbols.
            let Some(minimum_parts) =
                self.minimum_text_parts(&input, &mut lengths, range.clone(), regime)
            else {
                continue;
            };

            if selected.as_ref().is_some_and(|selected| minimum_parts > selected.count) {
                continue;
            }

            let Some(candidate) = smallest_version_cap(&range, |candidate| {
                self.minimum_text_parts(&input, &mut lengths, *range.start()..=candidate, regime)
                    == Some(minimum_parts)
            }) else {
                continue;
            };

            let (area, parts) = self
                .minimum_area_text_partition(
                    &input,
                    &mut lengths,
                    minimum_parts,
                    *range.start()..=candidate,
                    regime,
                )
                .ok_or_else(sequence_capacity_error)?;

            if selected.as_ref().is_none_or(|selected| {
                (minimum_parts, candidate, area) < (selected.count, selected.version, selected.area)
            }) {
                selected = Some(SequencePartition {
                    count: minimum_parts,
                    version: candidate,
                    area,
                    parts,
                });
            }
        }

        let parts = selected.ok_or_else(sequence_capacity_error)?.parts;

        let slices: Vec<&str> =
            parts.into_iter().map(|(start, end)| input.slice(start..end)).collect();
        self.encode_structured_append_text(&slices)
    }

    fn input_capacity_upper_bound(
        &self,
        structured_append: bool,
    ) -> Result<(usize, usize), EncodeError> {
        if self.versions.start() > self.versions.end() {
            return Err(EncodeError::InvalidVersionRange);
        }

        let version = *self.versions.end();
        let capacity_bits = model2::data_codewords(version, self.error_correction) * 8;
        let overhead_bits = 4
            + usize::from(Mode::Numeric.cci_bits(version))
            + model2::header_bits(self.fnc1, structured_append);

        Ok((numeric_character_capacity(capacity_bits, overhead_bits), capacity_bits))
    }

    // Counts the fewest byte parts by taking the longest part that fits each time.
    fn minimum_byte_parts<F>(
        &self,
        lengths: &mut PartLengths<'_, (), F>,
        length: usize,
        range: RangeInclusive<QrVersion>,
    ) -> Option<usize>
    where
        F: FnMut(usize, QrVersion, (), usize) -> Vec<usize>, {
        let mut start = 0;
        let mut count = 0;

        while start < length {
            if count == 16 {
                return None;
            }

            start = self.farthest_part_end(lengths, start, (), range.clone())?;
            count += 1;
        }

        Some(count)
    }

    // Finds the farthest end of a Structured Append part from `start` that fits some version in the range.
    fn farthest_part_end<K, F>(
        &self,
        lengths: &mut PartLengths<'_, K, F>,
        start: usize,
        key: K,
        range: RangeInclusive<QrVersion>,
    ) -> Option<usize>
    where
        K: Copy + Ord,
        F: FnMut(usize, QrVersion, K, usize) -> Vec<usize>, {
        let length = (range.start().value()..=range.end().value())
            .map(|value| lengths.get(start, QrVersion(value), key))
            .max()?;

        (length > 0).then_some(start + length)
    }

    // Counts the fewest parts of one ECI layout, keeping per layer the farthest end with and without an ECI in force.
    fn minimum_text_parts<F>(
        &self,
        input: &optimizer::TextTables<'_>,
        lengths: &mut PartLengths<'_, optimizer::Start, F>,
        range: RangeInclusive<QrVersion>,
        regime: SequenceRegime,
    ) -> Option<usize>
    where
        F: FnMut(usize, QrVersion, optimizer::Start, usize) -> Vec<usize>, {
        let length = input.len();
        let mut layer = vec![(0, false)];

        for count in 1..=16 {
            let mut farthest = [None; 2];

            for &(start, eci_in_force) in &layer {
                for (end, leaves_eci) in self
                    .text_part_ends(input, lengths, start, eci_in_force, regime, range.clone())
                    .into_iter()
                    .flatten()
                {
                    if end == length {
                        return Some(count);
                    }

                    let slot = &mut farthest[usize::from(leaves_eci)];

                    if slot.is_none_or(|current| end > current) {
                        *slot = Some(end);
                    }
                }
            }

            // A start without an ECI in force dominates one with it at the same or a nearer end.
            layer.clear();
            layer.extend(farthest[0].map(|end| (end, false)));

            if let Some(end) = farthest[1]
                && farthest[0].is_none_or(|free| end > free)
            {
                layer.push((end, true));
            }

            if layer.is_empty() {
                return None;
            }
        }

        None
    }

    // Finds the farthest ends one text part can reach from a start, each with whether it may leave an ECI in force.
    // A start that may leave an ECI in force is only listed when it reaches farther than the starts that cannot.
    fn text_part_ends<F>(
        &self,
        input: &optimizer::TextTables<'_>,
        lengths: &mut PartLengths<'_, optimizer::Start, F>,
        start: usize,
        eci_in_force: bool,
        regime: SequenceRegime,
        range: RangeInclusive<QrVersion>,
    ) -> [Option<(usize, bool)>; 2]
    where
        F: FnMut(usize, QrVersion, optimizer::Start, usize) -> Vec<usize>, {
        // Numeric mode gives the largest possible scalar capacity for any text input.
        let high =
            input.len().min(start.saturating_add(self.qr_character_upper_bound(*range.end())));
        let mut result = [None; 2];
        let mut farthest = None;

        for (index, &(mode, leaves_eci)) in regime.starts(eci_in_force).iter().enumerate() {
            // Without a character in reach that an ECI could help, a plan allowed to declare one reaches no farther.
            if leaves_eci && !eci_in_force && !input.eci_may_help(&(start..high)) {
                continue;
            }

            let end = self.farthest_part_end(lengths, start, mode, range.clone());

            if let Some(end) = end
                && farthest.is_none_or(|farthest| end > farthest)
            {
                result[index] = Some((end, leaves_eci));
                farthest = Some(end);
            }
        }

        result
    }

    fn minimum_area_byte_partition<F>(
        &self,
        lengths: &mut PartLengths<'_, (), F>,
        length: usize,
        part_count: usize,
        range: RangeInclusive<QrVersion>,
    ) -> Option<Vec<(usize, usize)>>
    where
        F: FnMut(usize, QrVersion, (), usize) -> Vec<usize>, {
        let earliest_starts = earliest_part_starts(length, part_count, |start| {
            self.farthest_part_end(lengths, start, (), range.clone())
        });

        // Byte data never declares an ECI, so every part ends without one in force.
        let (_, parts) = minimum_area_partition(&earliest_starts, range, |start, _, version| {
            let end = self.farthest_part_end(lengths, start, (), version..=version);

            [end.map(|end| (end, false)), None]
        })?;

        Some(parts)
    }

    fn minimum_area_text_partition<F>(
        &self,
        input: &optimizer::TextTables<'_>,
        lengths: &mut PartLengths<'_, optimizer::Start, F>,
        part_count: usize,
        range: RangeInclusive<QrVersion>,
        regime: SequenceRegime,
    ) -> Option<(usize, Vec<(usize, usize)>)>
    where
        F: FnMut(usize, QrVersion, optimizer::Start, usize) -> Vec<usize>, {
        // A part reaches farthest without an ECI in force, so the boundaries hold for both states.
        let earliest_starts = earliest_part_starts(input.len(), part_count, |start| {
            self.text_part_ends(input, lengths, start, false, regime, range.clone())
                .into_iter()
                .flatten()
                .map(|(end, _)| end)
                .max()
        });

        minimum_area_partition(&earliest_starts, range, |start, eci_in_force, version| {
            self.text_part_ends(input, lengths, start, eci_in_force, regime, version..=version)
        })
    }

    #[inline]
    const fn qr_character_upper_bound(&self, version: QrVersion) -> usize {
        model2::data_codewords(version, self.error_correction) * 8 * 3 / 10 + 2
    }

    fn encode_optimized_bytes(
        &self,
        data: &[u8],
        structured_append: Option<StructuredAppendInfo>,
    ) -> Result<Symbol, EncodeError> {
        self.encode_qr_range(
            |version, max_bits| {
                optimizer::bytes(
                    data,
                    optimizer::Profile::qr(version),
                    self.fnc1.is_some(),
                    max_bits,
                )
            },
            structured_append,
        )
    }

    // Returns the most segment bits that fit the version after the symbol headers.
    #[inline]
    const fn max_segment_bits(&self, version: QrVersion, structured_append: bool) -> usize {
        model2::data_codewords(version, self.error_correction) * 8
            - model2::header_bits(self.fnc1, structured_append)
    }

    // Splits the version range into the parts that share one plan, because character count indicator widths change only at versions 10 and 27.
    // Each part comes with the most segment bits worth planning, and the last part has no limit so that a capacity error reports the exact size.
    fn version_groups(
        &self,
        structured_append: bool,
    ) -> impl Iterator<Item = (RangeInclusive<QrVersion>, usize)> {
        let (first, last) = (self.versions.start().0, self.versions.end().0);

        VERSION_GROUP_STARTS.windows(2).filter_map(move |bounds| {
            let start = first.max(bounds[0]);
            let end = last.min(bounds[1] - 1);

            (start <= end).then(|| {
                let max_bits = if end == last {
                    usize::MAX
                } else {
                    self.max_segment_bits(QrVersion(end), structured_append)
                };

                (QrVersion(start)..=QrVersion(end), max_bits)
            })
        })
    }

    fn encode_qr_range<F>(
        &self,
        mut segments: F,
        structured_append: Option<StructuredAppendInfo>,
    ) -> Result<Symbol, EncodeError>
    where
        F: FnMut(QrVersion, usize) -> Result<Vec<Segment>, EncodeError>, {
        if self.versions.start() > self.versions.end() {
            return Err(EncodeError::InvalidVersionRange);
        }

        let mut last_error = None;

        for (versions, max_bits) in self.version_groups(structured_append.is_some()) {
            // The last group always has the final error, so an earlier group may stop planning once its largest version is full.
            let candidate = match segments(*versions.start(), max_bits) {
                Ok(candidate) => candidate,
                Err(
                    error @ EncodeError::DataTooLong {
                        ..
                    },
                ) => {
                    last_error = Some(error);
                    continue;
                },
                Err(error) => return Err(error),
            };

            for value in versions.start().0..=versions.end().0 {
                match model2::encode(
                    &candidate,
                    QrVersion(value),
                    self.error_correction,
                    self.mask,
                    self.boost_error_correction,
                    self.fnc1,
                    structured_append,
                ) {
                    Ok(symbol) => return Ok(symbol),
                    Err(
                        error @ EncodeError::DataTooLong {
                            ..
                        },
                    ) => last_error = Some(error),
                    Err(error) => return Err(error),
                }
            }
        }

        // The version range is verified to be non-empty, so at least one capacity error was stored.
        Err(last_error.unwrap_or(EncodeError::InvalidVersionRange))
    }

    // Encodes the input as one symbol, or returns `None` when no version can hold it.
    // The caller then splits the input instead of reporting the capacity error, so planning may stop once the largest version is full.
    fn encode_single_symbol<F>(
        &self,
        length: usize,
        mut segments: F,
    ) -> Result<Option<Symbol>, EncodeError>
    where
        F: FnMut(QrVersion, usize) -> Result<Vec<Segment>, EncodeError>, {
        if length > self.input_capacity_upper_bound(false)?.0 {
            return Ok(None);
        }

        let limit = self.max_segment_bits(*self.versions.end(), false);

        match self.encode_qr_range(|version, max_bits| segments(version, max_bits.min(limit)), None)
        {
            Ok(symbol) => Ok(Some(symbol)),
            Err(EncodeError::DataTooLong {
                ..
            }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn encode_segments_with_header(
        &self,
        segments: &[Segment],
        structured_append: Option<StructuredAppendInfo>,
    ) -> Result<Symbol, EncodeError> {
        let segments = normalize_fnc1_segments(segments, self.fnc1.is_some())?;

        self.encode_qr_range(|_, _| Ok(segments.to_vec()), structured_append)
    }
}

/// Configures and encodes Rectangular Micro QR Code symbols.
#[cfg(feature = "rmqr")]
#[derive(Clone, Debug)]
pub struct RmqrEncoder {
    error_correction:       RmqrErrorCorrection,
    versions:               RangeInclusive<RmqrVersion>,
    boost_error_correction: bool,
    fnc1:                   Option<Fnc1>,
}

#[cfg(feature = "rmqr")]
impl RmqrEncoder {
    /// Creates an encoder that considers every rMQR version.
    #[inline]
    pub const fn new(error_correction: RmqrErrorCorrection) -> Self {
        Self {
            error_correction,
            versions: RmqrVersion::MIN..=RmqrVersion::MAX,
            boost_error_correction: true,
            fnc1: None,
        }
    }

    /// Selects one exact rMQR version.
    #[must_use]
    #[inline]
    pub const fn version(mut self, version: RmqrVersion) -> Self {
        self.versions = version..=version;
        self
    }

    /// Selects an inclusive range in rMQR format indicator order.
    #[must_use]
    #[inline]
    pub const fn version_range(mut self, versions: RangeInclusive<RmqrVersion>) -> Self {
        self.versions = versions;
        self
    }

    /// Enables or disables upgrading Medium error correction to High when the selected version has room.
    #[must_use]
    #[inline]
    pub const fn boost_error_correction(mut self, boost: bool) -> Self {
        self.boost_error_correction = boost;
        self
    }

    /// Sets the FNC1 interpretation applied to the complete symbol.
    #[must_use]
    #[inline]
    pub const fn fnc1(mut self, fnc1: Option<Fnc1>) -> Self {
        self.fnc1 = fnc1;
        self
    }

    /// Encodes raw bytes with globally optimized Numeric, Alphanumeric and Byte segments.
    pub fn encode_bytes(&self, data: impl AsRef<[u8]>) -> Result<Symbol, EncodeError> {
        let data = data.as_ref();
        let (capacity, capacity_bits) = self.input_capacity_upper_bound()?;

        ensure_input_length(data.len(), capacity, capacity_bits, 1)?;
        self.encode_optimized(|version| {
            optimizer::bytes(
                data,
                optimizer::Profile::rmqr(rmqr::cci(version)),
                self.fnc1.is_some(),
                usize::MAX,
            )
        })
    }

    /// Encodes text with globally optimized character modes and ECI transitions.
    pub fn encode_text(&self, text: impl AsRef<str>) -> Result<Symbol, EncodeError> {
        let text = text.as_ref();
        let (capacity, capacity_bits) = self.input_capacity_upper_bound()?;

        ensure_input_length(text.chars().count(), capacity, capacity_bits, 1)?;

        let tables = optimizer::TextTables::new(text, self.fnc1.is_some());

        self.encode_optimized(|version| {
            optimizer::text(
                &tables,
                optimizer::Profile::rmqr(rmqr::cci(version)),
                optimizer::Start::Free,
                usize::MAX,
            )
        })
    }

    /// Encodes a value after converting it to its QR Code text representation.
    #[inline]
    pub fn encode_to_qr_text<T: ToQRText + ?Sized>(
        &self,
        value: &T,
    ) -> Result<Symbol, EncodeError> {
        let text = value.to_qr_text();
        self.encode_text(&text)
    }

    /// Encodes explicit segments without changing their boundaries.
    ///
    /// The segments are written as given, so keep a Kanji segment after an explicit Shift JIS ECI segment unless the symbol has no ECI segment at all.
    /// With FNC1 set, a percent sign in an Alphanumeric segment is literal data and is written doubled, so put a GS separator (`0x1D`) in a Byte segment.
    pub fn encode_segments(&self, segments: &[Segment]) -> Result<Symbol, EncodeError> {
        let segments = normalize_fnc1_segments(segments, self.fnc1.is_some())?;

        self.encode_candidates(|version| {
            rmqr::encode(
                &segments,
                version,
                self.error_correction,
                self.boost_error_correction,
                self.fnc1,
            )
        })
    }

    fn input_capacity_upper_bound(&self) -> Result<(usize, usize), EncodeError> {
        let versions = self.candidates()?;
        let mut result = None;

        for version in versions {
            let capacity_bits = rmqr::data_codewords(version, self.error_correction) * 8;
            let overhead_bits =
                3 + usize::from(rmqr::cci(version)[0]) + rmqr::header_bits(self.fnc1);
            let capacity = numeric_character_capacity(capacity_bits, overhead_bits);

            if result.is_none_or(|(best, _)| capacity > best) {
                result = Some((capacity, capacity_bits));
            }
        }

        result.ok_or(EncodeError::InvalidVersionRange)
    }

    // Segments are planned once per character count indicator profile, because versions sharing one profile share their plan.
    fn encode_optimized<F>(&self, mut optimize: F) -> Result<Symbol, EncodeError>
    where
        F: FnMut(RmqrVersion) -> Result<Vec<Segment>, EncodeError>, {
        let mut cache: Vec<([u8; 4], Vec<Segment>)> = Vec::with_capacity(15);

        self.encode_candidates(|version| {
            let profile = rmqr::cci(version);
            let index = match cache.iter().position(|(cci, _)| *cci == profile) {
                Some(index) => index,
                None => {
                    cache.push((profile, optimize(version)?));
                    cache.len() - 1
                },
            };

            rmqr::encode(
                &cache[index].1,
                version,
                self.error_correction,
                self.boost_error_correction,
                self.fnc1,
            )
        })
    }

    // Tries every candidate version in area order and keeps the last capacity error for the caller.
    fn encode_candidates<F>(&self, mut encode: F) -> Result<Symbol, EncodeError>
    where
        F: FnMut(RmqrVersion) -> Result<Symbol, EncodeError>, {
        let versions = self.candidates()?;
        let mut last_error = None;

        for version in versions {
            match encode(version) {
                Ok(symbol) => return Ok(symbol),
                Err(
                    error @ EncodeError::DataTooLong {
                        ..
                    },
                ) => last_error = Some(error),
                Err(error) => return Err(error),
            }
        }

        Err(last_error.unwrap_or(EncodeError::InvalidVersionRange))
    }

    fn candidates(&self) -> Result<Vec<RmqrVersion>, EncodeError> {
        if self.versions.start() > self.versions.end() {
            return Err(EncodeError::InvalidVersionRange);
        }

        Ok(RmqrVersion::ALL_BY_AREA
            .into_iter()
            .filter(|version| self.versions.contains(version))
            .collect())
    }
}

/// Configures and encodes Micro QR Code symbols.
#[cfg(feature = "micro-qr")]
#[derive(Clone, Debug)]
pub struct MicroEncoder {
    error_correction:       MicroErrorCorrection,
    versions:               RangeInclusive<MicroVersion>,
    mask:                   Option<MicroMask>,
    boost_error_correction: bool,
}

#[cfg(feature = "micro-qr")]
impl MicroEncoder {
    /// Creates an encoder with automatic mask selection and all Micro QR Code versions.
    #[inline]
    pub const fn new(error_correction: MicroErrorCorrection) -> Self {
        Self {
            error_correction,
            versions: MicroVersion::MIN..=MicroVersion::MAX,
            mask: None,
            boost_error_correction: true,
        }
    }

    /// Selects one exact Micro QR Code version.
    #[must_use]
    #[inline]
    pub const fn version(mut self, version: MicroVersion) -> Self {
        self.versions = version..=version;
        self
    }

    /// Selects the inclusive Micro QR Code version range considered during encoding.
    #[must_use]
    #[inline]
    pub const fn version_range(mut self, versions: RangeInclusive<MicroVersion>) -> Self {
        self.versions = versions;
        self
    }

    /// Forces an exact mask instead of selecting one automatically.
    #[must_use]
    #[inline]
    pub const fn mask(mut self, mask: MicroMask) -> Self {
        self.mask = Some(mask);
        self
    }

    /// Enables or disables upgrading the error correction level when the selected version has room.
    #[must_use]
    #[inline]
    pub const fn boost_error_correction(mut self, boost: bool) -> Self {
        self.boost_error_correction = boost;
        self
    }

    /// Encodes raw bytes with globally optimized modes supported by each candidate version.
    pub fn encode_bytes(&self, data: impl AsRef<[u8]>) -> Result<Symbol, EncodeError> {
        let data = data.as_ref();
        let (version, capacity, capacity_bits) = self.input_capacity_upper_bound()?;

        micro::check_bytes(data, version, capacity, capacity_bits)?;

        self.encode_range(|version| micro::optimize(data, version))
    }

    /// Encodes text with globally optimized modes supported by each candidate version.
    pub fn encode_text(&self, text: impl AsRef<str>) -> Result<Symbol, EncodeError> {
        let text = text.as_ref();
        let (version, capacity, capacity_bits) = self.input_capacity_upper_bound()?;
        let input = micro::Text::new(text, version, capacity, capacity_bits)?;

        self.encode_range(|version| micro::optimize_text(&input, version))
    }

    /// Encodes a value after converting it to its QR Code text representation.
    #[inline]
    pub fn encode_to_qr_text<T: ToQRText + ?Sized>(
        &self,
        value: &T,
    ) -> Result<Symbol, EncodeError> {
        let text = value.to_qr_text();
        self.encode_text(&text)
    }

    /// Encodes explicit segments without changing their boundaries.
    ///
    /// The segments are written as given, so avoid Byte segments holding E0 to EB in a symbol with Kanji segments, because readers could take them for Shift JIS lead bytes.
    /// An empty Numeric segment is left out, because Micro QR Code writes it with the same bits as the terminator.
    pub fn encode_segments(&self, segments: &[Segment]) -> Result<Symbol, EncodeError> {
        self.encode_range(|_| {
            Ok(segments
                .iter()
                .filter(|segment| segment.mode != Mode::Numeric || segment.character_count > 0)
                .cloned()
                .collect())
        })
    }

    // Returns the candidate version holding the most characters, which is also the most permissive one.
    fn input_capacity_upper_bound(&self) -> Result<(MicroVersion, usize, usize), EncodeError> {
        if self.versions.start() > self.versions.end() {
            return Err(EncodeError::InvalidVersionRange);
        }

        micro_versions(self.versions.clone())
            .filter_map(|version| {
                micro::input_capacity_upper_bound(version, self.error_correction)
                    .map(|(capacity, capacity_bits)| (version, capacity, capacity_bits))
            })
            .max_by_key(|&(_, capacity, _)| capacity)
            .ok_or(EncodeError::UnsupportedErrorCorrection {
                version:          SymbolVersion::Micro(*self.versions.end()),
                error_correction: self.error_correction.into(),
            })
    }

    fn encode_range<F>(&self, mut segments: F) -> Result<Symbol, EncodeError>
    where
        F: FnMut(MicroVersion) -> Result<Vec<Segment>, EncodeError>, {
        if self.versions.start() > self.versions.end() {
            return Err(EncodeError::InvalidVersionRange);
        }

        let mut last_error = None;
        let mut unsupported_error = None;

        // Unsupported modes and error correction levels eliminate only the current candidate version.
        for version in micro_versions(self.versions.clone()) {
            if micro::input_capacity_upper_bound(version, self.error_correction).is_none() {
                unsupported_error = Some(EncodeError::UnsupportedErrorCorrection {
                    version:          SymbolVersion::Micro(version),
                    error_correction: self.error_correction.into(),
                });
                continue;
            }

            let result = segments(version).and_then(|segments| {
                micro::encode(
                    &segments,
                    version,
                    self.error_correction,
                    self.mask,
                    self.boost_error_correction,
                )
            });

            match result {
                Ok(symbol) => return Ok(symbol),
                Err(error) if candidate_rejection(&error) => last_error = Some(error),
                Err(error) => return Err(error),
            }
        }

        // The reason why a supported version rejects the data is more useful than a version without the error correction level.
        Err(last_error.or(unsupported_error).unwrap_or(EncodeError::InvalidVersionRange))
    }
}

/// Tries a configured Micro QR Code encoder before a configured Model 2 QR Code encoder, unless the Model 2 encoder requires FNC1.
#[cfg(all(feature = "qr", feature = "micro-qr"))]
#[derive(Clone, Debug)]
pub struct AutoEncoder {
    qr:    QrEncoder,
    micro: MicroEncoder,
}

#[cfg(all(feature = "qr", feature = "micro-qr"))]
impl AutoEncoder {
    /// Creates an encoder from independently configured Model 2 and Micro QR Code encoders.
    #[inline]
    pub const fn new(qr: QrEncoder, micro: MicroEncoder) -> Self {
        Self {
            qr,
            micro,
        }
    }

    /// Encodes raw bytes using the smallest eligible symbol family.
    pub fn encode_bytes(&self, data: impl AsRef<[u8]>) -> Result<Symbol, EncodeError> {
        let data = data.as_ref();
        if self.qr.fnc1.is_some() {
            return self.qr.encode_bytes(data);
        }
        match self.micro.encode_bytes(data) {
            Ok(symbol) => Ok(symbol),
            Err(error) if candidate_rejection(&error) => self.qr.encode_bytes(data),
            Err(error) => Err(error),
        }
    }

    /// Encodes text using the smallest eligible symbol family.
    pub fn encode_text(&self, text: impl AsRef<str>) -> Result<Symbol, EncodeError> {
        let text = text.as_ref();
        if self.qr.fnc1.is_some() {
            return self.qr.encode_text(text);
        }
        match self.micro.encode_text(text) {
            Ok(symbol) => Ok(symbol),
            Err(error) if candidate_rejection(&error) => self.qr.encode_text(text),
            Err(error) => Err(error),
        }
    }

    /// Encodes a value after converting it to its QR Code text representation once.
    #[inline]
    pub fn encode_to_qr_text<T: ToQRText + ?Sized>(
        &self,
        value: &T,
    ) -> Result<Symbol, EncodeError> {
        let text = value.to_qr_text();
        self.encode_text(&text)
    }

    /// Encodes explicit segments using the smallest eligible symbol family.
    pub fn encode_segments(&self, segments: &[Segment]) -> Result<Symbol, EncodeError> {
        if self.qr.fnc1.is_some() {
            return self.qr.encode_segments(segments);
        }
        match self.micro.encode_segments(segments) {
            Ok(symbol) => Ok(symbol),
            Err(error) if candidate_rejection(&error) => self.qr.encode_segments(segments),
            Err(error) => Err(error),
        }
    }
}

#[cfg(feature = "qr")]
#[derive(Clone, Copy)]
struct PartitionState {
    end:          usize,
    area:         usize,
    previous:     usize,
    // Whether an ECI is in force at the end, so the next part must declare one again.
    eci_in_force: bool,
}

// Finds the earliest start from which each number of parts can still reach the end, indexed by that number.
// A later start never reaches less far, so every boundary can be bisected.
#[cfg(feature = "qr")]
fn earliest_part_starts<F>(length: usize, part_count: usize, mut farthest_end: F) -> Vec<usize>
where
    F: FnMut(usize) -> Option<usize>, {
    let mut result = Vec::with_capacity(part_count);
    let mut target = length;

    result.push(target);

    for _ in 1..part_count {
        let mut low = 0;
        let mut high = target;

        while low < high {
            let middle = low + (high - low) / 2;

            if farthest_end(middle).is_some_and(|end| end >= target) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }

        target = low;
        result.push(target);
    }

    result
}

// Finds the partition with the smallest total symbol area, and returns that area with the parts.
// `earliest_starts` holds one entry per part, so states that the remaining parts cannot finish are dropped early.
// `part_ends` lists the farthest ends one part can reach from a start in one version, each with the ECI state it leaves.
#[cfg(feature = "qr")]
fn minimum_area_partition<F>(
    earliest_starts: &[usize],
    range: RangeInclusive<QrVersion>,
    mut part_ends: F,
) -> Option<(usize, Vec<(usize, usize)>)>
where
    F: FnMut(usize, bool, QrVersion) -> [Option<(usize, bool)>; 2], {
    // Each layer represents one additional symbol in the fixed-size Structured Append sequence.
    let mut layers = vec![vec![PartitionState {
        end:          0,
        area:         0,
        previous:     0,
        eci_in_force: false,
    }]];

    for &earliest_end in earliest_starts.iter().rev() {
        let previous_layer = layers.last().expect("the initial layer exists");
        let mut by_end = BTreeMap::new();

        for (previous, state) in previous_layer.iter().enumerate() {
            for value in range.start().value()..=range.end().value() {
                let version = QrVersion(value);
                let size = version.size();

                for (end, eci_in_force) in
                    part_ends(state.end, state.eci_in_force, version).into_iter().flatten()
                {
                    if end < earliest_end {
                        continue;
                    }

                    let candidate = PartitionState {
                        end,
                        area: state.area + size * size,
                        previous,
                        eci_in_force,
                    };

                    // The key orders states without an ECI in force after the others at the same end, so they come first in reverse.
                    by_end
                        .entry((end, !eci_in_force))
                        .and_modify(|current: &mut PartitionState| {
                            if candidate.area < current.area {
                                *current = candidate;
                            }
                        })
                        .or_insert(candidate);
                }
            }
        }

        let mut best_free_area = usize::MAX;
        let mut best_area = usize::MAX;
        let mut layer = Vec::new();

        // A state that reaches farther with no greater area dominates every earlier state, unless only the earlier one is free of an ECI in force.
        for state in by_end.into_values().rev() {
            if state.eci_in_force {
                if state.area < best_area {
                    best_area = state.area;
                    layer.push(state);
                }
            } else if state.area < best_free_area {
                best_free_area = state.area;
                best_area = best_area.min(state.area);
                layer.push(state);
            }
        }

        layer.reverse();
        layers.push(layer);
    }

    // Every state of the last layer ends at the end of the data.
    let (mut state_index, area) = layers
        .last()?
        .iter()
        .enumerate()
        .map(|(index, state)| (index, state.area))
        .min_by_key(|&(_, area)| area)?;

    let mut result = Vec::with_capacity(earliest_starts.len());

    for layer_index in (1..layers.len()).rev() {
        let state = layers[layer_index][state_index];
        let previous = layers[layer_index - 1][state.previous];
        result.push((previous.end, state.end));
        state_index = state.previous;
    }

    result.reverse();

    Some((area, result))
}

// Finds the smallest largest version that still reaches the wanted symbol count, because raising it never adds symbols.
#[cfg(feature = "qr")]
fn smallest_version_cap<F>(
    range: &RangeInclusive<QrVersion>,
    mut reaches_count: F,
) -> Option<QrVersion>
where
    F: FnMut(QrVersion) -> bool, {
    let mut low = range.start().value();
    let mut high = range.end().value();
    let mut result = None;

    while low <= high {
        let middle = low + (high - low) / 2;

        if reaches_count(QrVersion(middle)) {
            result = Some(QrVersion(middle));
            high = middle - 1;
        } else {
            low = middle + 1;
        }
    }

    result
}

#[cfg(feature = "micro-qr")]
fn micro_versions(versions: RangeInclusive<MicroVersion>) -> impl Iterator<Item = MicroVersion> {
    let start = *versions.start();
    let end = *versions.end();

    [MicroVersion::M1, MicroVersion::M2, MicroVersion::M3, MicroVersion::M4]
        .into_iter()
        .filter(move |version| *version >= start && *version <= end)
}

#[cfg(feature = "micro-qr")]
#[inline]
const fn candidate_rejection(error: &EncodeError) -> bool {
    matches!(
        error,
        EncodeError::DataTooLong { .. }
            | EncodeError::UnsupportedMode { .. }
            | EncodeError::UnsupportedErrorCorrection { .. }
            | EncodeError::TextNotRepresentable { .. }
    )
}

// The first version of each character count indicator group, followed by the end of the last group.
#[cfg(feature = "qr")]
const VERSION_GROUP_STARTS: [u8; 4] = [1, 10, 27, 41];

#[cfg(feature = "qr")]
#[inline]
const fn version_group(version: QrVersion) -> usize {
    if version.0 <= 9 {
        0
    } else if version.0 <= 26 {
        1
    } else {
        2
    }
}

#[cfg(feature = "qr")]
#[inline]
const fn validate_part_count(count: usize) -> Result<(), EncodeError> {
    if count >= 1 && count <= 16 {
        Ok(())
    } else {
        Err(EncodeError::InvalidStructuredAppendPartCount {
            count,
        })
    }
}

// Caches the longest part from one start per version group and key, so partition probes share one optimizer run.
#[cfg(feature = "qr")]
struct PartLengths<'a, K, F> {
    encoder: &'a QrEncoder,
    costs:   F,
    lengths: BTreeMap<(usize, usize, K), [usize; 17]>,
}

#[cfg(feature = "qr")]
impl<'a, K: Copy + Ord, F: FnMut(usize, QrVersion, K, usize) -> Vec<usize>> PartLengths<'a, K, F> {
    // `costs` returns the fewest bits of every prefix from a start, for prefixes up to the given number of bits.
    #[inline]
    fn new(encoder: &'a QrEncoder, costs: F) -> Self {
        Self {
            encoder,
            costs,
            lengths: BTreeMap::new(),
        }
    }

    // Returns the length of the longest part from `start` that fits the version, or zero when none fits.
    fn get(&mut self, start: usize, version: QrVersion, key: K) -> usize {
        let group = version_group(version);
        let first = VERSION_GROUP_STARTS[group];

        let lengths = self.lengths.entry((start, group, key)).or_insert_with(|| {
            let encoder = self.encoder;
            // Probes ask for different version ranges, so an entry covers every version of the group that the encoder may use.
            let last = (VERSION_GROUP_STARTS[group + 1] - 1).min(encoder.versions.end().value());
            let max_bits = encoder.max_segment_bits(QrVersion(last), true);
            let costs = (self.costs)(start, QrVersion(last), key, max_bits);
            let mut lengths = [0; 17];

            for (length, value) in lengths.iter_mut().zip(first..=last) {
                let max_bits = encoder.max_segment_bits(QrVersion(value), true);

                // Prefix costs never decrease, so the prefixes that fit all come before the ones that do not.
                *length = costs[1..].partition_point(|&bits| bits <= max_bits);
            }

            lengths
        });

        lengths[usize::from(version.value() - first)]
    }
}

// The parts planned for a Structured Append text sequence, with its largest version and total area.
#[cfg(feature = "qr")]
struct SequencePlan {
    version: QrVersion,
    area:    usize,
    parts:   Vec<(QrVersion, Vec<Segment>)>,
}

// The character ranges chosen for an automatically split Structured Append text sequence, with its symbol count, largest version and total area.
#[cfg(feature = "qr")]
struct SequencePartition {
    count:   usize,
    version: QrVersion,
    area:    usize,
    parts:   Vec<(usize, usize)>,
}

// The ECI layouts a Structured Append text sequence can use, because a reader joins its parts into one data stream.
#[cfg(feature = "qr")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SequenceRegime {
    // No part declares an ECI, so Kanji mode without an ECI header reads as Shift JIS throughout the sequence.
    #[cfg(feature = "kanji")]
    Legacy,
    // Kanji mode follows an explicit Shift JIS ECI, and every part after the first ECI declares its own.
    Standard,
}

#[cfg(feature = "qr")]
impl SequenceRegime {
    #[cfg(feature = "kanji")]
    const ALL: [Self; 2] = [Self::Legacy, Self::Standard];
    #[cfg(not(feature = "kanji"))]
    const ALL: [Self; 1] = [Self::Standard];

    // Lists the start modes of a part, each with whether its plan may leave an ECI in force for the next part.
    #[inline]
    const fn starts(self, eci_in_force: bool) -> &'static [(optimizer::Start, bool)] {
        match self {
            #[cfg(feature = "kanji")]
            Self::Legacy => &[(optimizer::Start::Legacy, false)],
            // A part after an ECI must declare it again right after the Structured Append header.
            Self::Standard if eci_in_force => &[(optimizer::Start::Explicit, true)],
            Self::Standard => {
                &[(optimizer::Start::DefaultEciFree, false), (optimizer::Start::Default, true)]
            },
        }
    }

    // Reports whether this layout can hold every character and may do better than the standard layout.
    #[cfg_attr(not(feature = "kanji"), allow(unused_variables))]
    fn suits(self, parts: &[&str]) -> bool {
        match self {
            // Without any Kanji character, the standard layout already covers every plan without ECI headers.
            #[cfg(feature = "kanji")]
            Self::Legacy => {
                let mut has_kanji = false;

                for character in parts.iter().flat_map(|part| part.chars()) {
                    if kanji_encoding(character).is_some() {
                        has_kanji = true;
                    } else if !is_legacy_byte_character(character) {
                        return false;
                    }
                }

                has_kanji
            },
            Self::Standard => true,
        }
    }
}
