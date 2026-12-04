unsafe extern "C" {
    fn agent_desktop_tooltip_card_bitmap(
        bg_rgb: u32,
        blur_rgb: u32,
        card_w: f64,
        card_h: f64,
        radius: f64,
        pixels: *mut u8,
        width: usize,
        height: usize,
        scale: f64,
    ) -> bool;
    fn agent_desktop_click_outline_bitmap(
        el_w: f64,
        el_h: f64,
        bg_rgb: u32,
        pixels: *mut u8,
        width: usize,
        height: usize,
        scale: f64,
    ) -> bool;
}

fn sample(buf: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * w + x) * 4;
    [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
}

#[test]
fn tooltip_scrim_shadow_and_all_four_edges_match_iris_hold() {
    for scale in [1_usize, 2_usize] {
        let (w, h) = (360 * scale, 158 * scale);
        let mut white = vec![0_u8; w * h * 4];
        assert!(unsafe {
            agent_desktop_tooltip_card_bitmap(
                0xFFFFFF,
                0x9F9F9F,
                264.0,
                62.0,
                12.0,
                white.as_mut_ptr(),
                w,
                h,
                scale as f64,
            )
        });
        let mid = sample(&white, w, 180 * scale, 67 * scale);
        assert!(
            mid[0] <= 64 && mid[1] <= 58 && mid[2] <= 54 && mid[0] > mid[1] && mid[1] > mid[2],
            "white scrim washed out at {scale}x: {mid:?}"
        );
        let below = sample(&white, w, 180 * scale, 108 * scale);
        let above = sample(&white, w, 180 * scale, 16 * scale);
        assert!(
            u16::from(below[0]) + 15 < u16::from(above[0]) && below[0] < 240,
            "missing downward shadow on white at {scale}x: below={below:?} above={above:?}"
        );

        let mut blue = vec![0_u8; w * h * 4];
        assert!(unsafe {
            agent_desktop_tooltip_card_bitmap(
                0x3B82F7,
                0x16549F,
                264.0,
                62.0,
                12.0,
                blue.as_mut_ptr(),
                w,
                h,
                scale as f64,
            )
        });
        let blue_mid = sample(&blue, w, 180 * scale, 67 * scale);
        assert!(blue_mid[2] <= 60, "blue bleed at {scale}x: {blue_mid:?}");

        let mut dark = vec![0_u8; w * h * 4];
        assert!(unsafe {
            agent_desktop_tooltip_card_bitmap(
                0x1E1E1E,
                0x1E1E1E,
                264.0,
                62.0,
                12.0,
                dark.as_mut_ptr(),
                w,
                h,
                scale as f64,
            )
        });
        let interior = sample(&dark, w, 180 * scale, 67 * scale);
        let top = sample(&dark, w, 180 * scale, 36 * scale);
        let bot = sample(&dark, w, 180 * scale, 98 * scale - 1);
        let left = sample(&dark, w, 48 * scale, 67 * scale);
        let right = sample(&dark, w, 312 * scale - 1, 67 * scale);
        for (side, p) in [("top", top), ("bot", bot), ("left", left), ("right", right)] {
            assert!(
                u16::from(p[0]) >= u16::from(interior[0]) + 10,
                "{side} edge clipped at {scale}x: edge={p:?} interior={interior:?}"
            );
        }
    }
}

#[test]
fn click_outline_renders_on_element_frame_with_spec_wash_stroke_glow_shadow() {
    for scale in [1_usize, 2_usize] {
        let (w, h) = (142 * scale, 84 * scale);
        for (name, bg) in [("dark", 0x1E1E1E_u32), ("white", 0xFFFFFF_u32)] {
            let mut buf = vec![0_u8; w * h * 4];
            assert!(unsafe {
                agent_desktop_click_outline_bitmap(
                    94.0,
                    36.0,
                    bg,
                    buf.as_mut_ptr(),
                    w,
                    h,
                    scale as f64,
                )
            });
            for p in buf.chunks_exact(4) {
                assert!(
                    u16::from(p[2]) <= u16::from(p[0]) + 2,
                    "purple pixel on {name}@{scale}x: {p:?}"
                );
            }
            let top = sample(&buf, w, 71 * scale, 24 * scale);
            let bot = sample(&buf, w, 71 * scale, 60 * scale);
            let wash = sample(&buf, w, 71 * scale, 42 * scale);
            let outer_10pt = sample(&buf, w, 71 * scale, 14 * scale);
            assert!(
                top[0] > 200 && top[0] > top[1] && top[1] > top[2] && bot[0] > 180,
                "stroke missing on element frame {name}@{scale}x: top={top:?} bot={bot:?}"
            );
            assert!(
                u16::from(wash[0]) > u16::from(wash[2]) + 6,
                "12% brass wash missing on {name}@{scale}x: {wash:?}"
            );
            if bg == 0x1E1E1E {
                let glow = sample(&buf, w, 71 * scale, 19 * scale);
                assert!(
                    glow[0] > 35 && u16::from(outer_10pt[0]) + 80 < u16::from(top[0]),
                    "glow/pad mismatch dark@{scale}x: glow={glow:?} outer10={outer_10pt:?}"
                );
            } else {
                let under_bot = sample(&buf, w, 71 * scale, 61 * scale);
                let above_top = sample(&buf, w, 71 * scale, 22 * scale);
                assert!(
                    under_bot[0] < above_top[0],
                    "contact shadow missing on white@{scale}x: under={under_bot:?} above={above_top:?}"
                );
            }
        }
    }
}

#[test]
fn offscreen_tooltip_stop_signals_only_its_own_session() {
    use std::ffi::{CString, c_char};
    use std::os::unix::ffi::OsStrExt;

    unsafe extern "C" {
        fn agent_desktop_tooltip_activate_stop_offscreen(signal_path: *const c_char);
    }
    let directory =
        std::env::temp_dir().join(format!("agent-desktop-tooltip-stop-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let target = directory.join("agent-a.stop");
    let peer = directory.join("agent-b.stop");
    let path = CString::new(target.as_os_str().as_bytes()).unwrap();
    unsafe { agent_desktop_tooltip_activate_stop_offscreen(path.as_ptr()) };
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "stopped_by_user\n"
    );
    assert!(!peer.exists());
    std::fs::remove_file(target).unwrap();
    std::fs::remove_dir(directory).unwrap();
}
