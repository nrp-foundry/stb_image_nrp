//! Color-space, transfer-function, chromaticity, and ICC-profile metadata inspection for PNG,
//! JPEG, and Radiance `.hdr` headers without decoding pixel payloads.

#[cfg(feature = "std")]
use alloc::vec::Vec;

use super::{ImageFormat, LoadError, raw_info};

const PNG_SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// Electro-optical / opto-electronic transfer function declared by an image file's metadata.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TransferFunction {
    /// No explicit transfer-function metadata was declared by the file.
    #[default]
    Unknown,
    /// Standard IEC 61966-2-1 sRGB transfer curve (from PNG `sRGB` or JPEG EXIF `ColorSpace = 1`).
    Srgb,
    /// Linear light (`gamma = 1.0`, from Radiance `.hdr` or PNG `gAMA = 100_000`).
    Linear,
    /// Power-law file gamma as stored in PNG `gAMA` (`raw / 100_000.0`, such as `1.0 / 2.2`
    /// ≈ `0.45455`).
    Gamma(f32),
}

/// CIE 1931 `(x, y)` white-point and primary chromaticity coordinates (from PNG `cHRM`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chromaticities {
    /// White-point CIE `x` coordinate.
    pub white_x: f32,
    /// White-point CIE `y` coordinate.
    pub white_y: f32,
    /// Red primary CIE `x` coordinate.
    pub red_x: f32,
    /// Red primary CIE `y` coordinate.
    pub red_y: f32,
    /// Green primary CIE `x` coordinate.
    pub green_x: f32,
    /// Green primary CIE `y` coordinate.
    pub green_y: f32,
    /// Blue primary CIE `x` coordinate.
    pub blue_x: f32,
    /// Blue primary CIE `y` coordinate.
    pub blue_y: f32,
}

/// Color-space, transfer-function, chromaticity, and ICC-profile metadata extracted from an
/// image header.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorSpace {
    /// Declared transfer curve (`Unknown`, `Srgb`, `Linear`, or `Gamma(file_gamma)`).
    pub transfer: TransferFunction,
    /// PNG `sRGB` rendering intent (`0`: perceptual, `1`: relative colorimetric,
    /// `2`: saturation, `3`: absolute colorimetric), if an `sRGB` chunk is present.
    pub srgb_intent: Option<u8>,
    /// CIE 1931 `(x, y)` white point and RGB primaries from a PNG `cHRM` chunk, if present.
    pub chromaticities: Option<Chromaticities>,
    /// Whether an embedded ICC profile is present (PNG `iCCP` or JPEG `APP2` `ICC_PROFILE\0`).
    pub has_icc_profile: bool,
}

impl ColorSpace {
    /// Returns `true` when [`ColorSpace::transfer`] is [`TransferFunction::Srgb`].
    #[must_use]
    pub const fn is_srgb(&self) -> bool {
        matches!(self.transfer, TransferFunction::Srgb)
    }

    /// Returns `true` when [`ColorSpace::transfer`] is [`TransferFunction::Linear`].
    #[must_use]
    pub const fn is_linear(&self) -> bool {
        matches!(self.transfer, TransferFunction::Linear)
    }
}

/// Inspects the color-space and transfer-function metadata of an image header without decoding
/// its pixels.
///
/// Extracts metadata from:
/// - **PNG**: `sRGB` (rendering intent `0..=3`), `gAMA` (`100_000` -> [`TransferFunction::Linear`],
///   otherwise [`TransferFunction::Srgb`] when `sRGB` is also present or
///   [`TransferFunction::Gamma`]), `cHRM` ([`Chromaticities`]), and `iCCP`
///   (`has_icc_profile = true`).
/// - **JPEG**: `APP1` EXIF `IFD0` / `ExifIFD` tag `0xA001` (`ColorSpace = 1` ->
///   [`TransferFunction::Srgb`]) and `APP2` `ICC_PROFILE\0` (`has_icc_profile = true`).
/// - **Radiance `.hdr`**: [`TransferFunction::Linear`].
///
/// Other supported formats (BMP, GIF, TGA, PSD, PNM, PIC) return [`ColorSpace::default()`].
///
/// # Errors
///
/// Returns [`LoadError`] with `"unknown image type"` when `bytes` is not recognized as any
/// supported image header (matching [`super::info`]).
pub fn color_space(bytes: &[u8]) -> Result<ColorSpace, LoadError> {
    let raw = raw_info(bytes)?;
    Ok(extract_color_space(bytes, raw.kind))
}

/// Inspects the color-space and transfer-function metadata of an image read from a
/// [`std::io::Read`] stream.
///
/// # Errors
///
/// Returns any I/O error from `reader`, or an error of kind [`std::io::ErrorKind::InvalidData`]
/// wrapping [`LoadError`] if no supported image header is recognized.
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub fn color_space_from_reader(mut reader: impl std::io::Read) -> std::io::Result<ColorSpace> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    color_space(&bytes).map_err(super::into_io_error)
}

/// Inspects the color-space and transfer-function metadata of an image file at `path`.
///
/// # Errors
///
/// Returns any filesystem I/O error, or an error of kind [`std::io::ErrorKind::InvalidData`]
/// wrapping [`LoadError`] if no supported image header is recognized.
#[cfg(feature = "std")]
#[cfg_attr(docsrs, doc(cfg(feature = "std")))]
pub fn color_space_from_file(path: impl AsRef<std::path::Path>) -> std::io::Result<ColorSpace> {
    let bytes = std::fs::read(path)?;
    color_space(&bytes).map_err(super::into_io_error)
}

/// Extracts [`ColorSpace`] metadata for a buffer whose format is already known to be `format`.
pub(crate) fn extract_color_space(bytes: &[u8], format: ImageFormat) -> ColorSpace {
    match format {
        ImageFormat::Png => extract_png_color_space(bytes),
        ImageFormat::Jpeg => extract_jpeg_color_space(bytes),
        ImageFormat::Hdr => ColorSpace {
            transfer: TransferFunction::Linear,
            srgb_intent: None,
            chromaticities: None,
            has_icc_profile: false,
        },
        ImageFormat::Gif
        | ImageFormat::Bmp
        | ImageFormat::Psd
        | ImageFormat::Pnm
        | ImageFormat::Tga
        | ImageFormat::Pic => ColorSpace::default(),
    }
}

fn read_be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let arr: [u8; 4] = bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_be_bytes(arr))
}

fn parse_png_chrm(payload: &[u8]) -> Option<Chromaticities> {
    if payload.len() != 32 {
        return None;
    }
    Some(Chromaticities {
        white_x: read_be_u32(payload, 0)? as f32 / 100_000.0,
        white_y: read_be_u32(payload, 4)? as f32 / 100_000.0,
        red_x: read_be_u32(payload, 8)? as f32 / 100_000.0,
        red_y: read_be_u32(payload, 12)? as f32 / 100_000.0,
        green_x: read_be_u32(payload, 16)? as f32 / 100_000.0,
        green_y: read_be_u32(payload, 20)? as f32 / 100_000.0,
        blue_x: read_be_u32(payload, 24)? as f32 / 100_000.0,
        blue_y: read_be_u32(payload, 28)? as f32 / 100_000.0,
    })
}

fn extract_png_color_space(bytes: &[u8]) -> ColorSpace {
    if !bytes.starts_with(&PNG_SIG) {
        return ColorSpace::default();
    }

    let mut srgb_intent: Option<u8> = None;
    let mut gama_raw: Option<u32> = None;
    let mut chromaticities: Option<Chromaticities> = None;
    let mut has_icc_profile = false;

    let mut pos = PNG_SIG.len();
    while let Some(header_end) = pos.checked_add(8) {
        let Some(header) = bytes.get(pos..header_end) else {
            break;
        };
        let Ok(len_bytes) = <[u8; 4]>::try_from(&header[..4]) else {
            break;
        };
        let length = u32::from_be_bytes(len_bytes) as usize;
        let chunk_type = &header[4..8];
        if chunk_type == b"IDAT" || chunk_type == b"IEND" {
            break;
        }
        let Some(data_end) = header_end.checked_add(length) else {
            break;
        };
        let Some(payload) = bytes.get(header_end..data_end) else {
            break;
        };

        match chunk_type {
            b"sRGB" if payload.len() == 1 && payload[0] <= 3 => {
                srgb_intent = Some(payload[0]);
            }
            b"gAMA" if payload.len() == 4 => {
                if let Some(raw) = read_be_u32(payload, 0).filter(|&r| r > 0) {
                    gama_raw = Some(raw);
                }
            }
            b"cHRM" => {
                if let Some(chrm) = parse_png_chrm(payload) {
                    chromaticities = Some(chrm);
                }
            }
            b"iCCP" if !payload.is_empty() => {
                has_icc_profile = true;
            }
            _ => {}
        }

        let Some(next_pos) = data_end.checked_add(4) else {
            break;
        };
        pos = next_pos;
    }

    let transfer = if srgb_intent.is_some() {
        TransferFunction::Srgb
    } else if let Some(raw) = gama_raw {
        if raw == 100_000 {
            TransferFunction::Linear
        } else {
            TransferFunction::Gamma(raw as f32 / 100_000.0)
        }
    } else {
        TransferFunction::Unknown
    };

    ColorSpace {
        transfer,
        srgb_intent,
        chromaticities,
        has_icc_profile,
    }
}

fn extract_jpeg_color_space(bytes: &[u8]) -> ColorSpace {
    let mut cs = ColorSpace::default();
    let mut pos = 0usize;

    if bytes.get(pos) != Some(&0xFF) {
        return cs;
    }
    while bytes.get(pos) == Some(&0xFF) {
        pos += 1;
    }
    if bytes.get(pos) != Some(&0xD8) {
        return cs;
    }
    pos += 1;

    while pos < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while bytes.get(pos) == Some(&0xFF) {
            pos += 1;
        }
        let Some(&marker) = bytes.get(pos) else {
            break;
        };
        pos += 1;

        // End of image or start of entropy-coded scan: metadata headers are finished.
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        // Standalone markers without a length field (TEM, RST0..RST7, SOI, stuffed 0x00).
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }

        let (Some(&len_hi), Some(&len_lo)) = (bytes.get(pos), bytes.get(pos + 1)) else {
            break;
        };
        let seg_len = usize::from(u16::from_be_bytes([len_hi, len_lo]));
        if seg_len < 2 {
            break;
        }
        let payload_start = pos + 2;
        let Some(payload_end) = pos.checked_add(seg_len) else {
            break;
        };
        let Some(payload) = bytes.get(payload_start..payload_end) else {
            break;
        };
        pos = payload_end;

        if marker == 0xE1
            && let Some(tiff) = payload.strip_prefix(b"Exif\0\0")
            && parse_tiff_color_space(tiff) == Some(1)
        {
            cs.transfer = TransferFunction::Srgb;
        } else if marker == 0xE2 && payload.starts_with(b"ICC_PROFILE\0") {
            cs.has_icc_profile = true;
        }
    }

    cs
}

fn read_tiff_u16(buf: &[u8], offset: usize, little_endian: bool) -> Option<u16> {
    let slice: [u8; 2] = buf.get(offset..offset.checked_add(2)?)?.try_into().ok()?;
    Some(if little_endian {
        u16::from_le_bytes(slice)
    } else {
        u16::from_be_bytes(slice)
    })
}

fn read_tiff_u32(buf: &[u8], offset: usize, little_endian: bool) -> Option<u32> {
    let slice: [u8; 4] = buf.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(if little_endian {
        u32::from_le_bytes(slice)
    } else {
        u32::from_be_bytes(slice)
    })
}

fn read_ifd_scalar(buf: &[u8], entry: usize, little_endian: bool) -> Option<u32> {
    let field_type = read_tiff_u16(buf, entry + 2, little_endian)?;
    let count = read_tiff_u32(buf, entry + 4, little_endian)?;
    if count != 1 {
        return None;
    }
    match field_type {
        // BYTE (1)
        1 => Some(u32::from(*buf.get(entry + 8)?)),
        // SHORT (3)
        3 => Some(u32::from(read_tiff_u16(buf, entry + 8, little_endian)?)),
        // LONG (4) or IFD (13)
        4 | 13 => read_tiff_u32(buf, entry + 8, little_endian),
        _ => None,
    }
}

fn find_tag_in_ifd(
    tiff: &[u8],
    ifd_offset: usize,
    target_tag: u16,
    little_endian: bool,
) -> Option<u32> {
    let num_entries = usize::from(read_tiff_u16(tiff, ifd_offset, little_endian)?);
    let entries_start = ifd_offset.checked_add(2)?;
    for i in 0..num_entries {
        let entry = entries_start.checked_add(i.checked_mul(12)?)?;
        tiff.get(entry..entry.checked_add(12)?)?;
        let tag = read_tiff_u16(tiff, entry, little_endian)?;
        if tag == target_tag {
            return read_ifd_scalar(tiff, entry, little_endian);
        }
    }
    None
}

fn parse_tiff_color_space(tiff: &[u8]) -> Option<u32> {
    let little_endian = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    if read_tiff_u16(tiff, 2, little_endian)? != 0x002A {
        return None;
    }
    let ifd0_offset = read_tiff_u32(tiff, 4, little_endian)? as usize;
    if let Some(exif_ifd_offset) = find_tag_in_ifd(tiff, ifd0_offset, 0x8769, little_endian)
        && let Some(cs) = find_tag_in_ifd(tiff, exif_ifd_offset as usize, 0xA001, little_endian)
    {
        return Some(cs);
    }
    find_tag_in_ifd(tiff, ifd0_offset, 0xA001, little_endian)
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use miniz_nrp::crc32;
    use stb_image_write_nrp::{
        Channels as WChannels, HdrImage, Image as WImage, Image16, WriteOptions, write_hdr,
        write_jpg, write_png, write_png_16, zlib_compress_valid,
    };

    use crate::{
        Channels, Chromaticities, ColorSpace, ErrorKind, LoadOptions, TransferFunction,
        color_space, info, is_16_bit, load, load_16, load_f32,
    };

    fn inject_png_chunks(base_png: &[u8], chunks: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        // Insert ancillary chunks immediately after 8-byte signature + 25-byte IHDR.
        out.extend_from_slice(&base_png[..33]);
        for (chunk_type, payload) in chunks {
            out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            let crc_start = out.len();
            out.extend_from_slice(chunk_type);
            out.extend_from_slice(payload);
            let crc = crc32(&out[crc_start..]);
            out.extend_from_slice(&crc.to_be_bytes());
        }
        out.extend_from_slice(&base_png[33..]);
        out
    }

    fn make_rec709_chrm_payload() -> Vec<u8> {
        let mut buf = Vec::with_capacity(32);
        for v in [
            31_270u32, 32_900, 64_000, 33_000, 30_000, 60_000, 15_000, 6_000,
        ] {
            buf.extend_from_slice(&v.to_be_bytes());
        }
        buf
    }

    fn make_tiff_color_space(cs_val: u16, little_endian: bool, via_exif_ifd: bool) -> Vec<u8> {
        let mut tiff = Vec::new();
        let push_u16 = |b: &mut Vec<u8>, v: u16| {
            if little_endian {
                b.extend_from_slice(&v.to_le_bytes());
            } else {
                b.extend_from_slice(&v.to_be_bytes());
            }
        };
        let push_u32 = |b: &mut Vec<u8>, v: u32| {
            if little_endian {
                b.extend_from_slice(&v.to_le_bytes());
            } else {
                b.extend_from_slice(&v.to_be_bytes());
            }
        };

        tiff.extend_from_slice(if little_endian { b"II" } else { b"MM" });
        push_u16(&mut tiff, 0x002A);
        push_u32(&mut tiff, 8); // IFD0 offset = 8

        if via_exif_ifd {
            push_u16(&mut tiff, 1); // 1 entry in IFD0
            // Tag 0x8769 (ExifIFD), LONG (4), count 1, offset 26
            push_u16(&mut tiff, 0x8769);
            push_u16(&mut tiff, 4);
            push_u32(&mut tiff, 1);
            push_u32(&mut tiff, 26);
            push_u32(&mut tiff, 0); // next IFD = 0

            // ExifIFD at byte 26
            push_u16(&mut tiff, 1); // 1 entry
            push_u16(&mut tiff, 0xA001); // ColorSpace
            push_u16(&mut tiff, 3); // SHORT
            push_u32(&mut tiff, 1);
            push_u16(&mut tiff, cs_val);
            push_u16(&mut tiff, 0);
            push_u32(&mut tiff, 0);
        } else {
            push_u16(&mut tiff, 1);
            push_u16(&mut tiff, 0xA001);
            push_u16(&mut tiff, 3);
            push_u32(&mut tiff, 1);
            push_u16(&mut tiff, cs_val);
            push_u16(&mut tiff, 0);
            push_u32(&mut tiff, 0);
        }
        tiff
    }

    fn inject_jpeg_metadata(
        raw_jpg: &[u8],
        exif_tiff: Option<&[u8]>,
        with_icc_profile: bool,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&raw_jpg[..2]); // SOI (0xFFD8)
        if let Some(tiff) = exif_tiff {
            let len = (2 + 6 + tiff.len()) as u16;
            out.extend_from_slice(&[0xFF, 0xE1]);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(b"Exif\0\0");
            out.extend_from_slice(tiff);
        }
        if with_icc_profile {
            let icc = b"ICC_PROFILE\0\x01\x01DisplayP3-stub";
            let len = (2 + icc.len()) as u16;
            out.extend_from_slice(&[0xFF, 0xE2]);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(icc);
        }
        out.extend_from_slice(&raw_jpg[2..]);
        out
    }

    #[test]
    fn png_srgb_gama_chrm_and_iccp_roundtrip() {
        let px = [200u8, 100, 50, 255, 10, 20, 30, 128];
        let wimg = WImage::new(&px, 2, 1, WChannels::Rgba).unwrap();
        let plain_png = write_png(&wimg, &WriteOptions::default());

        assert_eq!(color_space(&plain_png).unwrap(), ColorSpace::default());
        assert_eq!(info(&plain_png).unwrap().color_space, ColorSpace::default());

        // 1. sRGB (all 4 rendering intents) + fallback gAMA + Rec.709 cHRM
        let chrm_bytes = make_rec709_chrm_payload();
        for intent in 0..=3u8 {
            let srgb_png = inject_png_chunks(
                &plain_png,
                &[
                    (*b"sRGB", vec![intent]),
                    (*b"gAMA", 45_455u32.to_be_bytes().to_vec()),
                    (*b"cHRM", chrm_bytes.clone()),
                ],
            );
            let cs = color_space(&srgb_png).unwrap();
            assert!(cs.is_srgb());
            assert!(!cs.is_linear());
            assert_eq!(cs.srgb_intent, Some(intent));
            assert!(!cs.has_icc_profile);
            let expected_chrm = Chromaticities {
                white_x: 0.3127,
                white_y: 0.329,
                red_x: 0.64,
                red_y: 0.33,
                green_x: 0.30,
                green_y: 0.60,
                blue_x: 0.15,
                blue_y: 0.06,
            };
            assert_eq!(cs.chromaticities, Some(expected_chrm));
            assert_eq!(info(&srgb_png).unwrap().color_space, cs);
            let loaded = load(&srgb_png, None, &LoadOptions::default()).unwrap();
            assert_eq!(loaded.color_space, cs);
            assert_eq!(loaded.data, px);
        }

        // 2. gAMA = 100_000 -> Linear
        let linear_png =
            inject_png_chunks(&plain_png, &[(*b"gAMA", 100_000u32.to_be_bytes().to_vec())]);
        let lin_cs = color_space(&linear_png).unwrap();
        assert!(lin_cs.is_linear());
        assert!(!lin_cs.is_srgb());
        assert_eq!(lin_cs.transfer, TransferFunction::Linear);

        // 3. gAMA = 45_455 + iCCP -> Gamma(0.45455) + has_icc_profile
        let mut iccp_payload = b"Display P3\0\x00".to_vec();
        iccp_payload.extend_from_slice(&zlib_compress_valid(b"fake-icc-bytes", 8));
        let gamma_iccp_png = inject_png_chunks(
            &plain_png,
            &[
                (*b"gAMA", 45_455u32.to_be_bytes().to_vec()),
                (*b"iCCP", iccp_payload),
            ],
        );
        let g_cs = color_space(&gamma_iccp_png).unwrap();
        assert!(g_cs.has_icc_profile);
        match g_cs.transfer {
            TransferFunction::Gamma(g) => assert!((g - 0.45455).abs() < 1e-6),
            other => panic!("expected Gamma, got {other:?}"),
        }
        assert_eq!(
            load(&gamma_iccp_png, None, &LoadOptions::default())
                .unwrap()
                .color_space,
            g_cs
        );
    }

    #[test]
    fn jpeg_exif_color_space_and_icc_profile_roundtrip() {
        let px = [180u8, 90, 45, 30, 60, 120];
        let wimg = WImage::new(&px, 2, 1, WChannels::Rgb).unwrap();
        let raw_jpg = write_jpg(&wimg, 95, &WriteOptions::default());

        assert_eq!(color_space(&raw_jpg).unwrap(), ColorSpace::default());

        // Test both little-endian ("II") and big-endian ("MM"), via ExifIFD and direct IFD0.
        for le in [true, false] {
            for via_exif_ifd in [true, false] {
                let tiff = make_tiff_color_space(1, le, via_exif_ifd);
                let jpg = inject_jpeg_metadata(&raw_jpg, Some(&tiff), false);
                let cs = color_space(&jpg).unwrap();
                assert!(cs.is_srgb());
                assert!(!cs.has_icc_profile);
                assert_eq!(info(&jpg).unwrap().color_space, cs);
                assert_eq!(
                    load(&jpg, None, &LoadOptions::default())
                        .unwrap()
                        .color_space,
                    cs
                );
            }
        }

        // Uncalibrated EXIF (0xFFFF) + APP2 ICC_PROFILE\0
        let uncal_tiff = make_tiff_color_space(0xFFFF, false, true);
        let icc_jpg = inject_jpeg_metadata(&raw_jpg, Some(&uncal_tiff), true);
        let icc_cs = color_space(&icc_jpg).unwrap();
        assert_eq!(icc_cs.transfer, TransferFunction::Unknown);
        assert!(icc_cs.has_icc_profile);

        // Both EXIF sRGB (1) and APP2 ICC_PROFILE\0
        let srgb_tiff = make_tiff_color_space(1, true, true);
        let both_jpg = inject_jpeg_metadata(&raw_jpg, Some(&srgb_tiff), true);
        let both_cs = color_space(&both_jpg).unwrap();
        assert!(both_cs.is_srgb());
        assert!(both_cs.has_icc_profile);
    }

    #[test]
    fn hdr_linear_color_space_roundtrip() {
        let hdr_px = [0.25f32, 0.5, 1.5, 2.0, 0.125, 0.75];
        let himg = HdrImage::new(&hdr_px, 2, 1, WChannels::Rgb).unwrap();
        let encoded_hdr = write_hdr(&himg, &WriteOptions::default());

        let cs = color_space(&encoded_hdr).unwrap();
        assert!(cs.is_linear());
        assert!(!cs.is_srgb());
        assert_eq!(cs.transfer, TransferFunction::Linear);
        assert!(!cs.has_icc_profile);

        assert_eq!(info(&encoded_hdr).unwrap().color_space, cs);
        let decoded_f32 = load_f32(&encoded_hdr, None, &LoadOptions::default()).unwrap();
        assert_eq!(decoded_f32.color_space, cs);
        assert_eq!((decoded_f32.width, decoded_f32.height), (2, 1));

        let decoded_u8 = load(&encoded_hdr, None, &LoadOptions::default()).unwrap();
        assert_eq!(decoded_u8.color_space, cs);

        assert_eq!(
            color_space(b"not an image").unwrap_err().kind(),
            ErrorKind::UnknownFormat
        );
    }

    #[test]
    fn png_16bit_roundtrip_with_write_png_16_and_load_16() {
        for (wch, rch) in [
            (WChannels::Grey, Channels::Grey),
            (WChannels::GreyAlpha, Channels::GreyAlpha),
            (WChannels::Rgb, Channels::Rgb),
            (WChannels::Rgba, Channels::Rgba),
        ] {
            let (w, h) = (5u32, 3u32);
            let count = (w * h) as usize * rch.count();
            // Distinct high and low bytes so any 8-bit narrowing would corrupt samples.
            let samples: Vec<u16> = (0..count)
                .map(|i| match i % 5 {
                    0 => 0x0000,
                    1 => 0x0001,
                    2 => 0xFFFF,
                    3 => 0x1234 + i as u16,
                    _ => 0xFEDC_u16.wrapping_sub((i * 17) as u16),
                })
                .collect();

            let img16 = Image16::new(&samples, w, h, wch).unwrap();
            let encoded = write_png_16(&img16, &WriteOptions::default());
            assert!(is_16_bit(&encoded));

            let hdr_info = info(&encoded).unwrap();
            assert!(hdr_info.is_16_bit);
            assert_eq!(
                (hdr_info.width, hdr_info.height, hdr_info.channels),
                (w, h, rch)
            );

            let decoded = load_16(&encoded, None, &LoadOptions::default()).unwrap();
            assert_eq!(
                (decoded.width, decoded.height, decoded.channels),
                (w, h, rch)
            );
            assert_eq!(decoded.data, samples);

            // Also verify vertical flip symmetry between write_png_16 and load_16, plus linear
            // gAMA metadata preservation on 16-bit PNGs.
            let flipped_png = inject_png_chunks(
                &write_png_16(&img16, &WriteOptions::new().with_flip_vertically(true)),
                &[(*b"gAMA", 100_000u32.to_be_bytes().to_vec())],
            );
            let unflipped = load_16(
                &flipped_png,
                None,
                &LoadOptions::new().with_flip_vertically(true),
            )
            .unwrap();
            assert_eq!(unflipped.data, samples);
            assert!(unflipped.color_space.is_linear());

            // Verify 16-bit precision in load_f32 when preserve_16bit_in_f32 is enabled.
            if rch == Channels::Grey {
                let f32_img = load_f32(
                    &encoded,
                    None,
                    &LoadOptions::new()
                        .with_ldr_to_hdr_gamma(1.0)
                        .with_preserve_16bit_in_f32(true),
                )
                .unwrap();
                assert!((f32_img.data[1] - 1.0 / 65_535.0).abs() < 1e-8);
            }
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn color_space_reader_and_file_helpers() {
        use crate::{LoadError, color_space_from_file, color_space_from_reader};

        let hdr_px = [1.0f32, 0.5, 0.25];
        let himg = HdrImage::new(&hdr_px, 1, 1, WChannels::Rgb).unwrap();
        let encoded_hdr = write_hdr(&himg, &WriteOptions::default());

        let from_read = color_space_from_reader(&encoded_hdr[..]).unwrap();
        assert!(from_read.is_linear());

        let bad_err = color_space_from_reader(&b"invalid header"[..]).unwrap_err();
        assert_eq!(bad_err.kind(), std::io::ErrorKind::InvalidData);
        let inner = bad_err
            .get_ref()
            .unwrap()
            .downcast_ref::<LoadError>()
            .unwrap();
        assert_eq!(inner.kind(), ErrorKind::UnknownFormat);

        let path = std::env::temp_dir().join("stb_image_nrp_color_space_test.hdr");
        std::fs::write(&path, &encoded_hdr).unwrap();
        let from_file = color_space_from_file(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(from_file.is_linear());
    }
}
