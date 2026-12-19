use crate::{
    audio::{self, Capture, Input, Player, QUIET_SECS, TAKE_SECS},
    sound::{Bank, RECORD_SECS},
    startup,
    storage::{self, Preferences},
    tray,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    App, Bounds, Context, Pixels, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px,
    size,
};
use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

mod view;

const COUNTDOWN_SECS: u8 = 3;

pub fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(552.), px(655.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("FakeTypingSound".into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(500.), px(420.))),
            ..Default::default()
        };
        let opening = cx.open_window(options, |_, cx| cx.new(|_| Panel::new()));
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Devices,
    Refresh,
    Select(usize),
    Record,
    Finish,
    Cancel,
    Apply,
    Preview,
    RequestDelete,
    ConfirmDelete,
    Playback,
    Startup,
}

struct Panel {
    inputs: Vec<Input>,
    selected: usize,
    menu: bool,
    settings: Preferences,
    startup: bool,
    bank: Option<Arc<Bank>>,
    draft: Option<Arc<Bank>>,
    confirming_delete: bool,
    countdown: u8,
    capture: Option<Capture>,
    processing: bool,
    peak: f32,
    seconds: f32,
    preview: Option<Player>,
    generation: u64,
    error: Option<String>,
    slider: Rc<Cell<Bounds<Pixels>>>,
    dragging: bool,
}

impl Panel {
    fn new() -> Self {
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
        let mut panel = Self {
            inputs: Vec::new(),
            selected: 0,
            menu: false,
            settings,
            startup: startup::enabled().unwrap_or(false),
            bank,
            draft: None,
            confirming_delete: false,
            countdown: 0,
            capture: None,
            processing: false,
            seconds: 0.,
            peak: 0.,
            preview: None,
            generation: 0,
            error,
            slider: Rc::default(),
            dragging: false,
        };
        if let Err(e) = panel.refresh() {
            panel.error = Some(e.to_string());
        }
        panel
    }

    fn refresh(&mut self) -> Result<()> {
        self.inputs = audio::inputs().context("입력 장치 목록을 불러오지 못했습니다.")?;
        self.selected = self
            .inputs
            .iter()
            .position(|x| x.id == self.settings.input)
            .unwrap_or(0);
        Ok(())
    }

    fn execute(&mut self, action: Action, cx: &mut Context<Self>) -> Result<()> {
        if action != Action::Devices {
            self.menu = false;
        }
        match action {
            Action::Devices => self.menu = !self.menu,
            Action::Refresh => self.refresh()?,
            Action::Select(i) => {
                self.selected = i;
                self.settings.input = self.inputs[i].id.clone();
                self.settings.save()?;
            }
            Action::Record => self.count_down(cx)?,
            Action::Finish => self.finish(cx),
            Action::Cancel if self.confirming_delete => self.confirming_delete = false,
            Action::Cancel => {
                self.generation += 1;
                if !self.busy() {
                    self.draft = None;
                }
                self.countdown = 0;
                self.capture = None;
                self.processing = false;
                self.preview = None;
                self.seconds = 0.;
                self.peak = 0.;
                tray::reload();
            }
            Action::Apply => {
                if let Some(bank) = &self.draft {
                    self.settings.save()?;
                    storage::save_bank(bank)?;
                    self.bank = self.draft.take();
                    self.preview = None;
                    self.generation += 1;
                    tray::reload();
                }
            }
            Action::Preview => self.preview(cx)?,
            Action::RequestDelete => {
                if self.can_delete() {
                    self.generation += 1;
                    self.preview = None;
                    self.confirming_delete = true;
                }
            }
            Action::ConfirmDelete => {
                if self.confirming_delete && self.can_delete() {
                    // Retain the original until the file removal has succeeded.
                    storage::delete_bank()?;
                    self.bank = None;
                    self.confirming_delete = false;
                    self.seconds = 0.;
                    self.peak = 0.;
                    // Reloading an empty bank stops playback and unregisters Raw Input.
                    tray::reload();
                }
            }
            Action::Playback => {
                let mut next = self.settings.clone();
                next.enabled = !next.enabled;
                next.save()?;
                self.settings = next;
                if !self.busy() {
                    tray::reload();
                }
            }
            Action::Startup => {
                startup::set(!self.startup)
                    .context("시작 프로그램 등록 상태를 변경하지 못했습니다.")?;
                self.startup = !self.startup;
            }
        }
        Ok(())
    }

    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        self.error = self.execute(action, cx).err().map(|e| e.to_string());
        cx.notify();
    }

    fn busy(&self) -> bool {
        self.countdown > 0 || self.capture.is_some() || self.processing
    }

    fn can_delete(&self) -> bool {
        self.bank.is_some() && self.draft.is_none() && !self.busy()
    }

    fn measuring_noise(&self) -> bool {
        self.capture.is_some() && self.seconds < QUIET_SECS as f32
    }

    fn count_down(&mut self, cx: &mut Context<Self>) -> Result<()> {
        if self.busy() {
            return Ok(());
        }
        self.inputs
            .get(self.selected)
            .context("마이크를 연결한 뒤 새로 고침을 눌러 주세요.")?;
        ensure!(
            tray::suspend(),
            "트레이가 종료되었습니다. 앱을 다시 실행해 주세요."
        );
        self.preview = None;
        self.generation += 1;
        self.peak = 0.;
        self.seconds = 0.;
        self.countdown = COUNTDOWN_SECS;
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            for remaining in (0..COUNTDOWN_SECS).rev() {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let active = this.update(cx, |this, cx| {
                    // Cancel and retry must invalidate the old delayed start.
                    if this.generation != generation || this.countdown == 0 {
                        return false;
                    }
                    this.countdown = remaining;
                    if remaining == 0
                        && let Err(error) = this.start_capture(cx)
                    {
                        tray::reload();
                        this.error = Some(error.to_string());
                    }
                    cx.notify();
                    true
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }

    fn start_capture(&mut self, cx: &mut Context<Self>) -> Result<()> {
        let input = self
            .inputs
            .get(self.selected)
            .context("입력 장치를 확인해 주세요.")?;
        match Capture::start(input) {
            Ok(stream) => self.capture = Some(stream),
            Err(_) => {
                anyhow::bail!(
                    "녹음할 수 없습니다. 마이크 연결과 Windows 마이크 권한을 확인해 주세요."
                );
            }
        }
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let again = this.update(cx, |this, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    let Some(capture) = &this.capture else {
                        return false;
                    };
                    if capture.failed() {
                        this.capture = None;
                        this.peak = 0.;
                        this.error =
                            Some("녹음이 중단되었습니다. 마이크 연결을 확인해 주세요.".into());
                        tray::reload();
                    } else {
                        this.peak = capture.peak().max(this.peak * 0.81);
                        this.seconds = capture.seconds();
                        if this.seconds >= TAKE_SECS as f32 {
                            this.act(Action::Finish, cx);
                        }
                    }
                    cx.notify();
                    this.capture.is_some()
                });
                if !matches!(again, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if self.measuring_noise() {
            return;
        }
        let Some(capture) = self.capture.take() else {
            return;
        };
        let recording = capture.finish();
        self.peak = 0.;
        self.processing = true;
        let generation = self.generation;
        let work = cx
            .background_executor()
            .spawn(async move { recording.process() });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.processing = false;
                tray::reload();
                match result {
                    Ok(bank) => this.draft = Some(Arc::new(bank)),
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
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
