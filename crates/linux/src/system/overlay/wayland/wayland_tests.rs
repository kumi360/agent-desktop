use super::super::text::{self, Pixels};
use super::pixels::{caption, dart};
use agent_desktop_core::{CursorLook, CursorOverlayStyle, ErrorCode, Rect};

fn argb(bitmap: &Pixels, x: usize, y: usize) -> u32 {
    let start = 4 * (y * usize::from(bitmap.width) + x);
    u32::from_ne_bytes(bitmap.data[start..start + 4].try_into().unwrap())
}

#[test]
fn the_wayland_dart_keeps_its_hotspot_fixed_purple_and_premultiplied_glow() {
    let mut style = CursorOverlayStyle::default();
    style.set_fill("#00FF00".into());
    style.set_accent("#00FF00".into());
    for scale in [1, 2, 4] {
        style.set_size(f64::from(scale));
        let (image, inset) = dart(&style).unwrap();
        assert_eq!(inset, 46 * scale);
        assert_eq!(i32::from(image.width), 2 * inset);
        assert_eq!(image.height, image.width);
        let centre = (inset + 6 * scale) as usize;
        assert_eq!(argb(&image, centre, centre), 0xff65_0ceb);
        assert_eq!(argb(&image, 0, 0), 0);
        if scale == 1 {
            assert_eq!(argb(&image, centre - 12, centre), 0x804e_2e80);
        }
        for bytes in image.data.chunks_exact(4) {
            let [a, r, g, b] = u32::from_ne_bytes(bytes.try_into().unwrap()).to_be_bytes();
            assert!(r <= a && g <= a && b <= a);
        }
    }
}

#[test]
fn the_classic_wayland_arrow_keeps_its_requested_fill_and_top_left_hotspot() {
    let mut style = CursorOverlayStyle::default();
    style.set_look(CursorLook::Arrow);
    style.set_fill("#00FF00".into());
    let (image, inset) = dart(&style).unwrap();
    assert_eq!((image.width, image.height, inset), (24, 32, 0));
    assert_eq!(argb(&image, 3, 10), 0xff00_ff00);
    assert_eq!(argb(&image, 23, 31), 0);
}

#[test]
fn the_wayland_caption_wraps_every_glyph_on_the_smallest_output_with_clear_corners() {
    let screens = [
        Rect {
            x: 0.,
            y: 0.,
            width: 1280.,
            height: 800.,
        },
        Rect {
            x: -640.,
            y: 0.,
            width: 640.,
            height: 480.,
        },
    ];
    let label: String = "Starting session: Comparing Grapher templates for a geometry lesson. "
        .chars()
        .cycle()
        .take(320)
        .collect();
    let result = caption(&label, 1., &screens);
    let reference = match text::render(&label, 1., 632, 210) {
        Ok(reference) => reference,
        Err(error) => {
            assert_eq!(error.code, ErrorCode::PlatformNotSupported);
            assert_eq!(result.err().unwrap().code, ErrorCode::PlatformNotSupported);
            return;
        }
    };
    let image = result.unwrap();
    assert_eq!(
        (image.width, image.height),
        (reference.width, reference.height)
    );
    assert!(image.width <= 632 && image.height > 24);
    let w = usize::from(image.width);
    let h = usize::from(image.height);
    assert_eq!(image.data.len(), w * h * 4);
    for x in [0, w - 1] {
        for y in [0, h - 1] {
            assert_eq!(argb(&image, x, y), 0);
        }
        assert_eq!(argb(&image, x, h / 2), 0xff00_0000);
    }
    let mut ink = 0;
    for (expected, actual) in reference
        .data
        .chunks_exact(4)
        .zip(image.data.chunks_exact(4))
    {
        if u32::from_ne_bytes(expected.try_into().unwrap()) != 0xff00_0000 {
            assert_eq!(actual, expected);
            ink += 1;
        }
    }
    assert!(ink > 320);
}
