unsafe extern "C" {
    fn agent_desktop_brass_bitmap(pixels: *mut u8, side: usize, angle: f64) -> bool;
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
    ] {
        assert!(
            tooltip.contains(measurement),
            "missing tooltip measurement: {measurement}"
        );
    }
}
