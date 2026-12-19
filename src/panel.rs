use crate::{
    audio::{self, Capture, Input, Monitor, Phase, Player, Recording},
    sound::Bank,
    startup,
    storage::{self, Preferences},
    tray,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Bounds, Context, FocusHandle, Pixels, TitlebarOptions, WindowBounds, WindowOptions,
    prelude::*, px, size,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

mod illustration;
mod view;

const FADE_OUT: Duration = Duration::from_millis(125);
const FADE_IN: Duration = Duration::from_millis(175);

pub fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(552.), px(596.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("FakeTypingSound".into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(500.), px(420.))),
            ..Default::default()
        };
        let opening = cx.open_window(options, |window, cx| {
            cx.new(|cx| {
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                Panel::animate_keycap(window, cx);
                Panel::new(focus)
            })
        });
        cx.spawn(async move |cx| match opening.await {
            Ok(_) => cx.update(|cx| cx.activate(true)),
            Err(e) => {
                tray::report(&format!("설정 창을 열 수 없습니다.\n{e}"));
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Welcome,
    Setup,
    Prepare(Phase),
    Countdown(Phase),
    Recording(Phase),
    Review,
    Main,
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Setup,
    Devices,
    Refresh,
    Select(usize),
    Monitor,
    Instructions,
    Start(Phase),
    Back,
    Apply,
    Preview,
    RequestDelete,
    ConfirmDelete,
    Playback,
    Startup,
}

struct Panel {
    focus: FocusHandle,
    screen: Screen,
    leaving: bool,
    transition_id: usize,
    keycap_held: bool,
    keycap_transition: usize,
    inputs: Vec<Input>,
    selected: usize,
    menu: bool,
    settings: Preferences,
    startup: bool,
    bank: Option<Arc<Bank>>,
    draft: Option<Arc<Bank>>,
    quiet: Option<Recording>,
    remaining: usize,
    remaining_fraction: f32,
    waveform: audio::Waveform,
    capture: Option<Capture>,
    monitor: Option<Monitor>,
    peak: f32,
    preview: Option<Player>,
    generation: u64,
    error: Option<String>,
    slider: Rc<Cell<Bounds<Pixels>>>,
    dragging: bool,
}

impl Panel {
    fn new(focus: FocusHandle) -> Self {
        let mut error = None;
        let settings = Preferences::load().unwrap_or_else(|_| {
            error = Some("설정을 읽지 못해 기본값을 사용합니다.".into());
            Preferences::default()
        });
        let bank = storage::read_bank()
            .unwrap_or_else(|e| {
                error = Some(e.to_string());
                None
            })
            .map(Arc::new);

        Self {
            focus,
            screen: if bank.is_some() {
                Screen::Main
            } else {
                Screen::Welcome
            },
            leaving: false,
            transition_id: 0,
            keycap_held: false,
            keycap_transition: 0,
            inputs: Vec::new(),
            selected: 0,
            menu: false,
            settings,
            startup: startup::enabled().unwrap_or(false),
            bank,
            draft: None,
            quiet: None,
            remaining: 0,
            remaining_fraction: 0.,
            waveform: audio::Waveform::default(),
            capture: None,
            monitor: None,
            peak: 0.,
            preview: None,
            generation: 0,
            error,
            slider: Rc::default(),
            dragging: false,
        }
    }

    fn animate_keycap(window: &gpui::Window, cx: &mut Context<Self>) {
        let Some(states) = tray::keycap_events(window) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            while let Ok(held) = states.recv().await {
                let updated = this.update(cx, |this, cx| {
                    this.keycap_held = held && this.settings.enabled;
                    if this.screen == Screen::Main && !this.leaving && this.settings.enabled {
                        this.keycap_transition = if cx.reduce_motion() {
                            0
                        } else {
                            this.keycap_transition.wrapping_add(1)
                        };
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn home(&self) -> Screen {
        if self.bank.is_some() {
            Screen::Main
        } else {
            Screen::Welcome
        }
    }

    fn refresh(&mut self) -> Result<()> {
        self.inputs.clear();
        self.inputs = audio::inputs().context("입력 장치 목록을 불러오지 못했습니다.")?;
        self.selected = self
            .inputs
            .iter()
            .position(|x| x.id == self.settings.input)
            .unwrap_or(0);
        Ok(())
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.leaving {
            return;
        }
        if self.menu && action == Action::Back {
            self.menu = false;
        } else {
            self.error = None;
            if let Err(e) = self.execute(action, cx) {
                self.error = Some(e.to_string());
            }
        }
        cx.notify();
    }

    fn execute(&mut self, action: Action, cx: &mut Context<Self>) -> Result<()> {
        if action != Action::Devices {
            self.menu = false;
        }
        match action {
            Action::Setup => self.go(Screen::Setup, cx),
            Action::Devices => self.menu = !self.menu,
            Action::Refresh => {
                self.stop_monitor();
                self.refresh()?;
            }
            Action::Select(i) => {
                self.stop_monitor();
                self.selected = i;
                self.settings.input = self.inputs[i].id.clone();
                self.settings.save()?;
            }
            Action::Monitor => self.toggle_monitor(cx)?,
            Action::Instructions => self.go(Screen::Prepare(Phase::Quiet), cx),
            Action::Start(phase) => {
                ensure!(
                    self.screen == Screen::Prepare(phase)
                        && self.inputs.get(self.selected).is_some(),
                    "입력 장치를 확인해 주세요."
                );
                ensure!(
                    phase == Phase::Quiet || self.quiet.is_some(),
                    "묵음부터 다시 녹음해 주세요."
                );
                ensure!(
                    tray::suspend(),
                    "트레이가 종료되었습니다. 앱을 다시 실행해 주세요."
                );
                self.go(Screen::Countdown(phase), cx);
            }
            Action::Back => self.back(cx),
            Action::Apply => {
                if let Some(bank) = &self.draft {
                    self.settings.save()?;
                    storage::save_bank(bank)?;
                    self.bank = self.draft.take();
                    tray::reload();
                    self.go(Screen::Main, cx);
                }
            }
            Action::Preview => self.preview(cx)?,
            Action::RequestDelete => self.go(Screen::Delete, cx),
            Action::ConfirmDelete => {
                if self.screen == Screen::Delete && self.bank.is_some() {
                    storage::delete_bank()?;
                    tray::reload();
                    self.go(Screen::Welcome, cx);
                }
            }
            Action::Playback => {
                let mut next = self.settings.clone();
                next.enabled = !next.enabled;
                next.save()?;
                self.settings = next;
                self.keycap_held = false;
                self.keycap_transition = 0;
                tray::reload();
            }
            Action::Startup => {
                startup::set(!self.startup)
                    .context("시작 프로그램 등록 상태를 변경하지 못했습니다.")?;
                self.startup = !self.startup;
            }
        }
        Ok(())
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        let target = match self.screen {
            Screen::Welcome | Screen::Main => return,
            Screen::Delete | Screen::Review => self.home(),
            Screen::Setup if self.draft.is_some() => Screen::Review,
            Screen::Setup => self.home(),
            Screen::Prepare(_) => Screen::Setup,
            Screen::Countdown(phase) | Screen::Recording(phase) => {
                self.capture = None;
                tray::reload();
                if phase == Phase::Typing && self.quiet.is_none() {
                    Screen::Setup
                } else {
                    Screen::Prepare(phase)
                }
            }
        };
        self.go(target, cx);
    }

    // Keep the old contents in place during the fade-out. Only the new
    // screen may start a timer or open a microphone after the handoff.
    fn go(&mut self, target: Screen, cx: &mut Context<Self>) {
        self.generation += 1;
        self.stop_monitor();
        self.preview = None;
        self.menu = false;
        self.leaving = true;
        self.keycap_transition = 0;
        self.transition_id += 1;
        if cx.reduce_motion() {
            self.enter(target, cx);
            return;
        }
        let id = self.transition_id;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FADE_OUT).await;
            let _ = this.update(cx, |this, cx| {
                if this.transition_id == id {
                    this.enter(target, cx);
                }
            });
        })
        .detach();
    }

    fn enter(&mut self, target: Screen, cx: &mut Context<Self>) {
        if matches!(self.screen, Screen::Recording(_)) {
            self.waveform = audio::Waveform::default();
        }
        self.screen = target;
        self.leaving = false;
        self.transition_id += 1;
        self.peak = 0.;
        match target {
            Screen::Welcome | Screen::Main => {
                if target == Screen::Welcome {
                    self.bank = None;
                }
                self.quiet = None;
                self.draft = None;
                self.inputs.clear();
            }
            Screen::Setup => {
                self.quiet = None;
                if let Err(e) = self.refresh() {
                    self.error = Some(e.to_string());
                }
            }
            Screen::Countdown(phase) => self.count_down(phase, cx),
            Screen::Recording(phase) => {
                if let Err(e) = self.start_capture(phase, cx) {
                    self.recording_error(e.to_string(), cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    fn count_down(&mut self, phase: Phase, cx: &mut Context<Self>) {
        self.remaining = Phase::COUNTDOWN as usize;
        let generation = self.generation;
        let fade = if cx.reduce_motion() {
            Duration::ZERO
        } else {
            FADE_OUT
        };
        cx.spawn(async move |this, cx| {
            let start = Instant::now();
            for elapsed in 1..=Phase::COUNTDOWN {
                let last = elapsed == Phase::COUNTDOWN;
                let deadline =
                    Duration::from_secs(elapsed as u64) - if last { fade } else { Duration::ZERO };
                cx.background_executor()
                    .timer(deadline.saturating_sub(start.elapsed()))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    if last {
                        this.go(Screen::Recording(phase), cx);
                    } else {
                        this.remaining = (Phase::COUNTDOWN - elapsed) as usize;
                        cx.notify();
                    }
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn stop_monitor(&mut self) {
        if self.monitor.take().is_some() {
            self.peak = 0.;
            tray::reload();
        }
    }

    fn toggle_monitor(&mut self, cx: &mut Context<Self>) -> Result<()> {
        if self.monitor.is_some() {
            self.stop_monitor();
            return Ok(());
        }
        let input = self
            .inputs
            .get(self.selected)
            .context("입력 장치를 확인해 주세요.")?;
        ensure!(
            tray::suspend_for_monitor(),
            "트레이가 종료되었습니다. 앱을 다시 실행해 주세요."
        );
        let monitor = Monitor::start(input).inspect_err(|_| tray::reload())?;
        self.monitor = Some(monitor);
        self.watch_input(cx);
        Ok(())
    }

    fn start_capture(&mut self, phase: Phase, cx: &mut Context<Self>) -> Result<()> {
        self.remaining = phase.duration();
        self.remaining_fraction = 1.;
        let input = self
            .inputs
            .get(self.selected)
            .context("입력 장치를 확인해 주세요.")?;
        self.capture =
            Some(Capture::start(input, phase).context(
                "녹음할 수 없습니다. 마이크 연결과 Windows 마이크 권한을 확인해 주세요.",
            )?);
        self.watch_input(cx);
        Ok(())
    }

    fn watch_input(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let again = this.update(cx, |this, cx| {
                    this.generation == generation && this.update_input(cx)
                });
                if !matches!(again, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn update_input(&mut self, cx: &mut Context<Self>) -> bool {
        match self.screen {
            Screen::Setup => {
                let Some(monitor) = &self.monitor else {
                    return false;
                };
                self.peak = monitor.peak().max(self.peak * 0.81);
                if monitor.failed() {
                    self.error = Some(
                        "미리 듣기가 중단되었습니다. 마이크와 출력 장치를 확인해 주세요.".into(),
                    );
                    self.stop_monitor();
                    cx.notify();
                    return false;
                }
            }
            Screen::Recording(phase) => {
                let Some(capture) = &mut self.capture else {
                    return false;
                };
                if capture.failed() {
                    self.recording_error(
                        "녹음이 중단되었습니다. 마이크 연결을 확인해 주세요.".into(),
                        cx,
                    );
                    return false;
                }
                self.peak = capture.peak().max(self.peak * 0.81);
                let (seconds, fraction) = capture.remaining();
                capture.update_waveform(&mut self.waveform);
                self.remaining = seconds;
                self.remaining_fraction = fraction;
                if seconds == 0 {
                    self.finish(phase, cx);
                    return false;
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn recording_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.capture = None;
        tray::reload();
        self.error = Some(message);
        self.go(Screen::Setup, cx);
    }

    fn finish(&mut self, phase: Phase, cx: &mut Context<Self>) {
        let Some(capture) = self.capture.take() else {
            return;
        };
        let recorded = capture.finish();
        tray::reload();
        if phase == Phase::Quiet {
            self.quiet = Some(recorded);
            self.go(Screen::Prepare(Phase::Typing), cx);
            return;
        }
        let Some(quiet) = self.quiet.take() else {
            self.recording_error("묵음부터 다시 녹음해 주세요.".into(), cx);
            return;
        };
        let generation = self.generation;
        let work = cx
            .background_executor()
            .spawn(async move { quiet.process(recorded) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(bank) => {
                        this.draft = Some(Arc::new(bank));
                        this.go(Screen::Review, cx);
                    }
                    Err(e) => {
                        this.error = Some(e.to_string());
                        this.go(Screen::Setup, cx);
                    }
                }
            });
        })
        .detach();
    }

    fn preview(&mut self, cx: &mut Context<Self>) -> Result<()> {
        self.generation += 1;
        if self.preview.take().is_some() {
            return Ok(());
        }
        let bank = self
            .draft
            .as_ref()
            .or(self.bank.as_ref())
            .context("먼저 타건음을 녹음해 주세요.")?;
        let mut player = Player::open(bank.clone(), self.settings.volume)
            .context("기본 출력 장치를 열 수 없습니다. Windows 소리 설정을 확인해 주세요.")?;
        player.strike()?;
        self.preview = Some(player);
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            for delay in [175, 110, 135, 255, 120, 420] {
                cx.background_executor()
                    .timer(Duration::from_millis(delay))
                    .await;
                let again = this.update(cx, |this, cx| {
                    if generation != this.generation {
                        return false;
                    }
                    if let Some(p) = &mut this.preview {
                        if delay < 420 && p.strike().is_ok() {
                            return true;
                        }
                        if p.failed() {
                            this.error =
                                Some("재생이 중단되었습니다. 출력 장치를 확인해 주세요.".into());
                        }
                    }
                    this.preview = None;
                    cx.notify();
                    false
                });
                if !matches!(again, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }

    fn change_volume(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.slider.get();
        let width = bounds.size.width - px(16.);
        if width <= px(0.) {
            return;
        }
        let value = ((x - bounds.origin.x - px(8.)) / width * 100.)
            .round()
            .clamp(0., 100.) as u8;
        if value != self.settings.volume {
            self.settings.volume = value;
            if let Some(p) = &self.preview {
                p.set_volume(value);
            }
            tray::set_volume(value);
            cx.notify();
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.dragging {
            self.dragging = false;
            if let Err(e) = self.settings.save() {
                self.error = Some(e.to_string());
            }
            cx.notify();
        }
    }
}
