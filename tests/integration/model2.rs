use std::cell::Cell;

use qrcode_generator::{
    EncodeError, Segment, SymbolErrorCorrection, SymbolVersion, ToQRText,
    qr::{ApplicationIndicator, EciAssignment, Encoder, ErrorCorrection, Fnc1, Mask, Version},
};

use super::{
    common::{decode_model2, decode_quircs, decode_square, matrix_rows, render_square},
    vectors::{ANNEX_QR_V1_M, QR_CAPACITIES},
};

const LEVELS: [ErrorCorrection; 4] = [
    ErrorCorrection::Low,
    ErrorCorrection::Medium,
    ErrorCorrection::Quartile,
    ErrorCorrection::High,
];

// Builds a single-mode segment of `count` characters for the capacity boundary test.
fn capacity_segment(mode: usize, count: usize) -> Option<Segment> {
    match mode {
        0 => Some(Segment::numeric("1".repeat(count)).unwrap()),
        1 => Some(Segment::alphanumeric("A".repeat(count)).unwrap()),
        2 => Some(Segment::bytes(vec![b'a'; count])),
        #[cfg(feature = "kanji")]
        3 => Some(Segment::kanji("点".repeat(count)).unwrap()),
        _ => None,
    }
}

// Every version and error correction level encodes and decodes back to the original text.
#[test]
fn every_version_and_error_correction_level_round_trips() {
    for value in 1..=40 {
        let version = Version::new(value).unwrap();

        for error_correction in LEVELS {
            let symbol = Encoder::new(error_correction)
                .version(version)
                .boost_error_correction(false)
                .encode_text("1")
                .unwrap();
            let (image, size) = render_square(&symbol, 4);

            assert_eq!(SymbolVersion::Qr(version), symbol.version());
            assert_eq!(SymbolErrorCorrection::from(error_correction), symbol.error_correction());
            assert_eq!("1", decode_square(image, size), "version {value} {error_correction:?}");
        }
    }
}

// The ISO capacity is the largest input that fits: one more character overflows every mode and level.
#[test]
fn iso_capacity_boundaries_hold() {
    for &(value, ecl, capacities) in QR_CAPACITIES {
        let encoder = Encoder::new(LEVELS[usize::from(ecl)])
            .version(Version::new(value).unwrap())
            .mask(Mask::new(0).unwrap())
            .boost_error_correction(false);

        for (mode, &capacity) in capacities.iter().enumerate() {
            let capacity = usize::from(capacity);

            let Some(fitting) = capacity_segment(mode, capacity) else {
                continue;
            };
            let overflowing = capacity_segment(mode, capacity + 1).unwrap();

            assert!(
                encoder.encode_segments(&[fitting]).is_ok(),
                "v{value} ecl {ecl} mode {mode} should fit {capacity}"
            );
            assert!(
                matches!(
                    encoder.encode_segments(&[overflowing]),
                    Err(EncodeError::DataTooLong { .. })
                ),
                "v{value} ecl {ecl} mode {mode} should reject {}",
                capacity + 1
            );
        }
    }
}

// The version 1-M Annex I reference symbol is reproduced module for module.
#[test]
fn annex_i_v1_m_matrix_matches() {
    let symbol = Encoder::new(ErrorCorrection::Medium)
        .version(Version::new(1).unwrap())
        .mask(Mask::new(2).unwrap())
        .boost_error_correction(false)
        .encode_segments(&[Segment::numeric("01234567").unwrap()])
        .unwrap();

    assert_eq!(ANNEX_QR_V1_M.as_slice(), matrix_rows(&symbol));
}

// Every one of the eight data masks can be forced and still decodes.
#[test]
fn every_forced_mask_round_trips() {
    for mask in 0..8 {
        let symbol = Encoder::new(ErrorCorrection::Medium)
            .mask(Mask::new(mask).unwrap())
            .encode_text("MASK TEST 123")
            .unwrap();
        assert_eq!(mask, symbol.mask());

        let (image, size) = render_square(&symbol, 6);
        assert_eq!("MASK TEST 123", decode_square(image, size), "mask {mask}");
    }
}

// The optimizer picks compact modes, so the symbol stays smaller than a plain byte encoding would allow.
#[test]
fn optimizer_chooses_compact_modes() {
    let encoder = Encoder::new(ErrorCorrection::Low).boost_error_correction(false);

    // 100 digits fit version 3 in Numeric mode; as bytes they would need version 5.
    let numeric = encoder.encode_text("1".repeat(100)).unwrap();
    assert_eq!(SymbolVersion::Qr(Version::new(3).unwrap()), numeric.version());

    // 60 letters fit version 3 in Alphanumeric mode; as bytes they would need version 4.
    let alphanumeric = encoder.encode_text("A".repeat(60)).unwrap();
    assert_eq!(SymbolVersion::Qr(Version::new(3).unwrap()), alphanumeric.version());
}

// Version 1, 7 and 40 decode through the independent quircs reader as well.
#[test]
fn representative_versions_round_trip_through_quircs() {
    for value in [1, 7, 40] {
        let text = format!("MODEL 2 VERSION {value}");
        let symbol = Encoder::new(ErrorCorrection::Medium)
            .version(Version::new(value).unwrap())
            .boost_error_correction(false)
            .encode_text(&text)
            .unwrap();
        let (image, size) = render_square(&symbol, 5);

        assert_eq!(text.as_bytes(), decode_quircs(&image, size));
    }
}

// A near-capacity payload that spans several error correction blocks still decodes.
#[test]
fn near_capacity_multiblock_payload_round_trips() {
    let data = vec![b'a'; 151];
    let symbol = Encoder::new(ErrorCorrection::Quartile)
        .version(Version::new(10).unwrap())
        .boost_error_correction(false)
        .encode_bytes(&data)
        .unwrap();
    let (image, size) = render_square(&symbol, 5);

    assert_eq!(data, decode_quircs(&image, size));
}

// UTF-8 text, raw binary, GS1 FNC1 and explicit segments each round trip through a decoder.
#[test]
fn utf8_binary_fnc1_and_explicit_segments_round_trip() {
    let text = "QR Code 😀 café";
    let symbol = Encoder::new(ErrorCorrection::Medium).encode_text(text).unwrap();
    let (image, size) = render_square(&symbol, 8);
    assert_eq!(text, decode_square(image, size));

    let data = b"binary\0payload\xFF";
    let symbol = Encoder::new(ErrorCorrection::Quartile).encode_bytes(data).unwrap();
    let (image, size) = render_square(&symbol, 8);
    assert_eq!(data.as_slice(), decode_quircs(&image, size));

    let gs1 = b"0101234567890128\x1D10ABC";
    let symbol =
        Encoder::new(ErrorCorrection::Medium).fnc1(Some(Fnc1::Gs1)).encode_bytes(gs1).unwrap();
    let (image, size) = render_square(&symbol, 8);
    assert_eq!(gs1.as_slice(), decode_model2(image, size).getText().as_bytes());

    Encoder::new(ErrorCorrection::Medium)
        .fnc1(Some(Fnc1::Industry(ApplicationIndicator::numeric(12).unwrap())))
        .encode_bytes(gs1)
        .unwrap();

    let segments = [Segment::numeric("12345").unwrap(), Segment::bytes(b"abc")];
    let symbol = Encoder::new(ErrorCorrection::Low).encode_segments(&segments).unwrap();
    let (image, size) = render_square(&symbol, 8);
    assert_eq!("12345abc", decode_square(image, size));
}

// A separator next to another separator or a percent still reads back, because the segment ends between them.
#[test]
fn fnc1_adjacent_separators_and_percents_round_trip() {
    let encoder = Encoder::new(ErrorCorrection::Medium).fnc1(Some(Fnc1::Gs1));

    for text in ["ABC\u{1D}%DEF", "A\u{1D}\u{1D}B", "ABC%\u{1D}DEF", "ABC%%DEF"] {
        for symbol in [encoder.encode_text(text).unwrap(), encoder.encode_bytes(text).unwrap()] {
            assert_eq!(text, super::common::decode_fnc1(&symbol));
        }
    }
}

// Kanji text is stored in Kanji mode and read back unchanged.
#[cfg(feature = "kanji")]
#[test]
fn kanji_mode_round_trips() {
    let text = "点茗日本語";
    let symbol = Encoder::new(ErrorCorrection::Medium).encode_text(text).unwrap();
    let (image, size) = render_square(&symbol, 8);

    assert_eq!(text, decode_model2(image, size).getText());

    for text in ["−", "－", "−日本語", "−ﾃｽﾄ"] {
        let symbol = Encoder::new(ErrorCorrection::Medium).encode_text(text).unwrap();
        let (image, size) = render_square(&symbol, 8);
        assert_eq!(text, decode_square(image, size));
    }
}

// Text mixing UTF-8 and Shift JIS data declares each interpretation explicitly and still decodes.
#[cfg(feature = "kanji")]
#[test]
fn mixed_utf8_and_kanji_text_round_trips() {
    // rxing reads the JIS8 byte 5C as a backslash, so the optimizer tests check the yen sign instead.
    let text = "😀日本語のテスト ﾃｽﾄ 100円";
    let symbol = Encoder::new(ErrorCorrection::Medium).encode_text(text).unwrap();
    let (image, size) = render_square(&symbol, 8);

    assert_eq!(text, decode_square(image, size));
}

// Kanji text before a character that needs another ECI declares Shift JIS first, because data before the first ECI reads as ISO-8859-1.
#[cfg(feature = "kanji")]
#[test]
fn kanji_before_another_eci_declares_shift_jis() {
    let text = "日本語😀";
    let encoder = Encoder::new(ErrorCorrection::Medium);
    let symbol = encoder.encode_text(text).unwrap();
    let segments = [
        Segment::eci(EciAssignment::SHIFT_JIS),
        Segment::kanji("日本語").unwrap(),
        Segment::eci(EciAssignment::UTF_8),
        Segment::bytes("😀".as_bytes()),
    ];

    assert_eq!(encoder.encode_segments(&segments).unwrap(), symbol);

    let (image, size) = render_square(&symbol, 8);
    assert_eq!(text, decode_square(image, size));
}

// A pure Kanji Structured Append sequence keeps Kanji mode and reassembles to the whole message.
#[cfg(feature = "kanji")]
#[test]
fn structured_append_kanji_parts_round_trip() {
    let parts = ["日本語構造的連接", "試験一二三四五"];
    let symbols =
        Encoder::new(ErrorCorrection::Medium).encode_structured_append_text(&parts).unwrap();
    let parity = symbols[0].structured_append().unwrap().parity();

    for (symbol, expected) in symbols.iter().zip(parts) {
        assert_eq!(parity, symbol.structured_append().unwrap().parity());

        let (image, size) = render_square(symbol, 8);
        assert_eq!(expected, decode_square(image, size));
    }

    // Kanji-only parts need no ECI header when the whole sequence has none.
    let first = [Segment::kanji(parts[0]).unwrap()];
    let second = [Segment::kanji(parts[1]).unwrap()];

    assert_eq!(
        Encoder::new(ErrorCorrection::Medium)
            .encode_structured_append_segments(&[&first, &second])
            .unwrap(),
        symbols
    );
}

// The parity byte matches the ISO/IEC 18004 8.3 example, where Kanji characters count as their two Shift JIS bytes.
#[cfg(feature = "kanji")]
#[test]
fn structured_append_parity_matches_the_iso_example() {
    let symbols = Encoder::new(ErrorCorrection::Medium)
        .encode_structured_append_text(&["0123", "4567", "89日本"])
        .unwrap();

    for symbol in symbols {
        assert_eq!(0x85, symbol.structured_append().unwrap().parity());
    }
}

// Parts before the first character that needs an ECI carry no ECI header.
#[test]
fn structured_append_text_declares_eci_only_after_it_is_needed() {
    let encoder = Encoder::new(ErrorCorrection::Medium);
    let symbols = encoder.encode_structured_append_text(&["ABC", "☕"]).unwrap();
    let first = [Segment::alphanumeric("ABC").unwrap()];
    let second = [Segment::eci(EciAssignment::UTF_8), Segment::bytes("☕".as_bytes())];

    assert_eq!(encoder.encode_structured_append_segments(&[&first, &second]).unwrap(), symbols);
}

// The capacity error of a Structured Append sequence measures the first part that does not fit.
#[test]
fn structured_append_text_error_reports_the_part_that_does_not_fit() {
    let second = "b".repeat(15);
    let third = "c".repeat(20);

    // Each part has 20 bits for Structured Append and 12 bits for the byte mode header, so the second part fills version 1-L exactly.
    assert_eq!(
        Err(EncodeError::DataTooLong {
            required_bits: Some(20 + 12 + 20 * 8), capacity_bits: 152
        }),
        Encoder::new(ErrorCorrection::Low)
            .version(Version::new(1).unwrap())
            .encode_structured_append_text(&["a", second.as_str(), third.as_str()])
    );
}

// A Structured Append sequence shares one parity byte and reassembles to the whole message.
#[test]
fn structured_append_metadata_and_payloads_round_trip() {
    let parts = ["FIRST", "SECOND"];
    let symbols =
        Encoder::new(ErrorCorrection::Medium).encode_structured_append_text(&parts).unwrap();

    for (index, (symbol, expected)) in symbols.iter().zip(parts).enumerate() {
        let info = symbol.structured_append().unwrap();
        assert_eq!((index as u8, 2), (info.index(), info.total()));
        assert_eq!(symbols[0].structured_append().unwrap().parity(), info.parity());

        let (image, size) = render_square(symbol, 8);
        assert_eq!(expected, decode_model2(image, size).getText());
    }

    let data = vec![b'x'; 80];
    let symbols = Encoder::new(ErrorCorrection::Low)
        .version_range(Version::new(1).unwrap()..=Version::new(2).unwrap())
        .encode_bytes_with_structured_append(&data)
        .unwrap();
    let mut decoded = Vec::new();

    for symbol in symbols {
        let (image, size) = render_square(&symbol, 8);
        decoded.extend_from_slice(decode_model2(image, size).getText().as_bytes());
    }
    assert_eq!(data, decoded);
}

// A Structured Append parity derived from optimized UTF-8 parts stays consistent and decodes.
#[test]
fn structured_append_text_with_eci_round_trips() {
    let parts = ["café ☕", "second 12345"];
    let symbols =
        Encoder::new(ErrorCorrection::Medium).encode_structured_append_text(&parts).unwrap();
    let parity = symbols[0].structured_append().unwrap().parity();

    for (symbol, expected) in symbols.iter().zip(parts) {
        assert_eq!(parity, symbol.structured_append().unwrap().parity());

        let (image, size) = render_square(symbol, 8);
        assert_eq!(expected, decode_square(image, size));
    }
}

// Caller-selected byte parts share one parity byte and each part round trips through a decoder.
#[test]
fn structured_append_explicit_byte_parts_round_trip() {
    let parts: [&[u8]; 3] = [b"ALPHA", b"BRAVO", b"CD"];
    let symbols =
        Encoder::new(ErrorCorrection::Medium).encode_structured_append_bytes(&parts).unwrap();

    assert_eq!(3, symbols.len());

    let parity = symbols[0].structured_append().unwrap().parity();

    for (index, (symbol, expected)) in symbols.iter().zip(parts).enumerate() {
        let info = symbol.structured_append().unwrap();
        assert_eq!((index as u8, 3), (info.index(), info.total()));
        assert_eq!(parity, info.parity());

        let (image, size) = render_square(symbol, 8);
        assert_eq!(expected, decode_model2(image, size).getText().as_bytes());
    }
}

// Caller-selected segment parts keep their boundaries, share one parity and reassemble.
#[test]
fn structured_append_explicit_segment_parts_round_trip() {
    let first = [Segment::numeric("12345").unwrap(), Segment::alphanumeric("ABC").unwrap()];
    let second = [Segment::bytes(b"xyz")];
    let parts: [&[Segment]; 2] = [&first, &second];
    let symbols =
        Encoder::new(ErrorCorrection::Low).encode_structured_append_segments(&parts).unwrap();

    assert_eq!(2, symbols.len());

    let parity = symbols[0].structured_append().unwrap().parity();

    for (index, (symbol, expected)) in symbols.iter().zip(["12345ABC", "xyz"]).enumerate() {
        let info = symbol.structured_append().unwrap();
        assert_eq!((index as u8, 2), (info.index(), info.total()));
        assert_eq!(parity, info.parity());

        let (image, size) = render_square(symbol, 8);
        assert_eq!(expected, decode_square(image, size));
    }
}

// A long message split automatically shares one parity and reassembles to the whole text.
#[test]
fn structured_append_text_auto_split_round_trips() {
    let text = "STRUCTURED APPEND AUTO SPLIT 0123456789 ABCDEFGHIJ";
    let symbols = Encoder::new(ErrorCorrection::Low)
        .version_range(Version::new(1).unwrap()..=Version::new(1).unwrap())
        .encode_text_with_structured_append(text)
        .unwrap();

    assert!(symbols.len() > 1, "the message should not fit a single version 1 symbol");

    let parity = symbols[0].structured_append().unwrap().parity();
    let mut decoded = String::new();

    for symbol in &symbols {
        assert_eq!(parity, symbol.structured_append().unwrap().parity());

        let (image, size) = render_square(symbol, 8);
        decoded.push_str(&decode_square(image, size));
    }

    assert_eq!(text, decoded);
}

// Calls `visit` with every way to split the text into `count` non-empty parts.
fn for_each_split<'a>(
    text: &'a str,
    count: usize,
    parts: &mut Vec<&'a str>,
    visit: &mut impl FnMut(&[&'a str]),
) {
    if count == 1 {
        parts.push(text);
        visit(parts);
        parts.pop();
        return;
    }

    for (offset, _) in text.char_indices().skip(1) {
        parts.push(&text[..offset]);
        for_each_split(&text[offset..], count - 1, parts, visit);
        parts.pop();
    }
}

// Returns the symbol count, the largest version and the total area of a sequence.
fn sequence_cost(symbols: &[qrcode_generator::Symbol]) -> (usize, SymbolVersion, usize) {
    (
        symbols.len(),
        symbols.iter().map(|symbol| symbol.version()).max().unwrap(),
        symbols.iter().map(|symbol| symbol.width() * symbol.height()).sum(),
    )
}

// Checks automatic splitting against every split with the fewest parts, where each caller-selected split already gets its best versions.
fn assert_auto_split_is_optimal(maximum_version: u8, text: &str) {
    let encoder = Encoder::new(ErrorCorrection::High)
        .version_range(Version::new(1).unwrap()..=Version::new(maximum_version).unwrap());

    // A text that fits one symbol is encoded without Structured Append metadata.
    let mut best = encoder.encode_text(text).ok().map(|symbol| sequence_cost(&[symbol]));

    for count in 2..=16 {
        if best.is_some() {
            break;
        }

        for_each_split(text, count, &mut Vec::new(), &mut |parts| {
            if let Ok(symbols) = encoder.encode_structured_append_text(parts) {
                let cost = sequence_cost(&symbols);

                if best.is_none_or(|best| cost < best) {
                    best = Some(cost);
                }
            }
        });
    }

    let symbols = encoder.encode_text_with_structured_append(text).unwrap();

    assert_eq!(best.unwrap(), sequence_cost(&symbols), "{maximum_version} {text}");
}

// Automatic splitting needs the fewest symbols, then the smallest largest version, then the smallest total area.
#[test]
fn structured_append_text_auto_split_is_optimal() {
    for (maximum_version, text) in [
        (2, "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcd"),
        (3, "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcd"),
        // The parts before the emoji need no ECI header, and every later part repeats it.
        (2, "ABCDEFGHIJ0123456789☕☕abcd"),
        (3, "ABCDEFGHIJ0123456789☕☕abcd"),
    ] {
        assert_auto_split_is_optimal(maximum_version, text);
    }
}

// Kanji text without ECI headers and Kanji text that needs an ECI are both split optimally.
#[cfg(feature = "kanji")]
#[test]
fn structured_append_kanji_auto_split_is_optimal() {
    for (maximum_version, text) in [
        (3, "日本語の構造的連接テスト 0123456789"),
        (3, "漢字漢字ABCDEFGH01234567漢字☕漢字ABCDEFGH"),
        (4, "漢字漢字ABCDEFGH01234567漢字☕漢字ABCDEFGH"),
    ] {
        assert_auto_split_is_optimal(maximum_version, text);
    }
}

// A custom ToQRText value is converted exactly once and its shorter spelling is encoded.
#[test]
fn qr_text_conversion_is_called_once() {
    struct NormalizedText<'a> {
        calls: Cell<usize>,
        text:  &'a str,
    }

    impl ToQRText for NormalizedText<'_> {
        fn to_qr_text(&self) -> String {
            self.calls.set(self.calls.get() + 1);
            self.text.to_ascii_uppercase()
        }
    }

    let value = NormalizedText {
        calls: Cell::new(0), text: "custom qr text 123"
    };
    let symbol = Encoder::new(ErrorCorrection::Medium).encode_to_qr_text(&value).unwrap();
    let (image, size) = render_square(&symbol, 8);

    assert_eq!(1, value.calls.get());
    assert_eq!("CUSTOM QR TEXT 123", decode_square(image, size));
}

// Owned and borrowed inputs produce identical symbols, confirming the generic argument bounds.
#[test]
fn public_inputs_accept_owned_and_borrowed_forms_without_changing_symbols() {
    let encoder = Encoder::new(ErrorCorrection::Low).boost_error_correction(false);
    let text = String::from("HELLO 123");
    assert_eq!(encoder.encode_text(text.clone()).unwrap(), encoder.encode_text(&text).unwrap());

    let bytes = vec![0x12, 0x34, 0x56];
    assert_eq!(encoder.encode_bytes(bytes.clone()).unwrap(), encoder.encode_bytes(&bytes).unwrap());
    assert_eq!(Segment::numeric(String::from("123")).unwrap(), Segment::numeric("123").unwrap());
    let borrowed: &[u8] = &[1, 2, 3];
    assert_eq!(Segment::bytes([1, 2, 3]), Segment::bytes(borrowed));
}
