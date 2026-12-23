use qrcode_generator::{Renderer, Symbol};

fn symbol() -> Symbol {
    #[cfg(feature = "qr")]
    {
        qrcode_generator::qr::Encoder::new(qrcode_generator::qr::ErrorCorrection::Low)
            .encode_text("HELLO")
            .unwrap()
    }

    #[cfg(all(not(feature = "qr"), feature = "micro-qr"))]
    {
        qrcode_generator::micro::Encoder::new(qrcode_generator::micro::ErrorCorrection::Low)
            .encode_text("12345")
            .unwrap()
    }

    #[cfg(all(not(feature = "qr"), not(feature = "micro-qr"), feature = "rmqr"))]
    {
        qrcode_generator::rmqr::Encoder::new(qrcode_generator::rmqr::ErrorCorrection::Medium)
            .encode_text("12345")
            .unwrap()
    }
}

fn default_quiet_zone(symbol: &Symbol) -> usize {
    match symbol.version() {
        #[cfg(feature = "qr")]
        qrcode_generator::SymbolVersion::Qr(_) => 4,
        #[cfg(feature = "micro-qr")]
        qrcode_generator::SymbolVersion::Micro(_) => 2,
        #[cfg(feature = "rmqr")]
        qrcode_generator::SymbolVersion::Rmqr(_) => 2,
        _ => panic!("the renderer test needs a quiet zone for the new symbol family"),
    }
}

// Grayscale output scales modules by an integer factor and centres the leftover pixels in the quiet zone.
#[test]
fn luma_layout_uses_integer_scaling_quiet_zone_and_centering() {
    let symbol = symbol();
    let quiet_zone = default_quiet_zone(&symbol);
    let scale = 3;
    let width = (symbol.width() + quiet_zone * 2) * scale + 3;
    let height = (symbol.height() + quiet_zone * 2) * scale + 5;
    let image = Renderer::new_with_dimensions(&symbol, width, height).to_luma8().unwrap();

    assert_eq!(width * height, image.len());
    assert!(image[..width].iter().all(|&pixel| pixel == 255));

    let margin_x = (width - symbol.width() * scale) / 2;
    let margin_y = (height - symbol.height() * scale) / 2;
    assert_eq!(0, image[margin_y * width + margin_x]);
    assert_eq!(0, image[(margin_y + scale - 1) * width + margin_x + scale - 1]);
}

// Each family renders with its standard quiet zone, so the first dark run starts at the expected offset.
#[test]
fn standard_quiet_zones_are_used_for_every_enabled_family() {
    #[cfg(feature = "qr")]
    {
        let symbol = qrcode_generator::qr::Encoder::new(qrcode_generator::qr::ErrorCorrection::Low)
            .encode_text("HELLO")
            .unwrap();
        let size = (symbol.size() + 8) * 2;
        assert!(Renderer::new(&symbol, size).to_svg_string(None::<&str>).unwrap().contains("M8 8"));
    }

    #[cfg(feature = "micro-qr")]
    {
        let symbol =
            qrcode_generator::micro::Encoder::new(qrcode_generator::micro::ErrorCorrection::Low)
                .encode_text("12345")
                .unwrap();
        let size = (symbol.size() + 4) * 2;
        assert!(Renderer::new(&symbol, size).to_svg_string(None::<&str>).unwrap().contains("M4 4"));
    }

    #[cfg(feature = "rmqr")]
    {
        let symbol =
            qrcode_generator::rmqr::Encoder::new(qrcode_generator::rmqr::ErrorCorrection::Medium)
                .encode_text("12345")
                .unwrap();
        let width = (symbol.width() + 4) * 2;
        let height = (symbol.height() + 4) * 2;
        let svg = Renderer::new_with_dimensions(&symbol, width, height)
            .to_svg_string(None::<&str>)
            .unwrap();
        assert!(svg.contains("M4 4"));
    }
}

// Text output packs two module rows per line with half block characters, includes the quiet zone, and the alternate form flips visibility.
#[test]
fn unicode_text_output_matches_modules_in_both_forms() {
    let symbol = symbol();
    let quiet_zone = default_quiet_zone(&symbol);
    let renderer = Renderer::new(&symbol, 0);
    let columns = symbol.width() + quiet_zone * 2;
    let rows = symbol.height() + quiet_zone * 2;

    for (visible_dark, output) in [(true, format!("{renderer}")), (false, format!("{renderer:#}"))]
    {
        let lines: Vec<&str> = output.lines().collect();

        assert_eq!(rows.div_ceil(2), lines.len(), "line count for visible_dark={visible_dark}");

        for (pair, line) in lines.iter().enumerate() {
            let cells: Vec<char> = line.chars().collect();

            assert_eq!(columns, cells.len());

            for (x, &cell) in cells.iter().enumerate() {
                let visible = |y: usize| {
                    y < rows
                        && (x
                            .checked_sub(quiet_zone)
                            .zip(y.checked_sub(quiet_zone))
                            .and_then(|(x, y)| symbol.module(x, y))
                            == Some(true))
                            == visible_dark
                };
                let expected = match (visible(pair * 2), visible(pair * 2 + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                };

                assert_eq!(expected, cell, "cell ({x}, {pair}) visible_dark={visible_dark}");
            }
        }
    }
}

// SVG rendering escapes a supplied description and falls back to a default when none is given.
#[test]
fn svg_memory_rendering_accepts_all_description_forms() {
    let symbol = symbol();
    let width = (symbol.width() + default_quiet_zone(&symbol) * 2) * 4;
    let height = (symbol.height() + default_quiet_zone(&symbol) * 2) * 4;
    let renderer = Renderer::new_with_dimensions(&symbol, width, height);

    let owned = renderer.to_svg_string(Some(String::from("<&>"))).unwrap();
    assert!(owned.contains("<desc>&lt;&amp;&gt;</desc>"));
    let controls = renderer.to_svg_string(Some("\u{0}\u{1B}\r\u{FFFF}")).unwrap();
    assert!(controls.contains("<desc>\u{FFFD}\u{FFFD}&#xD;\u{FFFD}</desc>"));
    assert!(renderer.to_svg_string(Some("plain")).unwrap().contains("<desc>plain</desc>"));
    assert!(renderer.to_svg_string(None::<&str>).unwrap().contains("by magiclen.org</desc>"));
}

#[test]
fn svg_xml_declaration_can_be_disabled() {
    let symbol = symbol();
    let renderer = Renderer::new(&symbol, 256);
    let default = renderer.to_svg_string(None::<&str>).unwrap();
    let enabled = renderer.svg_xml_declaration(true).to_svg_string(None::<&str>).unwrap();
    let disabled = renderer.svg_xml_declaration(false).to_svg_string(None::<&str>).unwrap();

    assert_eq!(default, enabled);
    assert!(disabled.starts_with("<svg "));
    assert_eq!(
        default.strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n").unwrap(),
        disabled
    );
}

// The synchronous writer produces the same bytes as in-memory SVG rendering.
#[cfg(feature = "std")]
#[test]
fn synchronous_svg_writer_matches_memory_rendering() {
    let symbol = symbol();
    let renderer = Renderer::new_with_dimensions(&symbol, 256, 128);

    for enabled in [true, false] {
        let renderer = renderer.svg_xml_declaration(enabled);
        for description in [None::<&str>, Some("plain"), Some("<&>")] {
            let expected = renderer.to_svg_string(description).unwrap();
            let mut actual = Vec::new();
            renderer.write_svg(&mut actual, description).unwrap();
            assert_eq!(expected.as_bytes(), actual);
        }
    }
}

// PNG and image buffer outputs carry the PNG signature and the exact requested dimensions.
#[cfg(feature = "image")]
#[test]
fn png_and_image_buffer_match_requested_dimensions() {
    let symbol = symbol();
    let width = 256;
    let height = 128;
    let renderer = Renderer::new_with_dimensions(&symbol, width, height);
    let png = renderer.to_png_vec().unwrap();
    let image = renderer.to_image_buffer().unwrap();

    assert_eq!(b"\x89PNG\r\n\x1A\n", &png[..8]);
    assert_eq!((width as u32, height as u32), image.dimensions());

    let mut written = Vec::new();
    renderer.write_png(&mut written).unwrap();
    assert_eq!(png, written);
}

// The 1-bit PNG pixels match the grayscale output, also when the rows do not end on a byte boundary.
#[cfg(feature = "image")]
#[test]
fn png_pixels_match_grayscale_output() {
    let symbol = symbol();
    let renderer = Renderer::new_with_dimensions(&symbol, 259, 131);
    let decoded = image::load_from_memory(&renderer.to_png_vec().unwrap()).unwrap().into_luma8();

    assert_eq!(renderer.to_image_buffer().unwrap(), decoded);
}

// A PNG writer returns write errors of the final chunk and of the closing flush instead of losing them.
#[cfg(feature = "image")]
#[test]
fn png_writer_returns_errors_of_the_final_chunk_and_flush() {
    use std::io::{self, BufWriter, Write};

    // Accepts up to `limit` bytes and fails every later write.
    struct LimitedWriter {
        limit: usize,
    }

    impl Write for LimitedWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > self.limit {
                return Err(io::Error::other("the writer is full"));
            }

            self.limit -= bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let symbol = symbol();
    let renderer = Renderer::new(&symbol, 256);
    let length = renderer.to_png_vec().unwrap().len();

    // The final IEND chunk takes the last 12 bytes.
    assert!(matches!(
        renderer.write_png(LimitedWriter {
            limit: length - 12
        }),
        Err(qrcode_generator::RenderError::Io(_))
    ));

    // A buffered writer passed by value only writes its bytes when it is flushed.
    assert!(matches!(
        renderer.write_png(BufWriter::new(LimitedWriter {
            limit: 0
        })),
        Err(qrcode_generator::RenderError::Io(_))
    ));
}

#[cfg(all(feature = "image", target_pointer_width = "64"))]
// An output wider than an image dimension is rejected before the pixel buffer is allocated.
#[test]
fn image_dimensions_are_checked_before_allocating_pixels() {
    let symbol = symbol();
    let renderer = Renderer::new_with_dimensions(&symbol, u32::MAX as usize + 1, 128);

    assert!(matches!(renderer.to_png_vec(), Err(qrcode_generator::RenderError::ImageSizeTooLarge)));
    assert!(matches!(
        renderer.to_image_buffer(),
        Err(qrcode_generator::RenderError::ImageSizeTooLarge)
    ));
}

// A pixel buffer that no allocation can hold is an error instead of a panic.
#[test]
fn luma_output_rejects_a_size_larger_than_any_allocation() {
    let symbol = symbol();
    // The pixel count still fits in `usize`, but it is larger than `isize::MAX`.
    let size = (isize::MAX as usize).isqrt() + 1;

    assert!(matches!(
        Renderer::new(&symbol, size).to_luma8(),
        Err(qrcode_generator::RenderError::ImageSizeTooLarge)
    ));
}

// The save APIs write a real SVG and PNG file to disk.
#[cfg(feature = "std")]
#[test]
fn save_apis_write_to_temporary_paths() {
    let symbol = symbol();
    let renderer = Renderer::new_with_dimensions(&symbol, 256, 128);
    let base = std::env::temp_dir().join(format!(
        "qrcode-generator-render-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let svg_path = base.with_extension("svg");

    for enabled in [true, false] {
        let renderer = renderer.svg_xml_declaration(enabled);
        renderer.save_svg(&svg_path, Some("saved")).unwrap();
        assert_eq!(
            renderer.to_svg_string(Some("saved")).unwrap(),
            std::fs::read_to_string(&svg_path).unwrap()
        );
    }
    std::fs::remove_file(svg_path).unwrap();

    #[cfg(feature = "image")]
    {
        let png_path = base.with_extension("png");
        renderer.save_png(&png_path).unwrap();
        assert_eq!(b"\x89PNG\r\n\x1A\n", &std::fs::read(&png_path).unwrap()[..8]);
        std::fs::remove_file(png_path).unwrap();
    }
}

// The tokio writers and save APIs produce the same bytes as their in-memory and synchronous counterparts.
#[cfg(feature = "tokio")]
#[tokio::test]
async fn tokio_writers_and_savers_match_the_synchronous_apis() {
    let symbol = symbol();
    let renderer = Renderer::new_with_dimensions(&symbol, 256, 128);
    let base = std::env::temp_dir().join(format!(
        "qrcode-generator-tokio-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));

    let svg_path = base.with_extension("svg");
    for enabled in [true, false] {
        let renderer = renderer.svg_xml_declaration(enabled);
        let svg = renderer.to_svg_string(Some("async")).unwrap();
        let mut async_svg = Vec::new();
        renderer.write_svg_async(&mut async_svg, Some(String::from("async"))).await.unwrap();
        assert_eq!(svg.as_bytes(), async_svg);
        renderer.save_svg_async(&svg_path, Some("async")).await.unwrap();
        assert_eq!(svg.as_bytes(), std::fs::read(&svg_path).unwrap());
    }
    std::fs::remove_file(svg_path).unwrap();

    #[cfg(feature = "image")]
    {
        let png = renderer.to_png_vec().unwrap();

        let mut async_png = Vec::new();
        renderer.write_png_async(&mut async_png).await.unwrap();
        assert_eq!(png, async_png);

        let png_path = base.with_extension("png");
        renderer.save_png_async(&png_path).await.unwrap();
        assert_eq!(png, std::fs::read(&png_path).unwrap());
        std::fs::remove_file(png_path).unwrap();
    }
}
