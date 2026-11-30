#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use stb_image_nrp::{
    Channels, LoadOptions, color_space, exif_orientation, info, is_16_bit, is_hdr, load, load_16,
    load_f32, load_gif, zlib,
};

fuzz_target!(|data: &[u8]| {
    let _ = is_hdr(data);
    let _ = is_16_bit(data);
    let _ = exif_orientation(data);
    let _ = color_space(data);

    let header = info(data);
    if let Ok(hdr) = header
        && u64::from(hdr.width) * u64::from(hdr.height) > 65_536
    {
        return;
    }

    let sel = data.first().copied().unwrap_or(0);
    let wanted = Channels::from_count(sel % 5);
    let options = LoadOptions::new()
        .with_max_dimensions(256, 256)
        .with_max_alloc_bytes(Some(256 * 256 * 16))
        .with_flip_vertically(sel & 8 != 0)
        .with_convert_iphone_png_to_rgb(sel & 16 != 0)
        .with_unpremultiply(sel & 32 != 0)
        .with_preserve_16bit_in_f32(sel & 64 != 0)
        .with_apply_exif_orientation(sel & 128 != 0);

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
    let _ = zlib::decompress_with_limit(data, zlib::Format::Zlib, 65_536);
    let _ = zlib::decompress_with_limit(data, zlib::Format::Raw, 65_536);
});
