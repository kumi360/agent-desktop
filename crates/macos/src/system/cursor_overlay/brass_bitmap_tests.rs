unsafe extern "C" {
    fn agent_desktop_brass_bitmap(pixels: *mut u8, side: usize, angle: f64) -> bool;
    fn agent_desktop_cursor_parse_seal_path(
        raw: *const std::ffi::c_char,
        out_xy: *mut f64,
        max_pairs: usize,
        out_pairs: *mut usize,
    ) -> bool;
    fn agent_desktop_cursor_parse_seal_path_bytes(
        raw: *const u8,
        raw_len: usize,
        out_xy: *mut f64,
        max_pairs: usize,
        out_pairs: *mut usize,
    ) -> bool;
    fn agent_desktop_cursor_seal_bitmap(
        seal: *const std::ffi::c_char,
        seal_path: *const std::ffi::c_char,
        state: *const std::ffi::c_char,
        pixels: *mut u8,
        side: usize,
    ) -> bool;
}

#[test]
fn offscreen_brass_pixels_at_four_headings() {
    let start = std::time::Instant::now();
    for angle in [0.0, 45.0, 135.0, 270.0] {
        let mut pixels = vec![0_u8; 128 * 128 * 4];
        assert!(unsafe { agent_desktop_brass_bitmap(pixels.as_mut_ptr(), 128, angle) });
        let mut warm = 0;
        let mut dark = 0;
        for p in pixels.chunks_exact(4).filter(|p| p[3] > 8) {
            assert!(p[2] <= p[0], "purple at {angle}: {p:?}");
            warm += usize::from(p[0] > p[1] && p[1] > p[2]);
            dark += usize::from(p[0] < 30 && p[1] < 30 && p[2] < 30 && p[3] > 200);
        }
        assert!(warm > 100 && dark > 0, "warm={warm},dark={dark}");
    }
    assert!(start.elapsed().as_secs_f64() < 3.0);
}

#[test]
fn brass_sweep_stays_at_screen_105_degrees() {
    let stops = [
        (0.0, [242.0, 158.0, 51.0]),
        (0.26, [255.0, 181.0, 71.0]),
        (0.42, [255.0, 213.0, 138.0]),
        (0.48, [255.0, 231.0, 184.0]),
        (0.54, [255.0, 213.0, 138.0]),
        (0.70, [255.0, 181.0, 71.0]),
        (1.0, [242.0, 158.0, 51.0]),
    ];
    for angle in [0.0, 45.0, 135.0, 270.0] {
        let mut pixels = vec![0; 128 * 128 * 4];
        assert!(unsafe { agent_desktop_brass_bitmap(pixels.as_mut_ptr(), 128, angle) });
        let mut checked = 0;
        for y in 40..88 {
            for x in 40..88 {
                if !(y - 2..=y + 2)
                    .all(|py| (x - 2..=x + 2).all(|px| pixels[(py * 128 + px) * 4 + 3] == 255))
                {
                    continue;
                }
                let dx = x as f64 - 64.0 + 0.5;
                let dy = 64.0 - y as f64 - 0.5;
                let radians = 105_f64.to_radians();
                let t = ((dx * radians.cos() + dy * radians.sin() + 14.0) / 28.0).clamp(0.0, 1.0);
                let pair = stops
                    .windows(2)
                    .find(|p| t >= p[0].0 && t <= p[1].0)
                    .unwrap();
                let share = (t - pair[0].0) / (pair[1].0 - pair[0].0);
                let shade = if (-14.0..=14.0).contains(&dy) {
                    0.25 * (14.0 - dy) / 28.0
                } else {
                    0.0
                };
                let p = &pixels[(y * 128 + x) * 4..][..4];
                for channel in 0..3 {
                    let brass =
                        pair[0].1[channel] + share * (pair[1].1[channel] - pair[0].1[channel]);
                    let expected = brass * (1.0 - shade) + [160.0, 85.0, 10.0][channel] * shade;
                    assert!(
                        (p[channel] as f64 - expected).abs() < 12.0,
                        "angle={angle} x={x} y={y} actual={p:?} expected={expected} channel={channel}"
                    );
                }
                checked += 1;
            }
        }
        assert!(checked > 5, "no interior gradient samples at {angle}");
    }
}

#[test]
fn approved_native_cursor_and_tooltip_measurements() {
    let brass = include_str!("cursor_overlay_brass_draw.m");
    for measurement in [
        "28.0 * cos(half)",
        "-1.0*scale), 2.0*scale",
        "153.0/255",
        "42*scale",
        "1.0*scale)*2",
    ] {
        assert!(
            brass.contains(measurement),
            "missing cursor measurement: {measurement}"
        );
    }
    let tooltip = include_str!("cursor_overlay_tooltip.m");
    for measurement in [
        "ADTooltipCollapsed?18:20",
        "ADTooltipCollapsed?14:12",
        "ADTooltipCollapsed?13:15,NSFontWeightBold",
        "ADTooltipCollapsed?32:38",
        "ceil([value sizeWithAttributes:attrs].width)+44",
        "ignoresMouseEvents=!(canStop && hover && inStop)",
        "NSMakeRect(w-68,h-27,58,14)",
        "NSHeight(bounds)-32,52,24)",
        "NSMakeRect(38,h-53,w-48,18)",
        "NSMakeRect(38,y,w-48,16)",
        "NSMakeRect(38,y,11,14)",
        "@\"kite\":@[@7,@7,@7,@17,@12,@17,@12,@12,@17,@12,@17,@7]",
        "acting ? 0xFFB547 : 0xF6EFE2",
        "acting ? .55 : 1",
        "breath.duration=1.2",
        "CATransform3DMakeRotation(-4*M_PI/180",
        "NSAppearanceNameVibrantDark",
        "ADTooltipDrawCardSurface",
        "ADTooltipDrawCardEdge",
        "ADTooltipDrawShadow",
    ] {
        assert!(
            tooltip.contains(measurement),
            "missing tooltip measurement: {measurement}"
        );
    }
    let bridge = include_str!("cursor_overlay_bridge.m");
    assert!(bridge.contains("ADCodexActive() ? 0.0 : ADHighlightPad"));
    let chrome = include_str!("cursor_overlay_chrome_bridge.m");
    assert!(chrome.contains("ADDrawClickOutline"));
    assert!(chrome.contains("0xFFAA3C, 0.35"));
    assert!(chrome.contains("0xFFB547, 0.12"));
    assert!(chrome.contains("0x000000, 0.45"));
}

#[test]
fn native_objc_seal_path_parser_validates_board_128_paths() {
    let valid = std::ffi::CString::new("M7 7V17H17V12H12V7H17").unwrap();
    let mut xy = [0.0_f64; 18];
    let mut pairs = 0_usize;
    let ok = unsafe {
        agent_desktop_cursor_parse_seal_path(valid.as_ptr(), xy.as_mut_ptr(), 9, &mut pairs)
    };
    assert!(ok);
    assert_eq!(pairs, 7);
    assert_eq!(
        &xy[..14],
        &[
            7.0, 7.0, 7.0, 17.0, 17.0, 17.0, 17.0, 12.0, 12.0, 12.0, 12.0, 7.0, 17.0, 7.0
        ]
    );

    for bad in [
        "",
        "M7 7",
        "M7 7H12V12",
        "M7 7H7V12H17",
        "M7 7H18V12H17",
        "m7 7v17h17v12",
        "M7 7L17 17H12V7",
        "M7 7V17H17V12Z",
        "M7 7H12V12H7V7",
        "M7 7V17H17V12…",
        "M7 7—12",
        "M7 7\u{00A0}H12V12H17",
        "M7 7H17H12V17",
        "M7 7H12H17V12",
    ] {
        let c = std::ffi::CString::new(bad).unwrap();
        let rejected = unsafe {
            agent_desktop_cursor_parse_seal_path(c.as_ptr(), xy.as_mut_ptr(), 9, &mut pairs)
        };
        assert!(!rejected, "Obj-C parser must reject {bad:?}");
    }

    let embedded_nul = b"M7 7V17H17V12\0junk";
    let nul_rejected = unsafe {
        agent_desktop_cursor_parse_seal_path_bytes(
            embedded_nul.as_ptr(),
            embedded_nul.len(),
            xy.as_mut_ptr(),
            9,
            &mut pairs,
        )
    };
    assert!(
        !nul_rejected,
        "Obj-C parser must reject embedded NUL payload"
    );
}

fn render_seal(seal: &str, seal_path: Option<&str>, state: &str) -> Vec<u8> {
    let side = 48_usize;
    let mut pixels = vec![0_u8; side * side * 4];
    let c_seal = std::ffi::CString::new(seal).unwrap();
    let c_path = seal_path.map(|p| std::ffi::CString::new(p).unwrap());
    let c_state = std::ffi::CString::new(state).unwrap();
    let ok = unsafe {
        agent_desktop_cursor_seal_bitmap(
            c_seal.as_ptr(),
            c_path.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            c_state.as_ptr(),
            pixels.as_mut_ptr(),
            side,
        )
    };
    assert!(ok, "ADSealView offscreen render failed");
    pixels
}

fn interior_alpha_count(pixels: &[u8]) -> usize {
    let mut count = 0;
    for y in 12..=35 {
        for x in 12..=35 {
            if pixels[(y * 48 + x) * 4 + 3] > 16 {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn native_objc_seal_view_renders_stored_pool_path_and_empty_fallback() {
    let pool = "M7 7V17H17V12H12V7H17";
    let with_pool = render_seal("ash", Some(pool), "clicking");
    assert!(
        interior_alpha_count(&with_pool) > 40,
        "expected visible pool glyph inside ADSealView"
    );
    assert!(
        with_pool[(34 * 48 + 34) * 4 + 3] > 128,
        "expected pool corner (17,17) painted"
    );

    let empty = render_seal("ash", None, "done");
    assert_eq!(
        interior_alpha_count(&empty),
        0,
        "unset seal_path must leave squircle interior empty"
    );
    assert!(empty[(4 * 48 + 24) * 4 + 3] > 180, "rim must paint");
    assert!(empty[(40 * 48 + 40) * 4 + 3] > 180, "stud must paint");

    let invalid = render_seal("ash", Some("M7 7V17H17V12…"), "done");
    assert_eq!(
        interior_alpha_count(&invalid),
        0,
        "invalid non-ASCII seal_path must leave squircle interior empty"
    );

    let roster = render_seal("kite", Some(pool), "clicking");
    assert!(
        roster[(24 * 48 + 24) * 4 + 3] > 128,
        "roster Kite path must paint (12,12)"
    );
    assert_eq!(
        roster[(34 * 48 + 34) * 4 + 3],
        0,
        "roster Kite seal must take precedence over pool path at (17,17)"
    );
}
