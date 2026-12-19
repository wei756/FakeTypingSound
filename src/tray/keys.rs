use std::collections::HashSet;
use windows_sys::Win32::UI::{
    Input::RAWKEYBOARD,
    WindowsAndMessaging::{RI_KEY_BREAK, RI_KEY_E0, RI_KEY_E1},
};

#[derive(PartialEq, Eq, Hash)]
struct Key {
    device: usize,
    prefix: u32,
    scan: u16,
    fallback: u16,
}

// Only keys currently down are needed. No text conversion or event history.
#[derive(Default)]
pub(super) struct HeldKeys(HashSet<Key>);

impl HeldKeys {
    pub(super) fn any(&self) -> bool {
        !self.0.is_empty()
    }

    // Return true exactly once per down/up cycle, including overlapping keys.
    pub(super) fn update(&mut self, device: usize, raw: RAWKEYBOARD) -> bool {
        if raw.MakeCode == 0xff || raw.VKey == 0xff {
            return false;
        }
        let flags = u32::from(raw.Flags);
        let key = Key {
            device,
            prefix: flags & (RI_KEY_E0 | RI_KEY_E1),
            scan: raw.MakeCode,
            // Some media keys have no scan code.
            fallback: if raw.MakeCode == 0 { raw.VKey } else { 0 },
        };
        if flags & RI_KEY_BREAK != 0 {
            self.0.remove(&key);
            false
        } else {
            self.0.insert(key)
        }
    }

    pub(super) fn disconnect(&mut self, device: usize) {
        self.0.retain(|key| key.device != device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(scan: u16, flags: u32) -> RAWKEYBOARD {
        RAWKEYBOARD {
            MakeCode: scan,
            Flags: flags as u16,
            ..Default::default()
        }
    }

    #[test]
    fn repeat_and_release_are_silent_until_next_down() {
        let mut held = HeldKeys::default();
        assert!(!held.update(1, key(30, RI_KEY_BREAK)));
        assert!(held.update(1, key(30, 0)));
        for _ in 0..1000 {
            assert!(!held.update(1, key(30, 0)));
            assert!(held.any());
        }
        assert!(!held.update(1, key(30, RI_KEY_BREAK)));
        assert!(!held.any());
        assert!(held.update(1, key(30, 0)));
    }

    #[test]
    fn overlapping_keys_release_the_logo_only_on_last_up() {
        let mut held = HeldKeys::default();
        assert!(held.update(1, key(29, 0)));
        assert!(held.update(1, key(29, RI_KEY_E0)));
        assert!(!held.update(1, key(29, RI_KEY_BREAK)));
        assert!(held.any());
        assert!(!held.update(1, key(29, RI_KEY_E0)));
        assert!(held.update(1, key(29, 0)));
        assert!(!held.update(1, key(29, RI_KEY_E0 | RI_KEY_BREAK)));
        assert!(held.any());
        assert!(!held.update(1, key(29, RI_KEY_BREAK)));
        assert!(!held.any());
    }

    #[test]
    fn disconnect_clears_only_the_removed_keyboard() {
        let mut held = HeldKeys::default();
        assert!(held.update(1, key(30, 0)));
        assert!(held.update(2, key(30, 0)));
        held.disconnect(1);
        assert!(held.any());
        assert!(!held.update(2, key(30, 0)));
        held.disconnect(2);
        assert!(!held.any());
    }

    #[test]
    fn missing_scan_codes_use_the_virtual_key_and_skip_overrun() {
        let mut held = HeldKeys::default();
        assert!(!held.update(1, key(0xff, 0)));
        assert!(!held.any());
        for vk in [0xad, 0xae] {
            let raw = RAWKEYBOARD {
                VKey: vk,
                ..key(0, 0)
            };
            assert!(held.update(1, raw));
            assert!(!held.update(1, raw));
        }
    }
}
