const EQ: &str = include_str!("../src/designer/model/eq.dsp");

#[path = "support/stereo.rs"]
mod stereo;

fn check(
    source: &str,
    rate: u32,
    settings: &[(&str, f32)],
    frames: impl IntoIterator<Item = ([f32; 2], [f32; 2])>,
    tolerance: f32,
) {
    stereo::check(source, rate, settings, frames, tolerance, None);
}

// SPEC.md §10 – Stereo, filter och dynamik
#[test]
fn flat_eq_is_exact_and_each_band_has_its_own_impulse_response() {
    check(
        EQ,
        48000,
        &[],
        [[1., 0.], [0., -0.45], [0.001, 1.3], [0.; 2]].map(|x| (x, x)),
        0.,
    );
    for (band, db) in [("low", -24.), ("mid", 12.), ("high", 24.)] {
        let boost = 10f64.powf(db / 20.) - 1.;
        let impulse = |i: i32| {
            if i < 0 {
                return 0.;
            }
            let lowpass = |hz: f64| {
                let pole = (-std::f64::consts::TAU * hz / 48000.).exp();
                (1. - pole) * pole.powi(i)
            };
            let dry = if i == 0 { 1. } else { 0. };
            let part = match band {
                "low" => lowpass(250.),
                "mid" => lowpass(4000.) - lowpass(250.),
                _ => dry - lowpass(4000.),
            };
            (dry + boost * part) as f32
        };
        check(
            EQ,
            48000,
            &[(band, db as f32)],
            (0..256).map(|i| {
                let audio = match i {
                    0 => [1., 0.],
                    4 => [0., -0.5],
                    _ => [0.; 2],
                };
                (audio, [impulse(i), -0.5 * impulse(i - 4)])
            }),
            4e-6,
        );
    }
}
