//! Deterministic fuzz-smoke test exercising `stb_image_nrp` entry points across 650+ arbitrary,
//! truncated, and mutated byte buffers without panicking or violating output invariants.

use stb_image_nrp::{
    Channels, LoadOptions, color_space, exif_orientation, info, is_16_bit, is_hdr, load, load_16,
    load_f32, load_gif, zlib,
};
use stb_image_write_nrp::{
    Channels as WChannels, HdrImage, Image as WImage, Image16, WriteOptions, write_bmp, write_hdr,
    write_jpg, write_png, write_png_16, write_tga,
};

struct Rng(u64);

impl Rng {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        // SplitMix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn fill_bytes(&mut self, buf: &mut [u8]) {
        for chunk in buf.chunks_mut(8) {
            let bytes = self.next_u64().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
    }
}

fn seed_corpus() -> Vec<Vec<u8>> {
    let px8 = [
        255u8, 0, 128, 255, 10, 200, 40, 128, 60, 70, 80, 255, 0, 0, 0, 0,
    ];
    let img8_rgba = WImage::new(&px8, 2, 2, WChannels::Rgba).unwrap();
    let img8_rgb = WImage::new(&px8[..12], 2, 2, WChannels::Rgb).unwrap();
    let px16 = [0x0001u16, 0x7FFF, 0x8000, 0xFFFF, 0x1234, 0xFEDC];
    let img16_rgb = Image16::new(&px16, 2, 1, WChannels::Rgb).unwrap();
    let pxf = [0.1f32, 0.5, 2.0, 0.25, 1.0, 0.75];
    let hdr_rgb = HdrImage::new(&pxf, 2, 1, WChannels::Rgb).unwrap();
    let wopts = WriteOptions::default();

    // Minimal valid samples covering PNG (8 & 16-bit), BMP, JPEG, TGA, HDR, GIF, PNM, PSD, PIC.
    let gif = b"GIF89a\x02\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\
\x21\xf9\x04\x00\x05\x00\x00\x00\x2c\x00\x00\x00\x00\x02\x00\x01\x00\x00\x02\x02\x4c\x01\x00\x3b"
        .to_vec();
    let pnm8 = b"P6\n2 1\n255\n\x10\x20\x30\x40\x50\x60".to_vec();
    let pnm16 = b"P5\n2 1\n65535\n\x00\x01\xff\xfe".to_vec();
    // Minimal 1x1 8-bit RGB uncompressed PSD
    let mut psd = Vec::new();
    psd.extend_from_slice(b"8BPS\x00\x01\x00\x00\x00\x00\x00\x00\x00\x03");
    psd.extend_from_slice(&1u32.to_be_bytes()); // height
    psd.extend_from_slice(&1u32.to_be_bytes()); // width
    psd.extend_from_slice(&8u16.to_be_bytes()); // depth
    psd.extend_from_slice(&3u16.to_be_bytes()); // RGB mode
    psd.extend_from_slice(&[0; 12]); // color mode, resources, layer mask lengths = 0
    psd.extend_from_slice(&0u16.to_be_bytes()); // raw compression
    psd.extend_from_slice(&[100, 150, 200]);
    // Minimal 1x1 Softimage PIC header + uncompressed RGB packet
    let mut pic = vec![0u8; 88];
    pic[0..4].copy_from_slice(&0x5380_F634u32.to_be_bytes());
    pic[88..88].copy_from_slice(&[]);
    pic[80..84].copy_from_slice(b"PICT");
    pic.extend_from_slice(&1u16.to_be_bytes()); // width = 1
    pic.extend_from_slice(&1u16.to_be_bytes()); // height = 1
    pic.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // ratio + fields + pad
    pic.extend_from_slice(&[0, 0, 8, 0xE0]); // 1 chained packet: 8-bit RGB uncompressed
    pic.extend_from_slice(&[12, 34, 56]);

    vec![
        write_png(&img8_rgba, &wopts),
        write_png_16(&img16_rgb, &wopts),
        write_bmp(&img8_rgba, &wopts),
        write_jpg(&img8_rgb, 90, &wopts),
        write_tga(&img8_rgba, &wopts),
        write_hdr(&hdr_rgb, &wopts),
        gif,
        pnm8,
        pnm16,
        psd,
        pic,
    ]
}

fn exercise_one(data: &[u8], selector: u8) {
    let _ = is_hdr(data);
    let _ = is_16_bit(data);
    let _ = exif_orientation(data);
    let cs = color_space(data);

    let hdr = info(data);
    assert_eq!(hdr.is_ok(), cs.is_ok());
    if let (Ok(h), Ok(c)) = (hdr, cs) {
        assert_eq!(h.color_space, c);
        if u64::from(h.width) * u64::from(h.height) > 65_536 {
            return;
        }
    }

    let wanted = Channels::from_count(selector % 5);
    let options = LoadOptions::new()
        .with_max_dimensions(128, 128)
        .with_max_alloc_bytes(Some(128 * 128 * 16))
        .with_flip_vertically(selector & 8 != 0)
        .with_convert_iphone_png_to_rgb(selector & 16 != 0)
        .with_unpremultiply(selector & 32 != 0)
        .with_preserve_16bit_in_f32(selector & 64 != 0)
        .with_apply_exif_orientation(selector & 128 != 0);

    if let Ok(img) = load(data, wanted, &options) {
        assert_eq!(
            img.data.len(),
            img.width as usize * img.height as usize * img.channels.count()
        );
    }
    if let Ok(img) = load_16(data, wanted, &options) {
        assert_eq!(
            img.data.len(),
            img.width as usize * img.height as usize * img.channels.count()
        );
    }
    if let Ok(img) = load_f32(data, wanted, &options) {
        assert_eq!(
            img.data.len(),
            img.width as usize * img.height as usize * img.channels.count()
        );
    }
    if let Ok(anim) = load_gif(data, wanted, &options) {
        let frame_len = anim.width as usize * anim.height as usize * anim.channels.count();
        for frame in &anim.frames {
            assert_eq!(frame.data.len(), frame_len);
        }
    }
    let _ = zlib::decompress_with_limit(data, zlib::Format::Zlib, 16_384);
    let _ = zlib::decompress_with_limit(data, zlib::Format::Raw, 16_384);
}

#[test]
fn deterministic_fuzz_smoke_650_inputs() {
    let seeds = seed_corpus();
    let mut total_inputs = 0usize;

    // 1. Exact seed corpus + boundary slices (empty, 1-byte, all-zero, all-0xFF).
    for (idx, sample) in seeds.iter().enumerate() {
        exercise_one(sample, idx as u8);
        total_inputs += 1;
    }
    for boundary in [
        &[][..],
        &[0u8][..],
        &[0xFFu8][..],
        &[0u8; 64][..],
        &[0xFFu8; 64][..],
    ] {
        exercise_one(boundary, 0);
        total_inputs += 1;
    }

    let mut rng = Rng::new(0x57B1_DA6E_2026_0002);

    // 2. 200 arbitrary random byte buffers of length 0..=384.
    for i in 0..200u32 {
        let len = (rng.next_u32() % 385) as usize;
        let mut buf = vec![0u8; len];
        rng.fill_bytes(&mut buf);
        exercise_one(&buf, i as u8);
        total_inputs += 1;
    }

    // 3. 450 mutated / truncated / spliced inputs derived from the 11 format seeds.
    for i in 0..450u32 {
        let mut buf = seeds[(i as usize) % seeds.len()].clone();
        let mode = rng.next_u32() % 4;
        match mode {
            // Truncate at random offset
            0 => {
                if !buf.is_empty() {
                    let cut = (rng.next_u32() as usize) % buf.len();
                    buf.truncate(cut);
                }
            }
            // Flip / overwrite 1..=8 random bytes
            1 => {
                if !buf.is_empty() {
                    let edits = 1 + (rng.next_u32() % 8);
                    for _ in 0..edits {
                        let idx = (rng.next_u32() as usize) % buf.len();
                        buf[idx] ^= (rng.next_u32() as u8).max(1);
                    }
                }
            }
            // Splice random bytes into the middle
            2 => {
                let mut extra = [0u8; 12];
                rng.fill_bytes(&mut extra);
                let at = if buf.is_empty() {
                    0
                } else {
                    (rng.next_u32() as usize) % buf.len()
                };
                let n = (rng.next_u32() as usize) % extra.len();
                buf.splice(at..at, extra[..n].iter().copied());
            }
            // Corrupt dimensions / chunk lengths near the header while keeping magic signature
            _ => {
                if buf.len() > 8 {
                    let idx = 2 + ((rng.next_u32() as usize) % (buf.len() - 2).min(32));
                    buf[idx] = rng.next_u32() as u8;
                }
            }
        }
        exercise_one(&buf, (rng.next_u32() & 0xFF) as u8);
        total_inputs += 1;
    }

    assert!(
        total_inputs >= 650,
        "expected >= 650 inputs, ran {total_inputs}"
    );
}
