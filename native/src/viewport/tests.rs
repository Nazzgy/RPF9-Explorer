use super::*;

fn sample() -> Camera {
    Camera::new(Vec3::new(12., 72., -3.), Vec3::new(14., 80., -2.))
}

#[test]
fn orbit_preserves_pixel_scale_after_manual_zoom() {
    for size in [Vec2::new(736., 428.), Vec2::new(320., 740.)] {
        let mut camera = sample();
        let pixels = |c: &Camera| {
            let matrix = c.matrix(size);
            Vec2::new(
                matrix.row(0).truncate().length(),
                matrix.row(1).truncate().length(),
            ) * size
                / 2.
        };
        let initial = pixels(&camera).x;
        for steps in [0., 2.] {
            camera.zoom(steps);
            for (dx, dy) in [(125., 0.), (0., 90.), (-212., -160.), (350., 60.)] {
                camera.orbit(Vec2::new(dx, dy));
                let expected = initial * 1.16_f32.powf(steps);
                assert!(pixels(&camera).abs_diff_eq(Vec2::splat(expected), 0.001));
            }
        }
    }
}

#[test]
fn fit_pan_and_reset() {
    let mut camera = sample();
    let size = Vec2::new(400., 900.);
    let matrix = camera.matrix(size);
    let extent = Vec3::new(1., 4., 0.5);
    let mut footprint = 0_f32;
    for x in [-1., 1.] {
        for y in [-1., 1.] {
            for z in [-1., 1.] {
                let v = camera.center + extent * Vec3::new(x, y, z);
                let clip = matrix.transform_point3(v);
                assert!(clip.abs().max_element() < 1.);
                footprint = footprint.max(clip.truncate().abs().max_element());
            }
        }
    }
    assert!((footprint - 0.84).abs() < 1e-4);
    camera.zoom(2.);
    camera.pan(Vec2::new(42., -23.), size);
    camera.orbit(Vec2::new(90., 12.));
    let offset = camera
        .matrix(size)
        .transform_point3(camera.center)
        .truncate()
        * size
        / 2.;
    assert!(offset.abs_diff_eq(Vec2::new(42., 23.), 0.003));
    camera.reset();
    assert_eq!(camera.matrix(size), matrix);
}

#[test]
fn no_nan_after_resize_or_degenerate_geometry() {
    let mut camera = Camera::new(Vec3::ZERO, Vec3::ZERO);
    for delta in [-100_000., 100_000.] {
        camera.zoom(delta);
        camera.orbit(Vec2::splat(delta));
        assert!(camera.matrix(Vec2::ZERO).is_finite());
    }
}

#[test]
fn underfilled_images_never_reach_gl() {
    let mut image = ImageData {
        width: 3,
        height: 2,
        rgba: vec![0; 23],
        ..Default::default()
    };
    assert!(validate_image(&image).is_err());
    image.rgba.push(0);
    assert!(validate_image(&image).is_ok());
    image.height = u32::MAX;
    assert!(validate_image(&image).is_err());
}
