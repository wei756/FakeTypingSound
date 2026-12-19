//! Per-user opt-in startup. Moving the portable folder invalidates the old path.
use anyhow::{Result, ensure};
use std::{env, io, os::windows::ffi::OsStrExt, ptr::null_mut};
use windows_sys::{
    Win32::{Foundation::*, System::Registry::*},
    core::{PCWSTR, w},
};

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APP: PCWSTR = w!("FakeTypingSound");

fn command() -> Result<Vec<u16>> {
    let mut value = vec![b'"' as u16];
    value.extend(env::current_exe()?.as_os_str().encode_wide());
    value.extend("\" --background\0".encode_utf16());
    Ok(value)
}

pub fn enabled() -> Result<bool> {
    let mut data = [0u16; 1024];
    let mut size = size_of_val(&data) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            APP,
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        )
    };
    match result {
        ERROR_SUCCESS => Ok(data[..size as usize / 2] == command()?),
        ERROR_FILE_NOT_FOUND => Ok(false),
        code => Err(io::Error::from_raw_os_error(code as i32).into()),
    }
}

pub fn set(enabled: bool) -> Result<()> {
    let code = if enabled {
        let data = command()?;
        ensure!(
            data.len() <= 260,
            "시작 프로그램에 등록하려면 더 짧은 경로로 옮겨 주세요."
        );
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                KEY,
                APP,
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, APP) }
    };
    if code == ERROR_SUCCESS || (!enabled && code == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_switch_is_outside_quotes() {
        let text = String::from_utf16(&command().unwrap()).unwrap();
        assert!(text.starts_with('"') && text.ends_with(".exe\" --background\0"));
    }
}
