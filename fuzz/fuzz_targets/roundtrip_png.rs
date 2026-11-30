#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use stb_image_nrp::{LoadOptions, load, load_16};
use stb_image_write_nrp::{Channels, Image, Image16, WriteOptions, write_png, write_png_16};

fuzz_target!(|data: &[u8]| {
    if data.len() < 4 {
        return;
    }
    let w = u32::from(data[0] % 16) + 1;
    let h = u32::from(data[1] % 16) + 1;
    let comp = (data[2] % 4) + 1;
    let channels = Channels::from_count(comp).unwrap();
    let payload = &data[3..];

    let sample_count = (w * h * u32::from(comp)) as usize;
    if data[2] & 0x80 == 0 {
        let mut pixels = vec![0u8; sample_count];
        for (i, slot) in pixels.iter_mut().enumerate() {
            *slot = payload.get(i % payload.len().max(1)).copied().unwrap_or(0);
        }
        let wimg = Image::new(&pixels, w, h, channels).unwrap();
        let encoded = write_png(&wimg, &WriteOptions::default());
        let decoded = load(&encoded, None, &LoadOptions::default()).unwrap();
        assert_eq!((decoded.width, decoded.height), (w, h));
        assert_eq!(decoded.data, pixels);
    } else {
        let mut pixels = vec![0u16; sample_count];
        for (i, slot) in pixels.iter_mut().enumerate() {
            let hi = payload
                .get((2 * i) % payload.len().max(1))
                .copied()
                .unwrap_or(0);
            let lo = payload
                .get((2 * i + 1) % payload.len().max(1))
                .copied()
                .unwrap_or(0);
            *slot = u16::from_be_bytes([hi, lo]);
        }
        let wimg = Image16::new(&pixels, w, h, channels).unwrap();
        let encoded = write_png_16(&wimg, &WriteOptions::default());
        let decoded = load_16(&encoded, None, &LoadOptions::default()).unwrap();
        assert_eq!((decoded.width, decoded.height), (w, h));
        assert_eq!(decoded.data, pixels);
    }
});
