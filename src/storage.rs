use crate::sound::Bank;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

const BANK_FILE: &str = "strikes.fts";

fn data_dir() -> Result<PathBuf> {
    Ok(env::current_exe()?
        .parent()
        .context("실행 파일 경로 오류")?
        .join("data"))
}

fn replace(name: &str, bytes: &[u8]) -> Result<()> {
    let dir = data_dir()?;
    fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{name}.tmp"));
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, dir.join(name))?;
    Ok(())
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Preferences {
    pub volume: u8,
    pub enabled: bool,
    pub input: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 40,
            enabled: true,
            input: String::new(),
        }
    }
}

impl Preferences {
    pub fn load() -> Result<Self> {
        match fs::read(data_dir()?.join("settings.json")) {
            Ok(bytes) => {
                let mut p: Self = serde_json::from_slice(&bytes)?;
                p.volume = p.volume.min(100);
                Ok(p)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self) -> Result<()> {
        replace("settings.json", &serde_json::to_vec_pretty(self)?)
            .context("설정을 저장할 수 없습니다. 폴더 쓰기 권한을 확인해 주세요.")
    }
}

pub fn read_bank() -> Result<Option<Bank>> {
    let path = data_dir()?.join(BANK_FILE);
    match fs::metadata(&path) {
        Ok(info) => {
            ensure!(info.len() <= 3_000_000, "녹음 파일 크기가 잘못되었습니다.");
            Ok(Some(Bank::decode(&fs::read(path)?)?))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn save_bank(bank: &Bank) -> Result<()> {
    replace(BANK_FILE, &bank.encode())
        .context("녹음을 저장할 수 없습니다. 폴더 쓰기 권한을 확인해 주세요.")
}

pub fn delete_bank() -> Result<()> {
    delete_bank_in(&data_dir()?)
        .context("녹음을 삭제하지 못했습니다. 파일 사용 여부와 폴더 권한을 확인해 주세요.")
}

fn delete_bank_in(dir: &Path) -> io::Result<()> {
    // Remove any interrupted write first. If that fails, keep the saved bank.
    for file in [dir.join(format!("{BANK_FILE}.tmp")), dir.join(BANK_FILE)] {
        match fs::remove_file(file) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_defaults_to_forty_and_respects_saved_volume() {
        assert_eq!(Preferences::default().volume, 40);
        let missing: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.volume, 40);
        for volume in [0, 70, 100] {
            let saved: Preferences =
                serde_json::from_value(serde_json::json!({"volume": volume})).unwrap();
            assert_eq!(saved.volume, volume);
        }
    }

    #[test]
    fn delete_only_the_recording_and_its_partial_write() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let dir = folder.path();
        let bank = Bank {
            rate: 48000,
            clips: vec![vec![0.; 2400]; 5],
        };
        fs::write(dir.join(BANK_FILE), bank.encode())?;
        fs::write(dir.join("strikes.fts.tmp"), b"partial")?;
        fs::write(dir.join("settings.json"), br#"{"volume":46}"#)?;
        fs::write(dir.join("keep.txt"), b"untouched")?;
        delete_bank_in(dir)?;
        assert!(!dir.join(BANK_FILE).exists());
        assert!(!dir.join("strikes.fts.tmp").exists());
        delete_bank_in(dir)?;
        assert_eq!(fs::read(dir.join("settings.json"))?, br#"{"volume":46}"#);
        assert_eq!(fs::read(dir.join("keep.txt"))?, b"untouched");
        Ok(())
    }

    #[test]
    fn blocked_deletion_keeps_the_saved_recording() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = tempfile::tempdir()?;
        let file = folder.path().join(BANK_FILE);
        fs::write(&file, b"old recording")?;
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)?;
        assert!(delete_bank_in(folder.path()).is_err());
        drop(lock);
        assert_eq!(fs::read(file)?, b"old recording");
        Ok(())
    }
}
