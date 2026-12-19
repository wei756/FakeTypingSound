use crate::sound::Bank;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::PathBuf};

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
            volume: 70,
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
    let path = data_dir()?.join("strikes.fts");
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
    replace("strikes.fts", &bank.encode())
        .context("녹음을 저장할 수 없습니다. 폴더 쓰기 권한을 확인해 주세요.")
}
