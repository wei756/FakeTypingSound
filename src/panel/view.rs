use super::*;
use gpui::{
    Div, FontWeight, MouseButton, MouseMoveEvent, Window, canvas, deferred, div, fill, point,
    relative, rgb,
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

fn keycap() -> Div {
    div()
        .w(px(42.))
        .h(px(39.))
        .bg(rgb(0x21998e))
        .rounded(px(10.))
        .child(
            row()
                .w_full()
                .h(px(33.))
                .justify_center()
                .rounded(px(9.))
                .bg(rgb(MINT))
                .gap(px(3.))
                .children(
                    [8., 16., 23., 14., 8.]
                        .map(|height| div().bg(rgb(INK)).w(px(3.6)).h(px(height)).rounded_full()),
                ),
        )
}

impl Panel {
    fn header() -> Div {
        row()
            .gap(px(12.))
            .flex_shrink_0()
            .h(px(48.))
            .child(keycap())
            .child(
                bold()
                    .font_family("Segoe UI")
                    .text_size(px(23.))
                    .child("FakeTypingSound"),
            )
    }

    fn devices(&self, cx: &mut Context<Self>) -> Div {
        let enabled = !self.busy() && !self.confirming_delete;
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
                div().flex_1().h(px(12.)).rounded(px(2.)).bg(rgb(color))
            })))
    }

    fn button(
        &self,
        cx: &mut Context<Self>,
        action: Action,
        label: &'static str,
        enabled: bool,
        primary: bool,
    ) -> impl IntoElement + use<> {
        let (base, selected, text) = match action {
            Action::Finish | Action::ConfirmDelete => (CORAL, 0xffb2aa, INK),
            Action::RequestDelete => (BUTTON, 0x493333, CORAL),
            _ if primary => (MINT, 0x98f7de, INK),
            _ => (BUTTON, HOVER, TEXT),
        };
        row()
            .id(label)
            .justify_center()
            .gap(px(7.))
            .h(px(42.))
            .flex_1()
            .rounded(px(9.))
            .font_weight(FontWeight::BOLD)
            .bg(rgb(base))
            .text_color(rgb(text))
            .when(action == Action::RequestDelete, |el| {
                el.child(symbol("\u{e74d}"))
            })
            .when(action == Action::Record, |el| {
                el.child(dot(10., if primary { INK } else { CORAL }))
            })
            .when(action == Action::Finish, |el| {
                el.child(div().size(px(10.)).rounded(px(2.)).bg(rgb(INK)))
            })
            .when(action == Action::Preview, |el| {
                el.child(symbol(if self.preview.is_none() {
                    "\u{e768}"
                } else {
                    "\u{e71a}"
                }))
            })
            .child(label)
            .when_else(
                enabled,
                |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.bg(rgb(selected)))
                        .on_click(cx.listener(move |this, _, _, cx| this.act(action, cx)))
                },
                |el| el.opacity(0.45),
            )
    }

    fn recording(&self, cx: &mut Context<Self>) -> Div {
        let recording = self.capture.is_some();
        let quiet = self.measuring_noise();
        let (elapsed, duration) = if quiet {
            (self.seconds, QUIET_SECS)
        } else {
            ((self.seconds - QUIET_SECS as f32).max(0.), RECORD_SECS)
        };
        let counting = self.countdown > 0;
        let review = self.draft.is_some() && !self.busy();
        let has_audio = self.bank.is_some() || review;
        let count = self
            .draft
            .as_ref()
            .or(self.bank.as_ref())
            .map_or(0, |b| b.clips.len());
        let (title, subtitle) = if self.confirming_delete {
            (
                "저장한 타건음을 모두 삭제할까요?",
                format!("타건음 {count}개는 복구할 수 없습니다. 볼륨과 장치 설정은 유지됩니다."),
            )
        } else if self.processing {
            (
                "배경 소음 제거 중",
                "묵음 구간과 타건음을 비교하고 있어요.".to_string(),
            )
        } else if counting {
            (
                "녹음 준비",
                format!(
                    "먼저 {QUIET_SECS}초간 주변 소리를 녹음합니다. 말하거나 키를 누르지 마세요."
                ),
            )
        } else if quiet {
            (
                "1단계 · 묵음 녹음 중",
                format!("키를 누르지 말고 조용히 기다려 주세요.   {elapsed:.1} / {duration}초"),
            )
        } else if recording {
            (
                "2단계 · 지금 키보드를 눌러 주세요",
                format!("여러 키를 한 번씩 천천히 눌러 주세요.   {elapsed:.1} / {duration}초"),
            )
        } else if review {
            (
                "새 타건음 확인",
                format!("배경 소음을 줄인 타건음 {count}개를 미리 듣고 저장하세요."),
            )
        } else if has_audio {
            (
                "내 타건음",
                format!("저장된 소리 {count}개를 무작위로 골라 재생합니다."),
            )
        } else {
            (
                "타건음 녹음",
                format!(
                    "{COUNTDOWN_SECS}초 카운트다운 후 묵음 {QUIET_SECS}초, 타건음 {RECORD_SECS}초를 차례로 녹음합니다."
                ),
            )
        };
        let actions = if self.confirming_delete {
            // Cancel occupies the original delete button's position on double-click.
            row()
                .gap(px(8.))
                .child(self.button(cx, Action::ConfirmDelete, "전체 삭제", true, true))
                .child(self.button(cx, Action::Cancel, "취소", true, false))
        } else if counting {
            row()
                .gap(px(8.))
                .child(
                    row()
                        .flex_1()
                        .justify_center()
                        .gap(px(6.))
                        .text_color(rgb(MINT))
                        .child(
                            bold()
                                .font_family("Segoe UI")
                                .text_size(px(24.))
                                .child(self.countdown.to_string()),
                        )
                        .child(bold().child("초 후 녹음 시작")),
                )
                .child(self.button(cx, Action::Cancel, "취소", true, false))
        } else if quiet || self.processing {
            let hint = if quiet {
                "잠시 후 타건 녹음이 시작됩니다"
            } else {
                "타건음 분리 중"
            };
            row()
                .gap(px(8.))
                .child(
                    small()
                        .flex_1()
                        .text_center()
                        .text_color(rgb(MINT))
                        .child(hint),
                )
                .child(self.button(cx, Action::Cancel, "취소", true, false))
        } else if recording {
            row()
                .gap(px(8.))
                .child(self.button(cx, Action::Finish, "녹음 완료", true, true))
                .child(self.button(cx, Action::Cancel, "취소", true, false))
        } else {
            row()
                .gap(px(8.))
                .when(review, |el| {
                    el.child(self.button(cx, Action::Apply, "저장", true, true))
                })
                .child(self.button(
                    cx,
                    Action::Record,
                    if has_audio {
                        "다시 녹음"
                    } else {
                        "녹음 시작"
                    },
                    !self.inputs.is_empty(),
                    !review,
                ))
                .child(self.button(
                    cx,
                    Action::Preview,
                    if self.preview.is_some() {
                        "정지"
                    } else {
                        "미리 듣기"
                    },
                    has_audio,
                    false,
                ))
                .when(self.can_delete(), |el| {
                    el.child(self.button(cx, Action::RequestDelete, "녹음 삭제", true, false))
                })
                .when(review, |el| {
                    el.child(self.button(cx, Action::Cancel, "취소", true, false))
                })
        };
        card()
            .gap(px(16.))
            .child(
                col()
                    .gap(px(5.))
                    .child(bold().text_size(px(18.)).child(title))
                    .child(small().child(subtitle)),
            )
            .child(
                col()
                    .gap(px(7.))
                    .child(small().child("입력 장치"))
                    .child(self.devices(cx)),
            )
            .child(self.meter())
            .when(recording, |el| {
                el.child(
                    div().w_full().h(px(3.)).rounded_full().bg(rgb(LINE)).child(
                        div()
                            .w(relative((elapsed / duration as f32).min(1.)))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(if quiet { MINT } else { CORAL })),
                    ),
                )
            })
            .child(actions)
            .when_some(self.error.clone(), |el, msg| {
                el.child(small().text_color(rgb(CORAL)).child(msg))
            })
    }

    fn switch(
        &self,
        cx: &mut Context<Self>,
        action: Action,
        label: &'static str,
        checked: bool,
    ) -> impl IntoElement + use<> {
        row()
            .id(label)
            .justify_between()
            .h(px(30.))
            .cursor_pointer()
            .hover(|s| s.text_color(rgb(MINT)))
            .on_click(cx.listener(move |this, _, _, cx| this.act(action, cx)))
            .child(bold().child(label))
            .child(
                row()
                    .w(px(42.))
                    .h(px(24.))
                    .p(px(3.))
                    .rounded_full()
                    .bg(rgb(if checked { MINT } else { 0x606060 }))
                    .when(checked, |el| el.justify_end())
                    .child(dot(18., if checked { INK } else { TEXT })),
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
            .child(small().child("재생 볼륨"))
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
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let playback = self.switch(
            cx,
            Action::Playback,
            "키를 누를 때 타건음 재생",
            self.settings.enabled,
        );
        let startup = self.switch(
            cx,
            Action::Startup,
            "Windows 로그인 시 자동 실행",
            self.startup,
        );
        col()
            .id("panel")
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
            .child(
                col()
                    .flex_shrink_0()
                    .min_h_full()
                    .p(px(24.))
                    .gap(px(16.))
                    .w_full()
                    .child(Self::header())
                    .child(self.recording(cx))
                    .child(
                        card()
                            .gap(px(14.))
                            .child(playback)
                            .child(self.volume(cx))
                            .child(div().h(px(1.)).bg(rgb(LINE)))
                            .child(startup),
                    )
                    .child(
                        row()
                            .mt_auto()
                            .justify_between()
                            .child(
                                small()
                                    .text_size(px(12.))
                                    .child("창을 닫아도 트레이에서 계속 실행됩니다."),
                            )
                            .child(
                                div()
                                    .font_family("Segoe UI")
                                    .text_size(px(11.))
                                    .text_color(rgb(0xa0a0a0))
                                    .child("Made by @tastypanzee"),
                            ),
                    ),
            )
    }
}
