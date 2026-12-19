//! GPUI vector illustrations, animated only while their page is mounted.
use gpui::{
    Animation, AnimationExt, BorderStyle, Bounds, FontWeight, LineCap, LineJoin, PathBuilder,
    PathStyle, StrokeOptions, Window, canvas, div, point, prelude::*, px, quad, rgb, size,
};
use std::{f32::consts::TAU, time::Duration};

const MINT: u32 = 0x68efcd;
const BG: u32 = 0x141414;

fn pen(width: f32) -> PathBuilder {
    PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }))
}

fn paint(window: &mut Window, path: PathBuilder, color: u32) {
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(color));
    }
}

pub(super) fn countdown(seconds: u8, remaining: usize) -> impl IntoElement {
    let dial = div().absolute().inset_0().with_animation(
        "countdown-ring",
        Animation::new(Duration::from_secs(seconds as u64)).with_max_fps(30.),
        |el, time| {
            el.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let center = bounds.center();
                        for (fraction, width, color) in [(1., 3., 0x373737), (1. - time, 4., MINT)]
                        {
                            if fraction <= 0. {
                                continue;
                            }
                            let mut arc = pen(width);
                            let segments = (fraction * 150.).ceil() as usize;
                            for i in 0..=segments {
                                let angle = TAU * fraction * i as f32 / segments as f32;
                                let p =
                                    center + point(px(91. * angle.sin()), px(-91. * angle.cos()));
                                if i == 0 {
                                    arc.move_to(p);
                                } else {
                                    arc.line_to(p);
                                }
                            }
                            paint(window, arc, color);
                        }
                    },
                )
                .size_full(),
            )
        },
    );
    div()
        .relative()
        .size(px(196.))
        .flex()
        .items_center()
        .justify_center()
        .child(dial)
        .child(
            div()
                .font_family("Segoe UI")
                .font_weight(FontWeight::BOLD)
                .text_size(px(82.))
                .line_height(px(96.))
                .child(remaining.to_string()),
        )
}

pub(super) fn timer(seconds: usize, fraction: f32) -> impl IntoElement {
    let sector = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let radius = 94.;
            let center = bounds.center();
            let corner = point(px(radius), px(radius));
            window.paint_quad(quad(
                Bounds::new(center - corner, size(px(radius * 2.), px(radius * 2.))),
                px(radius),
                rgb(0x262626),
                px(2.),
                rgb(0x3e3e3e),
                BorderStyle::Solid,
            ));
            if fraction <= 0. {
                return;
            }
            let segments = (fraction * 160.).ceil() as usize;
            let mut fill = PathBuilder::fill();
            let mut arc = pen(4.);
            fill.move_to(center);
            for i in 0..=segments {
                let angle = fraction * TAU * i as f32 / segments as f32;
                let at = center + point(px(radius * angle.sin()), px(-radius * angle.cos()));
                fill.line_to(at);
                if i == 0 {
                    arc.move_to(at);
                } else {
                    arc.line_to(at);
                }
            }
            fill.close();
            paint(window, fill, 0x235246);
            paint(window, arc, MINT);
        },
    )
    .size_full();
    div()
        .relative()
        .size(px(196.))
        .flex()
        .items_center()
        .justify_center()
        .child(div().absolute().inset_0().child(sector))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(54.))
                .line_height(px(70.))
                .child(format!("{seconds}초")),
        )
}

pub(super) fn waveform(history: crate::audio::Waveform, compact: bool) -> impl IntoElement {
    let graph = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let left = bounds.origin.x;
            let middle = bounds.center().y;
            let step = bounds.size.width / history.columns.len() as f32;
            let height = bounds.size.height * 0.5 - px(3.);
            let x = |i: usize| left + step * (i as f32 + 0.5);
            let mut baseline = pen(1.);
            baseline.move_to(point(left, middle));
            baseline.line_to(point(left + bounds.size.width, middle));
            paint(window, baseline, 0x464646);

            if history.len == 0 {
                return;
            }
            // Compress only the drawing so a low room tone is still visible.
            let amplitude = |sample: f32| height * sample.abs().sqrt() + px(0.65);
            let mut envelope = PathBuilder::fill();
            let first = history.columns.len() - history.len;
            envelope.move_to(point(x(first) - step * 0.5, middle));
            let visible = history.columns.iter().enumerate().skip(first);
            for (i, &(_, high)) in visible.clone() {
                envelope.line_to(point(x(i), middle - amplitude(high)));
            }
            envelope.line_to(point(left + bounds.size.width, middle));
            for (i, &(low, _)) in visible.rev() {
                envelope.line_to(point(x(i), middle + amplitude(low)));
            }
            envelope.close();
            paint(window, envelope, MINT);
        },
    )
    .size_full();
    div()
        .w_full()
        .h(px(if compact { 50. } else { 80. }))
        .rounded(px(8.))
        .bg(rgb(0x1d1d1d))
        .child(graph)
}

pub(super) fn quiet() -> impl IntoElement {
    div()
        .w(px(210.))
        .h(px(184.))
        .flex_shrink_0()
        .with_animation(
            "shush",
            Animation::new(Duration::from_millis(3200))
                .repeat()
                .with_max_fps(24.),
            |el, time| {
                el.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let p = |x, y| bounds.origin + point(px(x), px(y));
                            let lift = 0.5 + 0.5 * (time * TAU).cos();
                            let white = 0xf1f1f1;
                            window.paint_quad(quad(
                                Bounds::new(p(45., 8.), size(px(120.), px(120.))),
                                px(60.),
                                rgb(BG),
                                px(3.),
                                rgb(white),
                                BorderStyle::Solid,
                            ));
                            let mut face = pen(3.);
                            let mut accents = pen(2.6);
                            for side in [-1., 1.] {
                                let eye = 105. + side * 23.;
                                face.move_to(p(eye - 9., 56.));
                                face.curve_to(p(eye + 9., 56.), p(eye, 66.));
                                for angle in [-0.54f32, 0., 0.54] {
                                    let ray =
                                        |r| p(105. + side * angle.cos() * r, 68. + angle.sin() * r);
                                    accents.move_to(ray(71. + 3. * lift));
                                    accents.line_to(ray(77. + 12. * lift));
                                }
                            }
                            face.move_to(p(86., 87.));
                            face.curve_to(p(124., 87.), p(105., 88.));
                            paint(window, face, white);
                            paint(window, accents, MINT);

                            // Pivot around the lips, so the wrist can lean without
                            // moving the raised fingertip away from the face.
                            let (sin, cos) = (-0.22 + 0.055 * lift).sin_cos();
                            let hand = |x: f32, y: f32| {
                                let dx = x - 105.;
                                let dy = y - 87. + 4. * (1. - lift);
                                p(105. + dx * cos - dy * sin, 87. + dx * sin + dy * cos)
                            };
                            for filled in [true, false] {
                                let mut shape = if filled {
                                    PathBuilder::fill()
                                } else {
                                    pen(2.7)
                                };
                                shape.move_to(hand(96., 153.));
                                shape.cubic_bezier_to(
                                    hand(83., 126.),
                                    hand(95., 143.),
                                    hand(83., 140.),
                                );
                                shape.curve_to(hand(90., 115.), hand(83., 119.));
                                shape.line_to(hand(98., 110.));
                                shape.line_to(hand(98., 76.));
                                shape.cubic_bezier_to(
                                    hand(112., 76.),
                                    hand(98., 66.),
                                    hand(112., 66.),
                                );
                                shape.line_to(hand(112., 106.));
                                shape.cubic_bezier_to(
                                    hand(126., 111.),
                                    hand(118., 100.),
                                    hand(126., 103.),
                                );
                                shape.curve_to(hand(138., 119.), hand(136., 109.));
                                shape.curve_to(hand(144., 129.), hand(145., 120.));
                                shape.cubic_bezier_to(
                                    hand(132., 153.),
                                    hand(143., 142.),
                                    hand(133., 145.),
                                );
                                shape.close();
                                paint(window, shape, if filled { 0x162922 } else { MINT });
                            }
                            let mut folds = pen(2.5);
                            folds.move_to(hand(98., 110.));
                            folds.cubic_bezier_to(
                                hand(108., 122.),
                                hand(109., 103.),
                                hand(117., 115.),
                            );
                            folds.line_to(hand(99., 129.));
                            folds.move_to(hand(126., 111.));
                            folds.cubic_bezier_to(
                                hand(113., 124.),
                                hand(126., 124.),
                                hand(120., 130.),
                            );
                            folds.move_to(hand(138., 119.));
                            folds.cubic_bezier_to(
                                hand(124., 127.),
                                hand(137., 131.),
                                hand(129., 134.),
                            );
                            paint(window, folds, MINT);

                            // A short rounded cuff echoes the keyboard illustration.
                            for filled in [true, false] {
                                let mut cuff = if filled {
                                    PathBuilder::fill()
                                } else {
                                    pen(2.6)
                                };
                                cuff.move_to(hand(96., 152.));
                                cuff.line_to(hand(132., 152.));
                                cuff.cubic_bezier_to(
                                    hand(132., 164.),
                                    hand(140., 152.),
                                    hand(140., 164.),
                                );
                                cuff.line_to(hand(96., 164.));
                                cuff.cubic_bezier_to(
                                    hand(96., 152.),
                                    hand(88., 164.),
                                    hand(88., 152.),
                                );
                                cuff.close();
                                paint(window, cuff, if filled { 0x245549 } else { MINT });
                            }
                        },
                    )
                    .size_full(),
                )
            },
        )
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) fn key_travel(t: f32) -> f32 {
    9. * (smooth(t / 0.16) - smooth((t - 0.44) / 0.56))
}

#[derive(Clone, Copy)]
struct Tap {
    x: f32,
    descent: f32,
    depression: f32,
}

impl Tap {
    fn at(time: f32) -> Self {
        let time = time.rem_euclid(1.);
        let phase = (time * 2.).fract();
        let direction = if time < 0.5 { 1. } else { -1. };
        // The fingertip first meets the key, then travels with it, and
        // releases it completely before moving sideways to the next key.
        let descent = smooth((phase - 0.12) / 0.24) - smooth((phase - 0.57) / 0.20);
        let depression = smooth((phase - 0.36) / 0.075) - smooth((phase - 0.49) / 0.08);
        Self {
            x: 150. + direction * (smooth((phase - 0.77) / 0.23) - 0.5) * 24.,
            descent,
            depression,
        }
    }
}

pub(super) fn keyboard() -> impl IntoElement {
    div()
        .w(px(300.))
        .h(px(198.))
        .flex_shrink_0()
        .with_animation(
            "slow-taps",
            Animation::new(Duration::from_millis(3000))
                .repeat()
                .with_max_fps(30.),
            |el, time| {
                el.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let tap = Tap::at(time);
                            let p = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
                            let mut rect = |x, y, w, h, r, stroke, border, inside| {
                                window.paint_quad(quad(
                                    Bounds::new(p(x, y), size(px(w), px(h))),
                                    px(r),
                                    rgb(inside),
                                    px(stroke),
                                    rgb(border),
                                    BorderStyle::Solid,
                                ));
                            };
                            rect(18., 102., 264., 87., 13., 2., 0x616161, BG);
                            rect(18., 97., 264., 86., 13., 2., 0xc6c6c6, 0x1a1a1a);
                            for row in 0..3 {
                                for col in 0..10 {
                                    let x = 42. + col as f32 * 24.;
                                    let y = 108. + row as f32 * 22.;
                                    if row == 2 && (3..=6).contains(&col) {
                                        if col == 3 {
                                            rect(x - 9.5, y, 91., 16., 4., 1.6, 0x949494, BG);
                                        }
                                        continue;
                                    }
                                    let active = row == 0 && (tap.x - x).abs() < 1.;
                                    if active {
                                        let dy = 4. * tap.depression;
                                        rect(
                                            x - 10.,
                                            y + 4.,
                                            20.,
                                            15.,
                                            4.,
                                            1.6,
                                            0x318c79,
                                            0x18332e,
                                        );
                                        rect(
                                            x - 10.,
                                            y + dy,
                                            20.,
                                            15.,
                                            4.,
                                            2.,
                                            MINT,
                                            if dy > 2. { 0x337460 } else { 0x193b34 },
                                        );
                                    } else {
                                        rect(x - 9.5, y, 19., 16., 4., 1.5, 0x929292, BG);
                                    }
                                }
                            }
                            let tip = 84. + 29. * tap.descent + 4. * tap.depression;
                            // Anchor the curled fingers near the knuckles as the index
                            // extends. Both paths share the same contour for fill and line.
                            let hand = |x: f32, y: f32| {
                                p(
                                    tap.x + x + (-y / 75.) * tap.descent * 4.,
                                    tip + y * (1. - 0.11 * (1. - tap.descent)),
                                )
                            };
                            for filled in [true, false] {
                                let mut path = if filled {
                                    PathBuilder::fill()
                                } else {
                                    pen(2.6)
                                };
                                path.move_to(hand(-7., -69.));
                                path.cubic_bezier_to(
                                    hand(-31., -38.),
                                    hand(-10., -54.),
                                    hand(-20., -49.),
                                );
                                path.line_to(hand(-39., -30.));
                                path.cubic_bezier_to(
                                    hand(-27., -20.),
                                    hand(-45., -22.),
                                    hand(-35., -15.),
                                );
                                path.line_to(hand(-9., -32.));
                                path.line_to(hand(-9., -9.));
                                path.cubic_bezier_to(hand(9., -9.), hand(-9., 3.), hand(9., 3.));
                                path.line_to(hand(9., -34.));
                                path.line_to(hand(9., -27.));
                                path.cubic_bezier_to(
                                    hand(26., -27.),
                                    hand(9., -16.),
                                    hand(26., -16.),
                                );
                                path.line_to(hand(26., -35.));
                                path.line_to(hand(26., -31.));
                                path.cubic_bezier_to(
                                    hand(42., -31.),
                                    hand(26., -21.),
                                    hand(42., -21.),
                                );
                                path.line_to(hand(42., -39.));
                                path.line_to(hand(42., -36.));
                                path.cubic_bezier_to(
                                    hand(56., -36.),
                                    hand(42., -27.),
                                    hand(56., -27.),
                                );
                                path.cubic_bezier_to(
                                    hand(45., -69.),
                                    hand(57., -52.),
                                    hand(48., -58.),
                                );
                                path.close();
                                paint(window, path, if filled { BG } else { 0xf1f1f1 });
                            }
                            let mut cuff = pen(2.6);
                            cuff.move_to(hand(-8., -69.));
                            cuff.curve_to(hand(-11., -72.), hand(-11., -69.));
                            cuff.line_to(hand(-11., -80.));
                            cuff.curve_to(hand(-8., -83.), hand(-11., -83.));
                            cuff.line_to(hand(46., -83.));
                            cuff.curve_to(hand(49., -80.), hand(49., -83.));
                            cuff.line_to(hand(49., -72.));
                            cuff.curve_to(hand(46., -69.), hand(49., -69.));
                            cuff.close();
                            paint(window, cuff, MINT);
                            if tap.depression > 0.02 {
                                let mut rays = pen(2.2);
                                for side in [-1., 1.] {
                                    let x = tap.x + side * 17.;
                                    rays.move_to(p(x, 104.));
                                    rays.line_to(p(
                                        x + side * 8. * tap.depression,
                                        104. - 6. * tap.depression,
                                    ));
                                }
                                paint(window, rays, MINT);
                            }
                        },
                    )
                    .size_full(),
                )
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycap_press_keeps_the_face_above_its_base_then_releases() {
        assert_eq!(key_travel(0.), 0.);
        assert_eq!(key_travel(0.25), 9.);
        assert_eq!(key_travel(1.), 0.);
        for frame in 0..=100 {
            assert!((0.0..=9.0).contains(&key_travel(frame as f32 / 100.)));
        }
    }

    #[test]
    fn finger_contacts_each_key_before_it_moves() {
        for i in 0..=300 {
            let tap = Tap::at(i as f32 / 300.);
            if tap.depression > 0. {
                assert_eq!(tap.descent, 1.);
                assert!(tap.x == 138. || tap.x == 162.);
            }
        }
        assert_eq!(Tap::at(0.).x, Tap::at(1.).x);
        assert_eq!(Tap::at(0.22).depression, 1.);
        assert_eq!(Tap::at(0.72).depression, 1.);
    }
}
