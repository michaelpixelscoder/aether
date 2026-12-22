//! Check the exact asset loaded by the web and native games.
#[test]
fn cloud_sky_has_twelve_matching_edges() {
    let img = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../assets/textures/sky/aether-sky.png"
    ))
    .unwrap()
    .into_rgb8();
    let n = img.width();
    assert_eq!(img.height(), 6 * n);
    // Each face is sampled left, right, top, bottom. Edges run down or right.
    let edge = |face: u32, side: char, i: u32| {
        let (x, y) = match side {
            'L' => (0, i),
            'R' => (n - 1, i),
            'T' => (i, 0),
            'B' => (i, n - 1),
            _ => unreachable!(),
        };
        img.get_pixel(x, y + n * face).0
    };
    for (a, b, reverse) in [
        ((0, 'L'), (4, 'R'), false),
        ((0, 'R'), (5, 'L'), false),
        ((0, 'T'), (2, 'R'), true),
        ((0, 'B'), (3, 'R'), false),
        ((1, 'L'), (5, 'R'), false),
        ((1, 'R'), (4, 'L'), false),
        ((1, 'T'), (2, 'L'), false),
        ((1, 'B'), (3, 'L'), true),
        ((4, 'T'), (2, 'B'), false),
        ((4, 'B'), (3, 'T'), false),
        ((5, 'T'), (2, 'T'), true),
        ((5, 'B'), (3, 'B'), true),
    ] {
        // Texel centers on adjacent faces are one sample apart.
        let mut total = 0u32;
        for i in 0..n {
            let lhs = edge(a.0, a.1, i);
            let rhs = edge(b.0, b.1, if reverse { n - 1 - i } else { i });
            for c in 0..3 {
                total += lhs[c].abs_diff(rhs[c]) as u32;
            }
        }
        let mean = total as f32 / (3 * n) as f32;
        assert!(mean < 5., "{a:?} to {b:?}: mean channel difference {mean}");
    }
}
