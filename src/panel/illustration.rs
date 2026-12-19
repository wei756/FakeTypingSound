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

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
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
