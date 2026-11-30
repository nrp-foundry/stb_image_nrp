//! Inspects image headers, EXIF orientation, and color-space / transfer-function metadata.
//!
//! Pass one or more image paths to inspect files on disk, or run with no arguments to inspect
//! built-in synthetic PNG, JPEG, and Radiance `.hdr` samples:
//!
//! ```sh
//! cargo run --example inspect_color
//! cargo run --example inspect_color -- photo.jpg sprite.png scene.hdr
//! ```

use stb_image_nrp::{
    ColorSpace, TransferFunction, color_space, color_space_from_file, exif_orientation, info,
    info_file,
};
use stb_image_write_nrp::{Channels as WChannels, Image as WImage, WriteOptions, write_jpg};

fn format_transfer(tf: TransferFunction) -> String {
    match tf {
        TransferFunction::Unknown => String::from("Unknown"),
        TransferFunction::Srgb => String::from("sRGB"),
        TransferFunction::Linear => String::from("Linear (gamma 1.0)"),
        TransferFunction::Gamma(g) => format!("Gamma({g:.5})"),
    }
}

fn print_report(label: &str, cs: &ColorSpace, fmt_summary: &str, orientation: Option<u8>) {
    println!("{label}:");
    println!("  header:        {fmt_summary}");
    println!(
        "  transfer:      {} (is_srgb={}, is_linear={})",
        format_transfer(cs.transfer),
        cs.is_srgb(),
        cs.is_linear()
    );
    if let Some(intent) = cs.srgb_intent {
        println!("  sRGB intent:   {intent}");
    }
    if let Some(chrm) = cs.chromaticities {
        println!(
            "  chromaticity:  W=({:.4}, {:.4}) R=({:.4}, {:.4}) G=({:.4}, {:.4}) B=({:.4}, {:.4})",
            chrm.white_x,
            chrm.white_y,
            chrm.red_x,
            chrm.red_y,
            chrm.green_x,
            chrm.green_y,
            chrm.blue_x,
            chrm.blue_y
        );
    }
    println!("  ICC profile:   {}", cs.has_icc_profile);
    if let Some(orient) = orientation {
        println!("  orientation:   {orient}");
    }
}

fn append_png_chunk(buf: &mut Vec<u8>, chunk_type: [u8; 4], payload: &[u8]) {
    buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    buf.extend_from_slice(&chunk_type);
    buf.extend_from_slice(payload);
    buf.extend_from_slice(&0u32.to_be_bytes()); // CRC (not required by stb_image header scan)
}

fn demo_srgb_png() -> Vec<u8> {
    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    // 1x1 8-bit RGB IHDR
    append_png_chunk(&mut png, *b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    // Perceptual sRGB + standard Rec. 709 chromaticities + fallback 1/2.2 gAMA
    append_png_chunk(&mut png, *b"sRGB", &[0]);
    append_png_chunk(&mut png, *b"gAMA", &45_455u32.to_be_bytes());
    let mut chrm = Vec::with_capacity(32);
    for v in [
        31_270u32, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 6_000,
    ] {
        chrm.extend_from_slice(&v.to_be_bytes());
    }
    append_png_chunk(&mut png, *b"cHRM", &chrm);
    append_png_chunk(
        &mut png,
        *b"IDAT",
        &[0x78, 0x01, 0x01, 0x04, 0x00, 0xfb, 0xff, 0, 0, 0, 0],
    );
    append_png_chunk(&mut png, *b"IEND", &[]);
    png
}

fn demo_exif_icc_jpeg() -> Vec<u8> {
    let px = [220u8, 120, 40, 40, 120, 220];
    let wimg = WImage::new(&px, 2, 1, WChannels::Rgb).expect("valid 2x1 RGB image");
    let raw_jpg = write_jpg(&wimg, 90, &WriteOptions::default());

    // Build a minimal little-endian TIFF IFD0 (Orientation = 6, ExifIFD -> ColorSpace = 1).
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II");
    tiff.extend_from_slice(&0x002Au16.to_le_bytes());
    tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset = 8
    tiff.extend_from_slice(&2u16.to_le_bytes()); // 2 entries in IFD0
    // Entry 0: Orientation (0x0112), SHORT (3), count 1, value 6
    tiff.extend_from_slice(&0x0112u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&6u16.to_le_bytes());
    tiff.extend_from_slice(&0u16.to_le_bytes());
    // Entry 1: ExifIFD pointer (0x8769), LONG (4), count 1, offset = 38
    tiff.extend_from_slice(&0x8769u16.to_le_bytes());
    tiff.extend_from_slice(&4u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&38u32.to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0
    // ExifIFD at offset 38: 1 entry -> ColorSpace (0xA001), SHORT (3), count 1, value 1 (sRGB)
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0xA001u16.to_le_bytes());
    tiff.extend_from_slice(&3u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0u16.to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes());

    let mut out = Vec::new();
    out.extend_from_slice(&raw_jpg[..2]); // SOI (0xFFD8)
    // APP1 Exif
    let app1_len = (2 + 6 + tiff.len()) as u16;
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&app1_len.to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(&tiff);
    // APP2 ICC_PROFILE
    let icc_payload = b"ICC_PROFILE\0\x01\x01sRGB-stub";
    out.extend_from_slice(&[0xFF, 0xE2]);
    out.extend_from_slice(&((2 + icc_payload.len()) as u16).to_be_bytes());
    out.extend_from_slice(icc_payload);
    out.extend_from_slice(&raw_jpg[2..]);
    out
}

fn demo_hdr() -> Vec<u8> {
    let mut hdr = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 1\n".to_vec();
    hdr.extend_from_slice(&[128, 128, 128, 128]);
    hdr
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        for (name, sample) in [
            ("synthetic-srgb.png", demo_srgb_png()),
            ("synthetic-exif-icc.jpg", demo_exif_icc_jpeg()),
            ("synthetic-scene.hdr", demo_hdr()),
        ] {
            let hdr = info(&sample).expect("valid synthetic header");
            let cs = color_space(&sample).expect("valid synthetic color space");
            let summary = format!(
                "{:?} {}x{} ({:?}, 16-bit={}, hdr={})",
                hdr.format, hdr.width, hdr.height, hdr.channels, hdr.is_16_bit, hdr.is_hdr
            );
            print_report(name, &cs, &summary, exif_orientation(&sample));
        }
        return;
    }

    let mut exit_code = 0;
    for path in &args {
        match (
            info_file(path),
            color_space_from_file(path),
            std::fs::read(path),
        ) {
            (Ok(hdr), Ok(cs), Ok(bytes)) => {
                let summary = format!(
                    "{:?} {}x{} ({:?}, 16-bit={}, hdr={})",
                    hdr.format, hdr.width, hdr.height, hdr.channels, hdr.is_16_bit, hdr.is_hdr
                );
                print_report(path, &cs, &summary, exif_orientation(&bytes));
            }
            (Err(err), _, _) | (_, Err(err), _) | (_, _, Err(err)) => {
                eprintln!("{path}: {err}");
                exit_code = 1;
            }
        }
    }
    if exit_code != 0 {
        std::process::exit(exit_code);
    }
}
