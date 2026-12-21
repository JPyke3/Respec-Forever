mod talk;
pub(crate) use talk::Talk;

use std::fs;
use std::io::{self, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

const MODEL: &str = "ggml-base.en-q5_1.bin";
const SIZE: u64 = 59_721_011;
const SHA256: &str = "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Missing,
    Disabled,
    Ready,
    Custom,
}

fn directory() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| glib::home_dir().join(".local/share"))
        .join("ds-forever-armada/speech")
}

fn custom() -> Option<PathBuf> {
    std::env::var_os("DSF_WHISPER_MODEL")
        .and_then(|path| fs::canonicalize(path).ok())
        .filter(|path| path.is_file())
}

pub(crate) fn status() -> Status {
    if custom().is_some() {
        Status::Custom
    } else {
        installed(&directory())
    }
}

fn installed(dir: &Path) -> Status {
    if !dir
        .join(MODEL)
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() == SIZE)
    {
        Status::Missing
    } else if dir.join("disabled").exists() {
        Status::Disabled
    } else {
        Status::Ready
    }
}

pub(crate) fn model() -> Result<PathBuf, &'static str> {
    if let Some(path) = custom() {
        return Ok(path);
    }
    let dir = directory();
    if installed(&dir) == Status::Ready {
        Ok(dir.join(MODEL))
    } else {
        Err("Enable Speech typing in launcher Settings.")
    }
}

pub(crate) fn set_enabled(enabled: bool) -> Result<(), String> {
    toggle(&directory(), enabled).map_err(|e| format!("Cannot save speech settings. {e}"))
}

fn toggle(dir: &Path, enabled: bool) -> io::Result<()> {
    let marker = dir.join("disabled");
    if enabled {
        match fs::remove_file(marker) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    } else {
        fs::write(marker, [])
    }
}

pub(crate) fn download() -> Result<(), String> {
    let url = format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{MODEL}");
    install(&directory(), |file| {
        crate::dependencies::transfer(
            &url,
            file,
            SIZE,
            Some(Duration::from_secs(300)),
            &AtomicBool::new(false),
        )
    })
    .map_err(|e| format!("Cannot install Whisper. {e}"))
}

fn install(dir: &Path, fetch: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    fetch(temp.as_file_mut())?;
    temp.rewind()?;
    let mut hash = Sha256::new();
    if io::copy(&mut temp, &mut hash)? != SIZE || hex::encode(hash.finalize()) != SHA256 {
        return Err(io::Error::other("Model verification failed. Try again."));
    }
    temp.persist(dir.join(MODEL))?;
    toggle(dir, true)
}

pub(crate) fn recognizer() -> PathBuf {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("whisper-cli"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| "whisper-cli".into())
}

static NPU_FAILED: AtomicBool = AtomicBool::new(false);

pub(crate) fn npu() -> Option<PathBuf> {
    if NPU_FAILED.load(Ordering::Relaxed) || !Path::new("/dev/fastrpc-cdsp").exists() {
        return None;
    }
    let exe = std::env::current_exe().ok()?.with_file_name("whisper-npu");
    exe.is_file().then_some(exe)
}

fn configure_accelerator(command: &mut std::process::Command) {
    let exe = Path::new(command.get_program());
    // A Thor-only package can run its v73 kernels on the Odin 3. Prefer v79
    // whenever it ships, and leave explicit backend choices alone.
    if std::env::var_os("GGML_HEXAGON_ARCH").is_none()
        && !exe.with_file_name("libggml-htp-v79.so").is_file()
        && exe.with_file_name("libggml-htp-v73.so").is_file()
        && fs::read_to_string("/proc/device-tree/compatible")
            .is_ok_and(|names| names.split('\0').any(|name| name == "ayn,odin3"))
    {
        command.env("GGML_HEXAGON_ARCH", "73");
    }
}

pub(crate) fn npu_failed() {
    NPU_FAILED.store(true, Ordering::Relaxed);
}

pub(crate) fn backend() -> &'static str {
    if npu().is_some() {
        "Auto · NPU / CPU"
    } else {
        "CPU"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn failed_install_never_replaces_a_saved_model_or_enables_it() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        assert_eq!(installed(dir), Status::Missing);
        fs::File::create(dir.join(MODEL))
            .unwrap()
            .set_len(SIZE)
            .unwrap();
        assert_eq!(installed(dir), Status::Ready);
        toggle(dir, false).unwrap();
        assert!(install(dir, |f| f.write_all(b"bad model")).is_err());
        assert!(install(dir, |_| Err(io::ErrorKind::Interrupted.into())).is_err());
        assert_eq!(installed(dir), Status::Disabled);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        toggle(dir, true).unwrap();
        assert_eq!(installed(dir), Status::Ready);
    }
}
