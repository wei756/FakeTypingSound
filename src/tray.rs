//! Lightweight resident process. Only the settings child initializes GPUI.
//! Wait for messages, scheduled playback, or the settings process to exit.
mod keys;
mod timing;
use crate::{
    audio::Player,
    sound::Bank,
    storage::{self, Preferences},
};
use anyhow::{Context, Result, ensure};
use keys::HeldKeys;
use std::{
    env, io,
    os::windows::io::AsRawHandle,
    process::{Child, Command},
    ptr::{null, null_mut},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use timing::Timing;
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Input::*, Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

const CLASS: PCWSTR = w!("FakeTypingSound.Resident.1");
const TITLE: PCWSTR = w!("FakeTypingSound");
const NOTIFY: u32 = WM_APP + 1;
const TRAY_CLICK: u32 = WM_APP + 2;
const OPEN: u32 = WM_APP + 3;
const EXIT: u32 = WM_APP + 4;
const RELOAD: u32 = WM_APP + 5;
const MUTE: u32 = WM_APP + 6;
const VOLUME: u32 = WM_APP + 7;
const RESTORE_ICON: u32 = WM_APP + 8;
const PANEL_READY: u32 = WM_APP + 9;
const KEYCAP_STATE: u32 = WM_APP + 0x241;
const IDLE: usize = 10;
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(u32::MAX);

fn send(msg: u32, param: usize) -> bool {
    unsafe {
        let hwnd = FindWindowW(CLASS, null());
        !hwnd.is_null() && PostMessageW(hwnd, msg, param, 0) != 0
    }
}

pub fn reload() {
    send(RELOAD, 0);
}
pub fn suspend() -> bool {
    send(MUTE, 0)
}
pub fn suspend_for_monitor() -> bool {
    send(MUTE, 1)
}
pub fn set_volume(volume: u8) {
    send(VOLUME, volume as usize);
}

// The panel receives only the aggregate state, never individual key codes.
static KEYCAP: OnceLock<async_channel::Sender<bool>> = OnceLock::new();

pub fn keycap_events(window: &gpui::Window) -> Option<async_channel::Receiver<bool>> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let hwnd = handle.hwnd.get() as HWND;
    let (tx, rx) = async_channel::bounded(1);
    KEYCAP.set(tx).ok()?;
    // GPUI creates and destroys this single window on its UI thread.
    if unsafe { SetWindowSubclass(hwnd, Some(panel_messages), 1, 0) } == 0 {
        return None;
    }
    send(PANEL_READY, hwnd as usize);
    Some(rx)
}

unsafe extern "system" fn panel_messages(
    hwnd: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    if message == KEYCAP_STATE {
        if let Some(sender) = KEYCAP.get() {
            // A release must replace any press still waiting for a UI frame.
            let _ = sender.force_send(w != 0);
        }
        return 0;
    }
    if message == WM_NCDESTROY {
        unsafe { RemoveWindowSubclass(hwnd, Some(panel_messages), id) };
        if let Some(sender) = KEYCAP.get() {
            sender.close();
        }
    }
    unsafe { DefSubclassProc(hwnd, message, w, l) }
}

pub fn report(message: &str) {
    let message: Vec<_> = message.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(null_mut(), message.as_ptr(), TITLE, MB_OK | MB_ICONERROR);
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Repost synchronous shell callbacks so the loop owns all mutable state.
    unsafe {
        match msg {
            NOTIFY => {
                PostMessageW(hwnd, TRAY_CLICK, w, l);
            }
            WM_CLOSE => {
                PostMessageW(hwnd, EXIT, 0, 0);
            }
            n if n == TASKBAR_CREATED.load(Relaxed) => {
                PostMessageW(hwnd, RESTORE_ICON, 0, 0);
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
    }
    0
}

fn listen(hwnd: HWND, active: bool) -> Result<()> {
    let keyboard = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: if active {
            RIDEV_INPUTSINK | RIDEV_DEVNOTIFY
        } else {
            RIDEV_REMOVE
        },
        hwndTarget: if active { hwnd } else { null_mut() },
    };
    if unsafe { RegisterRawInputDevices(&keyboard, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
        return Err(io::Error::last_os_error()).context("키 입력 감지 설정 실패");
    }
    Ok(())
}

fn keyboard_input(handle: LPARAM) -> Option<(usize, RAWKEYBOARD)> {
    let mut raw = RAWINPUT::default();
    let mut len = size_of::<RAWINPUT>() as u32;
    unsafe {
        let read = GetRawInputData(
            handle as HRAWINPUT,
            RID_INPUT,
            (&mut raw as *mut RAWINPUT).cast(),
            &mut len,
            size_of::<RAWINPUTHEADER>() as u32,
        );
        if read == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
            return None;
        }
        Some((raw.header.hDevice as usize, raw.data.keyboard))
    }
}

fn icon(hwnd: HWND, action: u32, status: &str) -> bool {
    let mut info = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: NOTIFY,
        hIcon: unsafe { LoadIconW(GetModuleHandleW(null()), 1 as PCWSTR) },
        ..Default::default()
    };
    for (slot, c) in info
        .szTip
        .iter_mut()
        .zip(format!("FakeTypingSound · {status}").encode_utf16())
    {
        *slot = c;
    }
    unsafe { Shell_NotifyIconW(action, &info) != 0 }
}

fn menu(hwnd: HWND) -> i32 {
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, 1, w!("설정 열기"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, 2, w!("FakeTypingSound 종료"));
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        choice
    }
}

fn panel_window(child: &Child) -> HWND {
    let mut hwnd = null_mut();
    unsafe {
        loop {
            hwnd = FindWindowExW(null_mut(), hwnd, null(), TITLE);
            if hwnd.is_null() {
                return hwnd;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if child.id() == pid {
                return hwnd;
            }
        }
    }
}

struct Resident {
    hwnd: HWND,
    panel: Option<Child>,
    panel_hwnd: HWND,
    player: Option<Player>,
    held: HeldKeys,
    timing: Timing,
    bank: Option<Arc<Bank>>,
    volume: u8,
    listening: bool,
    retry: Option<Instant>,
    status: &'static str,
}

impl Resident {
    fn open(&mut self) -> Result<()> {
        if let Some(child) = &mut self.panel
            && child.try_wait()?.is_none()
        {
            let hwnd = panel_window(child);
            if !hwnd.is_null() {
                unsafe {
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    }
                    SetForegroundWindow(hwnd);
                }
            }
            return Ok(());
        }
        self.panel_hwnd = null_mut();
        self.panel = Some(Command::new(env::current_exe()?).arg("--panel").spawn()?);
        Ok(())
    }

    fn status(&mut self, text: &'static str) {
        self.status = text;
        icon(self.hwnd, NIM_MODIFY, text);
    }

    fn mute(&mut self) -> Result<()> {
        if self.held.any() {
            self.held = HeldKeys::default();
            self.sync_keycap();
        }
        self.timing.clear();
        self.player = None;
        self.retry = None;
        if self.listening {
            listen(self.hwnd, false)?;
            self.listening = false;
        }
        Ok(())
    }

    fn load(&mut self) -> Result<()> {
        self.mute()?;
        self.bank = storage::read_bank()?.map(Arc::new);
        let prefs = Preferences::load()?;
        self.volume = prefs.volume;
        if self.bank.is_none() {
            self.status("녹음 필요");
        } else if !prefs.enabled {
            self.status("재생 꺼짐");
        } else {
            listen(self.hwnd, true)?;
            self.listening = true;
            self.prepare();
        }
        Ok(())
    }

    fn prepare(&mut self) {
        if let Some(bank) = &self.bank {
            match Player::open(bank.clone(), self.volume) {
                Ok(player) => {
                    self.player = Some(player);
                    self.retry = None;
                    self.show_volume_status();
                }
                Err(_) => self.output_failed(),
            }
        }
    }

    fn output_failed(&mut self) {
        self.player = None;
        self.retry = Some(Instant::now() + Duration::from_secs(2));
        self.status("출력 장치 확인 필요");
    }

    fn show_volume_status(&mut self) {
        self.status(if self.volume == 0 {
            "음소거"
        } else {
            "재생 켜짐"
        });
    }

    fn sync_keycap(&self) {
        // Keep the state current even if the window is minimized on release.
        if !self.panel_hwnd.is_null() {
            unsafe { PostMessageW(self.panel_hwnd, KEYCAP_STATE, self.held.any() as usize, 0) };
        }
    }

    fn play_due_strike(&mut self) {
        if !self.listening || self.volume == 0 || self.retry.is_some_and(|t| t > Instant::now()) {
            return;
        }
        if self.player.as_ref().is_none_or(Player::failed) {
            self.player = None;
            self.prepare();
        }
        if let Some(player) = &mut self.player {
            if player.strike().is_err() {
                self.output_failed();
            } else {
                unsafe {
                    SetTimer(self.hwnd, IDLE, 550, None);
                }
            }
        }
    }

    fn run(&mut self) -> Result<()> {
        loop {
            let handle = self
                .panel
                .as_ref()
                .map(|p| p.as_raw_handle())
                .unwrap_or(null_mut());
            let count = u32::from(!handle.is_null());
            let event = unsafe {
                MsgWaitForMultipleObjectsEx(
                    count,
                    &handle,
                    self.timing.wait_ms(Instant::now()).unwrap_or(INFINITE),
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if event == WAIT_FAILED {
                return Err(io::Error::last_os_error().into());
            }
            if count == 1 && event == WAIT_OBJECT_0 {
                self.panel = None;
                self.panel_hwnd = null_mut();
                // Restore a suspended bank without resetting live held keys on normal close.
                if !self.listening
                    && let Err(e) = self.load()
                {
                    self.status("설정 확인 필요");
                    report(&e.to_string());
                }
            }
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                match msg.message {
                    WM_INPUT => {
                        if self.listening
                            && let Some((device, key)) = keyboard_input(msg.lParam)
                        {
                            let was_held = self.held.any();
                            if self.held.update(device, key) && self.volume != 0 {
                                self.timing.push(Instant::now());
                            }
                            if was_held != self.held.any() {
                                self.sync_keycap();
                            }
                        }
                        unsafe {
                            DefWindowProcW(msg.hwnd, msg.message, msg.wParam, msg.lParam);
                        }
                    }
                    WM_INPUT_DEVICE_CHANGE if msg.wParam == GIDC_REMOVAL as usize => {
                        if self.held.any() {
                            self.held.disconnect(msg.lParam as usize);
                            if !self.held.any() {
                                self.sync_keycap();
                            }
                        }
                    }
                    TRAY_CLICK => match msg.lParam as u32 {
                        WM_LBUTTONUP => self.open()?,
                        WM_RBUTTONUP => match menu(self.hwnd) {
                            1 => self.open()?,
                            2 => return Ok(()),
                            _ => {}
                        },
                        _ => {}
                    },
                    RESTORE_ICON => {
                        icon(self.hwnd, NIM_ADD, self.status);
                    }
                    PANEL_READY => {
                        let hwnd = msg.wParam as HWND;
                        let mut pid = 0;
                        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
                        if self.panel.as_ref().is_some_and(|child| child.id() == pid) {
                            self.panel_hwnd = hwnd;
                            if self.held.any() {
                                self.sync_keycap();
                            }
                        }
                    }
                    OPEN => self.open()?,
                    EXIT | WM_QUIT => return Ok(()),
                    MUTE => {
                        if self.panel.is_some() {
                            self.mute()?;
                            self.status(if msg.wParam == 1 {
                                "입력 미리 듣기 중"
                            } else {
                                "녹음 중"
                            });
                        }
                    }
                    RELOAD => {
                        if let Err(e) = self.load() {
                            self.status("설정 확인 필요");
                            report(&e.to_string());
                        }
                    }
                    VOLUME => {
                        let muted = self.volume == 0;
                        self.volume = msg.wParam.min(100) as u8;
                        if muted != (self.volume == 0) {
                            self.timing.clear();
                        }
                        if let Some(p) = &self.player {
                            p.set_volume(self.volume);
                            if muted != (self.volume == 0) {
                                self.show_volume_status();
                            }
                        }
                    }
                    WM_TIMER if msg.wParam == IDLE => {
                        unsafe {
                            KillTimer(self.hwnd, IDLE);
                        }
                        if let Some(p) = &mut self.player {
                            p.pause();
                        }
                    }
                    _ => unsafe {
                        DispatchMessageW(&msg);
                    },
                }
            }
            // Apply pending mute/reload messages before playing a due strike.
            if self.timing.pop_due(Instant::now()) {
                self.play_due_strike();
            }
        }
    }
}

impl Drop for Resident {
    fn drop(&mut self) {
        let _ = self.mute();
        if let Some(child) = &mut self.panel {
            // The panel holds only unsaved temporary data and is owned by this process.
            let hwnd = panel_window(child);
            if !hwnd.is_null() {
                unsafe {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    WaitForSingleObject(child.as_raw_handle(), 1500);
                }
            }
            if let Ok(None) = child.try_wait() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        icon(self.hwnd, NIM_DELETE, "");
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

pub fn run(background: bool) -> Result<()> {
    let hwnd = unsafe {
        let mutex = CreateMutexW(null(), 0, w!("Local\\FakeTypingSound.Resident.1"));
        ensure!(!mutex.is_null(), "프로그램 실행 상태를 확인할 수 없습니다.");
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            if !background {
                send(OPEN, 0);
            }
            return Ok(());
        }
        // Keep the mutex for the process lifetime.
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            hInstance: instance,
            lpszClassName: CLASS,
            lpfnWndProc: Some(window_proc),
            ..Default::default()
        };
        ensure!(
            RegisterClassW(&class) != 0,
            "트레이 창을 등록할 수 없습니다."
        );
        CreateWindowExW(
            0,
            CLASS,
            null(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    };
    ensure!(!hwnd.is_null(), "트레이 창을 만들 수 없습니다.");
    let mut app = Resident {
        hwnd,
        panel: None,
        panel_hwnd: null_mut(),
        player: None,
        held: HeldKeys::default(),
        timing: Timing::new(),
        bank: None,
        volume: 0,
        listening: false,
        retry: None,
        status: "준비 중",
    };
    ensure!(
        icon(hwnd, NIM_ADD, app.status),
        "작업 표시줄에 아이콘을 추가하지 못했습니다."
    );
    let ready = app
        .load()
        .inspect_err(|_| {
            app.status("설정 확인 필요");
        })
        .is_ok();
    if !background || !ready || app.bank.is_none() {
        app.open()?;
    }
    app.run()
}
