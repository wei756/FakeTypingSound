use super::*;
use gpui::{
    Animation, AnimationExt, Div, FontWeight, KeyDownEvent, MouseButton, MouseMoveEvent, Window,
    canvas, deferred, div, fill, point, rgb,
};

const BG: u32 = 0x141414;
const CARD: u32 = 0x222222;
const LINE: u32 = 0x393939;
const BUTTON: u32 = 0x373737;
const HOVER: u32 = 0x484848;
const TEXT: u32 = 0xf5f5f5;
const SOFT: u32 = 0xbababa;
const MINT: u32 = 0x68efcd;
const INK: u32 = 0x161616;
const CORAL: u32 = 0xff9388;

fn row() -> Div {
    div().flex().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn card() -> Div {
    col()
        .flex_shrink_0()
        .bg(rgb(CARD))
        .rounded(px(16.))
        .p(px(20.))
}
fn bold() -> Div {
    div().font_weight(FontWeight::BOLD)
}
fn small() -> Div {
    div().text_size(px(13.)).text_color(rgb(SOFT))
}
fn dot(d: f32, color: u32) -> Div {
    div()
        .size(px(d))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(color))
}
fn symbol(glyph: &'static str) -> Div {
    div()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(15.))
        .child(glyph)
}

fn brand(held: bool, transition: usize) -> Div {
    let cap = div()
        .w(px(80.))
        .h(px(71.))
        .bg(rgb(0x258f80))
        .rounded(px(19.))
        .child(
            row()
                .w_full()
                .h(px(61.))
                .justify_center()
                .rounded(px(18.))
                .bg(rgb(MINT))
                .gap(px(6.))
                .children(
                    [14., 29., 43., 26., 14.]
                        .map(|h| div().w(px(6.)).h(px(h)).rounded_full().bg(rgb(INK))),
                ),
        );
    // The base stays on the same baseline while the top travels into it.
    let height = move |t| px(71. - illustration::key_travel(held, t));
    let cap = if transition == 0 {
        cap.h(height(1.)).into_any_element()
    } else {
        cap.with_animation(
            ("keycap", transition),
            Animation::new(Duration::from_millis(if held { 26 } else { 92 })).with_max_fps(60.),
            move |el, t| el.h(height(t)),
        )
        .into_any_element()
    };
    col()
        .items_center()
        .gap(px(12.))
        .child(col().h(px(71.)).justify_end().child(cap))
        .child(
            bold()
                .font_family("Segoe UI")
                .text_size(px(31.))
                .child("FakeTypingSound"),
        )
}

fn footer(saved: bool) -> Div {
    row()
        .w_full()
        .justify_between()
        .flex_shrink_0()
        .child(small().text_size(px(12.)).when(saved, |v| {
            v.child("창을 닫아도 트레이에서 계속 실행됩니다.")
        }))
        .child(
            col()
                .items_end()
                .gap(px(1.))
                .font_family("Segoe UI")
                .text_size(px(11.5))
                .text_color(rgb(0xaaaaaa))
                .child(concat!("v", env!("CARGO_PKG_VERSION")))
                .child("Made by @tastypanzee"),
        )
}

fn centered() -> Div {
    col().items_center().w_full().text_center()
}

fn heading(text: &'static str) -> Div {
    bold().text_size(px(23.)).child(text)
}

fn secondary(text: &'static str) -> Div {
    div()
        .text_size(px(16.))
        .text_color(rgb(0xd0d0d0))
        .child(text)
}

impl Panel {
    fn devices(&self, cx: &mut Context<Self>) -> Div {
        let enabled = !self.leaving;
        let label = self
            .inputs
            .get(self.selected)
            .map(|i| i.label.clone())
            .unwrap_or_else(|| "연결된 마이크가 없습니다".into());
        let dropdown = row()
            .id("devices")
            .w_full()
            .h(px(42.))
            .gap(px(10.))
            .px(px(12.))
            .rounded(px(8.))
            .bg(rgb(BG))
            .child(symbol("\u{e720}").text_color(rgb(SOFT)))
            .child(div().flex_1().truncate().child(label))
            .child(symbol("\u{e70d}").text_size(px(12.)))
            .when(enabled && !self.inputs.is_empty(), |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(rgb(0x191919)))
                    .when(!self.menu, |el| {
                        el.on_click(cx.listener(|this, _, _, cx| this.act(Action::Devices, cx)))
                    })
            });
        let refresh = row()
            .id("refresh")
            .h(px(42.))
            .w(px(42.))
            .justify_center()
            .bg(rgb(BUTTON))
            .rounded(px(8.))
            .child(symbol("\u{e72c}"))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .hover(|s| s.bg(rgb(HOVER)))
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Refresh, cx)))
            });
        let selector = div()
            .relative()
            .flex_1()
            .min_w_0()
            .child(dropdown)
            .when(self.menu, |el| {
                let list = col()
                    .id("input-list")
                    .max_h(px(168.))
                    .overflow_y_scroll()
                    .p(px(4.))
                    .bg(rgb(0x303030))
                    .rounded(px(9.))
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.menu = false;
                        cx.notify();
                    }))
                    .children(self.inputs.iter().enumerate().map(|(i, input)| {
                        row()
                            .id(("input", i))
                            .px(px(10.))
                            .h(px(38.))
                            .flex_shrink_0()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)))
                            .text_color(rgb(if i == self.selected { MINT } else { TEXT }))
                            .child(div().truncate().child(input.label.clone()))
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.act(Action::Select(i), cx)),
                            )
                    }));
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(46.))
                        .child(deferred(list)),
                )
            });
        row()
            .gap(px(8.))
            .child(selector)
            .child(refresh)
            .when(!enabled, |el| el.opacity(0.6))
    }

    fn meter(&self) -> Div {
        let db = self.peak.log10() * 20.;
        let level = ((db + 60.) / 60.).clamp(0., 1.);
        let numeric = if db < -60. {
            "−∞ dB".into()
        } else {
            format!("{db:.0} dB")
        };
        col()
            .gap(px(8.))
            .child(
                row()
                    .justify_between()
                    .child(small().child("입력 레벨"))
                    .child(
                        small()
                            .font_family("Consolas")
                            .text_color(rgb(if db >= -3. { CORAL } else { SOFT }))
                            .child(numeric),
                    ),
            )
            .child(row().gap(px(3.)).children((0..44).map(|i| {
                let color = if i as f32 >= level * 44. {
                    0x404040
                } else if i >= 41 {
                    CORAL
                } else if i >= 35 {
                    0xffcc72
                } else {
                    MINT
                };
                div()
                    .flex_1()
                    .h(px(if matches!(self.screen, Screen::Recording(_)) {
                        20.
                    } else {
                        12.
                    }))
                    .rounded(px(2.))
                    .bg(rgb(color))
            })))
    }

    fn button(
        &self,
        cx: &mut Context<Self>,
        action: Action,
        label: &'static str,
        icon: &'static str,
        style: ButtonStyle,
    ) -> impl IntoElement + use<> {
        let (base, hover, text) = match style {
            ButtonStyle::Primary => (MINT, 0x98f7de, INK),
            ButtonStyle::Secondary => (BUTTON, HOVER, TEXT),
            ButtonStyle::Warning => (BUTTON, 0x493333, CORAL),
            ButtonStyle::Danger => (CORAL, 0xffb2aa, INK),
        };
        let tall = matches!(self.screen, Screen::Welcome | Screen::Prepare(_));
        let enabled = match action {
            Action::Instructions | Action::Monitor => !self.inputs.is_empty(),
            Action::Preview => self.bank.is_some() || self.draft.is_some(),
            _ => true,
        };
        row()
            .id(label)
            .flex_1()
            .justify_center()
            .gap(px(9.))
            .h(px(if tall {
                60.
            } else if self.screen == Screen::Setup {
                42.
            } else {
                50.
            }))
            .rounded(px(if tall { 15. } else { 11. }))
            .font_weight(FontWeight::BOLD)
            .text_size(px(if tall { 18. } else { 15. }))
            .text_color(rgb(text))
            .bg(rgb(base))
            .when(!icon.is_empty(), |el| {
                el.child(symbol(icon).text_size(px(if tall { 20. } else { 16. })))
            })
            .when(action == Action::Instructions, |el| el.child(dot(10., INK)))
            .child(label)
            .when_else(
                enabled,
                |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.bg(rgb(hover)))
                        .on_click(cx.listener(move |this, _, _, cx| this.act(action, cx)))
                },
                |el| el.opacity(0.42),
            )
    }

    fn primary(
        &self,
        cx: &mut Context<Self>,
        action: Action,
        label: &'static str,
        icon: &'static str,
    ) -> Div {
        row()
            .w(px(310.))
            .child(self.button(cx, action, label, icon, ButtonStyle::Primary))
    }

    fn preview_button(
        &self,
        cx: &mut Context<Self>,
        label: &'static str,
    ) -> impl IntoElement + use<> {
        let (label, icon) = if self.preview.is_some() {
            ("정지", "\u{e71a}")
        } else {
            (label, "\u{e768}")
        };
        self.button(cx, Action::Preview, label, icon, ButtonStyle::Secondary)
    }

    fn setup(&self, cx: &mut Context<Self>) -> Div {
        card()
            .gap(px(17.))
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        row()
                            .id("back")
                            .size(px(28.))
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(HOVER)))
                            .child(symbol("\u{e72b}"))
                            .on_click(cx.listener(|this, _, _, cx| this.act(Action::Back, cx))),
                    )
                    .child(bold().text_size(px(18.)).child("타건음 녹음")),
            )
            .child(
                col()
                    .gap(px(7.))
                    .child(small().child("입력 장치"))
                    .child(self.devices(cx)),
            )
            .child(self.meter())
            .child(
                row()
                    .gap(px(8.))
                    .child(self.button(
                        cx,
                        Action::Instructions,
                        "녹음 시작",
                        "",
                        ButtonStyle::Primary,
                    ))
                    .child(if self.monitor.is_some() {
                        self.button(
                            cx,
                            Action::Monitor,
                            "정지",
                            "\u{e71a}",
                            ButtonStyle::Warning,
                        )
                    } else {
                        self.button(
                            cx,
                            Action::Monitor,
                            "미리 듣기",
                            "\u{e768}",
                            ButtonStyle::Secondary,
                        )
                    }),
            )
    }

    fn quiet_intro(&self, cx: &mut Context<Self>) -> Div {
        centered()
            .gap(px(28.))
            .child(
                centered()
                    .gap(px(10.))
                    .child(heading("먼저 아무 소리도 내지 마세요."))
                    .child(secondary("준비가 되었으면 녹음 시작 버튼을 눌러주세요.")),
            )
            .child(illustration::quiet())
            .child(
                centered()
                    .gap(px(17.))
                    .child(self.primary(cx, Action::Start(Phase::Quiet), "녹음 시작", "\u{e720}"))
                    .child(
                        small()
                            .text_size(px(12.))
                            .child("모든 녹음본은 외부로 전송되지 않고 컴퓨터에 저장돼요."),
                    ),
            )
    }

    fn typing_intro(&self, cx: &mut Context<Self>) -> Div {
        centered()
            .gap(px(28.))
            .child(
                centered()
                    .gap(px(10.))
                    .child(heading("이제 키보드 소리를 내주세요."))
                    .child(secondary(
                        "타자는 천천히 소리가 겹치지 않도록 한번씩 눌러주세요.",
                    )),
            )
            .child(illustration::keyboard())
            .child(self.primary(
                cx,
                Action::Start(Phase::Typing),
                "타건음 녹음 시작",
                "\u{e720}",
            ))
    }

    fn recording(&self, phase: Phase, compact: bool) -> Div {
        centered()
            .gap(px(if compact { 12. } else { 24. }))
            .child(heading(match phase {
                Phase::Quiet => "아무 소리도 내지 마세요.",
                Phase::Typing => "타자를 천천히 입력해주세요.",
            }))
            .child(illustration::timer(self.remaining, self.remaining_fraction))
            .child(
                col()
                    .w(px(360.))
                    .gap(px(12.))
                    .child(self.meter())
                    .child(illustration::waveform(self.waveform, compact)),
            )
    }

    fn review(&self, cx: &mut Context<Self>) -> Div {
        centered()
            .gap(px(32.))
            .child(heading("타건음 녹음이 완료됐어요."))
            .child(
                col()
                    .w(px(376.))
                    .gap(px(12.))
                    .child(row().child(self.preview_button(cx, "녹음본 미리듣기")))
                    .child(
                        row()
                            .gap(px(12.))
                            .child(self.button(
                                cx,
                                Action::Setup,
                                "다시 녹음하기",
                                "\u{e72c}",
                                ButtonStyle::Secondary,
                            ))
                            .child(self.button(
                                cx,
                                Action::Apply,
                                "녹음 완료",
                                "\u{e73e}",
                                ButtonStyle::Primary,
                            )),
                    ),
            )
    }

    fn main_screen(&self, cx: &mut Context<Self>) -> Div {
        centered()
            .gap(px(20.))
            .child(brand(self.keycap_held, self.keycap_transition))
            .child(
                row()
                    .gap(px(12.))
                    .w_full()
                    .child(self.button(
                        cx,
                        Action::Setup,
                        "다시 녹음하기",
                        "\u{e720}",
                        ButtonStyle::Primary,
                    ))
                    .child(self.button(
                        cx,
                        Action::RequestDelete,
                        "녹음본 삭제",
                        "\u{e74d}",
                        ButtonStyle::Warning,
                    )),
            )
            .child(
                card()
                    .w_full()
                    .gap(px(17.))
                    .child(self.switch(
                        cx,
                        Action::Playback,
                        "키를 누를 때 타건음 재생",
                        self.settings.enabled,
                    ))
                    .child(self.volume(cx))
                    .child(div().h(px(1.)).bg(rgb(LINE)))
                    .child(self.switch(
                        cx,
                        Action::Startup,
                        "Windows 로그인 시 자동 실행",
                        self.startup,
                    )),
            )
    }

    fn delete(&self, cx: &mut Context<Self>) -> Div {
        centered()
            .gap(px(28.))
            .child(heading("저장한 타건음을 모두 삭제할까요?"))
            .child(
                row()
                    .gap(px(12.))
                    .w(px(372.))
                    .child(self.button(
                        cx,
                        Action::ConfirmDelete,
                        "전체 삭제",
                        "",
                        ButtonStyle::Danger,
                    ))
                    .child(self.button(cx, Action::Back, "취소", "", ButtonStyle::Secondary)),
            )
    }

    fn switch(
        &self,
        cx: &mut Context<Self>,
        action: Action,
        label: &'static str,
        checked: bool,
    ) -> impl IntoElement + use<> {
        let large = action == Action::Playback;
        let diameter = if large { 26. } else { 18. };
        row()
            .id(label)
            .justify_between()
            .h(px(if large { 40. } else { 30. }))
            .cursor_pointer()
            .hover(|s| s.text_color(rgb(MINT)))
            .on_click(cx.listener(move |this, _, _, cx| this.act(action, cx)))
            .child(
                bold()
                    .text_size(px(if large { 19. } else { 14. }))
                    .child(label),
            )
            .child(
                row()
                    .w(px(if large { 60. } else { 42. }))
                    .h(px(diameter + 8.))
                    .p(px(4.))
                    .rounded_full()
                    .bg(rgb(if checked { MINT } else { 0x606060 }))
                    .when(checked, |el| el.justify_end())
                    .child(dot(diameter, if checked { INK } else { TEXT })),
            )
    }

    fn volume(&self, cx: &mut Context<Self>) -> Div {
        let slider = self.slider.clone();
        let value = self.settings.volume as f32 / 100.;
        let track = canvas(
            move |bounds, _, _| slider.set(bounds),
            move |bounds, _, win, _| {
                let start = bounds.origin.x + px(8.);
                let y = bounds.origin.y + px(12.);
                let full = bounds.size.width - px(16.);
                let width = full * value;
                for (len, color) in [(full, 0x505050), (width, MINT)] {
                    win.paint_quad(
                        fill(
                            Bounds::new(point(start, y - px(2.5)), size(len, px(5.))),
                            rgb(color),
                        )
                        .corner_radii(px(2.5)),
                    );
                }
                win.paint_quad(
                    fill(
                        Bounds::new(
                            point(start + width - px(8.), y - px(8.)),
                            size(px(16.), px(16.)),
                        ),
                        rgb(TEXT),
                    )
                    .corner_radii(px(8.)),
                );
            },
        )
        .w_full()
        .h(px(24.));
        row()
            .gap(px(12.))
            .child(small().child("볼륨"))
            .child(div().flex_1().cursor_pointer().child(track).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.dragging = true;
                    this.change_volume(e.position.x, cx);
                }),
            ))
            .child(
                bold()
                    .w(px(41.))
                    .text_right()
                    .font_family("Segoe UI")
                    .text_color(rgb(MINT))
                    .child(format!("{}%", self.settings.volume)),
            )
            .child(
                row()
                    .id("listen")
                    .w(px(84.))
                    .h(px(26.))
                    .justify_center()
                    .flex_shrink_0()
                    .gap(px(7.))
                    .cursor_pointer()
                    .text_color(rgb(SOFT))
                    .hover(|s| s.text_color(rgb(MINT)))
                    .child(symbol(if self.preview.is_some() {
                        "\u{e71a}"
                    } else {
                        "\u{e768}"
                    }))
                    .child(div().text_size(px(13.)).child(if self.preview.is_some() {
                        "정지"
                    } else {
                        "미리 듣기"
                    }))
                    .on_click(cx.listener(|this, _, _, cx| this.act(Action::Preview, cx))),
            )
    }
}

enum ButtonStyle {
    Primary,
    Secondary,
    Warning,
    Danger,
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.screen {
            Screen::Welcome => centered()
                .gap(px(42.))
                .child(brand(false, 0))
                .child(self.primary(cx, Action::Setup, "타건음 녹음하기", "\u{e720}")),
            Screen::Setup => self.setup(cx),
            Screen::Prepare(Phase::Quiet) => self.quiet_intro(cx),
            Screen::Prepare(Phase::Typing) => self.typing_intro(cx),
            Screen::Countdown(_) => centered()
                .gap(px(28.))
                .child(heading("곧 녹음이 시작됩니다."))
                .child(illustration::countdown(Phase::COUNTDOWN, self.remaining)),
            Screen::Recording(phase) => {
                self.recording(phase, window.viewport_size().height < px(480.))
            }
            Screen::Review => self.review(cx),
            Screen::Main => self.main_screen(cx),
            Screen::Delete => self.delete(cx),
        };

        let home = matches!(self.screen, Screen::Welcome | Screen::Main);
        let leaving = self.leaving;
        let contents = col()
            .min_h_full()
            .w_full()
            .px(px(26.))
            .py(px(22.))
            .gap(px(12.))
            .child(
                col()
                    .items_center()
                    .justify_center()
                    .flex_grow(1.)
                    .flex_shrink_0()
                    .gap(px(14.))
                    .child(div().w_full().max_w(px(500.)).child(page))
                    .when_some(self.error.clone(), |el, e| {
                        el.child(small().text_center().text_color(rgb(CORAL)).child(e))
                    }),
            )
            .when(home, |el| el.child(footer(self.screen == Screen::Main)))
            .with_animation(
                ("fade", self.transition_id),
                Animation::new(if leaving { FADE_OUT } else { FADE_IN }),
                move |el, t| {
                    let f = t * t * (3. - 2. * t);
                    el.opacity(if leaving { 1. - f } else { f })
                },
            );

        col()
            .id("panel")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    if this.monitor.is_some() && !this.menu {
                        this.act(Action::Monitor, cx);
                    } else {
                        this.act(Action::Back, cx);
                    }
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .bg(rgb(BG))
            .text_size(px(14.))
            .font_family("Malgun Gothic")
            .text_color(rgb(TEXT))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if this.dragging {
                    if e.dragging() {
                        this.change_volume(e.position.x, cx);
                    } else {
                        this.end_drag(cx);
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.end_drag(cx)),
            )
            .child(contents)
    }
}
