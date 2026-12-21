mod commands;
mod talk;
pub(crate) use talk::Talk;

use std::fs;
use std::io::{self, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

struct Artifact {
    name: &'static str,
    size: u64,
    sha256: &'static str,
}

const ENGLISH: Artifact = Artifact {
    name: "ggml-base.en-q5_1.bin",
    size: 59_721_011,
    sha256: "4baf70dd0d7c4247ba2b81fafd9c01005ac77c2f9ef064e00dcf195d0e2fdd2f",
};

const MULTILINGUAL: Artifact = Artifact {
    name: "ggml-base-q5_1.bin",
    size: 59_707_625,
    sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Language {
    English,
    Spanish,
    French,
    German,
    Italian,
    Portuguese,
    Russian,
    Korean,
    Chinese,
}

impl Language {
    pub(crate) const ALL: [Self; 9] = [
        Self::English,
        Self::Spanish,
        Self::French,
        Self::German,
        Self::Italian,
        Self::Portuguese,
        Self::Russian,
        Self::Korean,
        Self::Chinese,
    ];

    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::English => ("en", "English"),
            Self::Spanish => ("es", "Español"),
            Self::French => ("fr", "Français"),
            Self::German => ("de", "Deutsch"),
            Self::Italian => ("it", "Italiano"),
            Self::Portuguese => ("pt", "Português"),
            Self::Russian => ("ru", "Русский"),
            Self::Korean => ("ko", "한국어"),
            Self::Chinese => ("zh", "中文"),
        }
    }

    pub(crate) fn code(self) -> &'static str {
        self.names().0
    }

    pub(crate) fn label(self) -> &'static str {
        self.names().1
    }

    fn artifact(self) -> &'static Artifact {
        match self {
            Self::English => &ENGLISH,
            _ => &MULTILINGUAL,
        }
    }

    fn installed(self, dir: &Path) -> Option<PathBuf> {
        let artifact = self.artifact();
        let path = dir.join(artifact.name);
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.len() == artifact.size)
            .then_some(path)
    }
}

struct Settings {
    selected: Option<Language>,
    enabled: bool,
}

struct Recognition {
    model: PathBuf,
    language: Option<Language>,
}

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

impl Settings {
    fn read(dir: &Path) -> Self {
        let saved = fs::read_to_string(dir.join("settings")).unwrap_or_default();
        let mut fields = saved.split_whitespace();
        let enabled = match fields.next() {
            Some("on") => true,
            Some("off") => false,
            _ => !dir.join("disabled").exists(),
        };
        let selected = fields.next().and_then(|code| {
            Language::ALL
                .into_iter()
                .find(|language| language.code() == code)
        });
        Self { selected, enabled }
    }

    fn language(&self) -> Language {
        self.selected.unwrap_or(Language::English)
    }

    fn status_for(&self, dir: &Path, language: Language, custom: bool) -> Status {
        if custom {
            Status::Custom
        } else if language.installed(dir).is_none() {
            Status::Missing
        } else if self.enabled {
            Status::Ready
        } else {
            Status::Disabled
        }
    }

    fn update(dir: &Path, change: impl FnOnce(&mut Self)) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("settings.lock"))?;
        lock.lock()?;
        let mut settings = Self::read(dir);
        change(&mut settings);
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        let enabled = if settings.enabled { "on" } else { "off" };
        let code = settings.selected.map_or("", Language::code);
        writeln!(temp, "{enabled} {code}")?;
        temp.as_file().sync_all()?;
        temp.persist(dir.join("settings"))?;
        Ok(())
    }
}

pub(crate) fn language() -> Language {
    Settings::read(&directory()).language()
}

pub(crate) fn status_for(language: Language) -> Status {
    let dir = directory();
    Settings::read(&dir).status_for(&dir, language, custom().is_some())
}

pub(crate) fn status() -> Status {
    let dir = directory();
    let settings = Settings::read(&dir);
    settings.status_for(&dir, settings.language(), custom().is_some())
}

pub(crate) fn model() -> Result<PathBuf, &'static str> {
    recognition().map(|recognition| recognition.model)
}

fn recognition() -> Result<Recognition, &'static str> {
    resolve(&directory(), custom())
}

fn resolve(dir: &Path, custom: Option<PathBuf>) -> Result<Recognition, &'static str> {
    let settings = Settings::read(dir);
    if let Some(model) = custom {
        return Ok(Recognition {
            model,
            language: settings.selected,
        });
    }
    let language = settings.language();
    let model = language
        .installed(dir)
        .filter(|_| settings.enabled)
        .ok_or("Enable Respec Voice in launcher Add-ons.")?;
    Ok(Recognition {
        model,
        language: Some(language),
    })
}

pub(crate) fn select(language: Language) -> Result<(), String> {
    select_in(&directory(), language, custom().is_some())
}

fn select_in(dir: &Path, language: Language, custom: bool) -> Result<(), String> {
    if !custom && language.installed(dir).is_none() {
        return Err("Download the speech model in launcher Add-ons.".into());
    }
    Settings::update(dir, |settings| settings.selected = Some(language))
        .map_err(|e| format!("Cannot save speech settings. {e}"))
}

pub(crate) fn set_enabled(enabled: bool) -> Result<(), String> {
    Settings::update(&directory(), |settings| settings.enabled = enabled)
        .map_err(|e| format!("Cannot save speech settings. {e}"))
}

pub(crate) fn download(language: Language) -> Result<(), String> {
    let artifact = language.artifact();
    let url = format!(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{}",
        artifact.name
    );
    install(&directory(), language, |file| {
        crate::dependencies::transfer(
            &url,
            file,
            artifact.size,
            Some(Duration::from_secs(300)),
            &AtomicBool::new(false),
        )
    })
    .map_err(|e| format!("Cannot install Whisper. {e}"))
}

fn install(
    dir: &Path,
    language: Language,
    fetch: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let artifact = language.artifact();
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    fetch(temp.as_file_mut())?;
    temp.rewind()?;
    let mut hash = Sha256::new();
    if io::copy(&mut temp, &mut hash)? != artifact.size
        || hex::encode(hash.finalize()) != artifact.sha256
    {
        return Err(io::Error::other("Model verification failed. Try again."));
    }
    temp.as_file().sync_all()?;
    temp.persist(dir.join(artifact.name))?;
    Settings::update(dir, |settings| {
        settings.selected = Some(language);
        settings.enabled = true;
    })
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
    use std::io::Read;

    fn save_model(dir: &Path, artifact: &Artifact) {
        fs::File::create(dir.join(artifact.name))
            .unwrap()
            .set_len(artifact.size)
            .unwrap();
    }

    #[test]
    fn legacy_english_model_and_disabled_marker_still_work() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let settings = Settings::read(dir);
        assert_eq!(settings.language(), Language::English);
        assert_eq!(
            settings.status_for(dir, Language::English, false),
            Status::Missing
        );
        save_model(dir, &ENGLISH);
        let recognition = resolve(dir, None).unwrap();
        assert_eq!(recognition.model, dir.join("ggml-base.en-q5_1.bin"));
        assert_eq!(recognition.language, Some(Language::English));
        fs::write(dir.join("disabled"), []).unwrap();
        assert!(resolve(dir, None).is_err());
        assert_eq!(
            Settings::read(dir).status_for(dir, Language::English, false),
            Status::Disabled
        );
    }

    #[test]
    fn selecting_an_installed_language_persists_without_enabling_speech() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        save_model(dir, &MULTILINGUAL);
        fs::write(dir.join("disabled"), []).unwrap();
        select_in(dir, Language::French, false).unwrap();
        let settings = Settings::read(dir);
        assert_eq!(settings.language(), Language::French);
        assert_eq!(
            settings.status_for(dir, Language::French, false),
            Status::Disabled
        );
        assert_eq!(
            settings.status_for(dir, Language::Korean, false),
            Status::Disabled
        );
        assert!(resolve(dir, None).is_err());
        Settings::update(dir, |settings| settings.enabled = true).unwrap();
        let recognition = resolve(dir, None).unwrap();
        assert_eq!(recognition.model, dir.join("ggml-base-q5_1.bin"));
        assert_eq!(recognition.language, Some(Language::French));
    }

    #[test]
    fn failed_switch_keeps_the_previous_language_model_and_off_state() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        save_model(dir, &ENGLISH);
        let model = dir.join(ENGLISH.name);
        fs::OpenOptions::new()
            .write(true)
            .open(&model)
            .unwrap()
            .write_all(b"legacy")
            .unwrap();
        select_in(dir, Language::English, false).unwrap();
        Settings::update(dir, |settings| settings.enabled = false).unwrap();
        assert!(select_in(dir, Language::French, false).is_err());
        assert!(install(dir, Language::French, |f| f.write_all(b"bad model")).is_err());
        assert!(install(dir, Language::English, |file| file.set_len(ENGLISH.size)).is_err());
        assert!(
            install(dir, Language::French, |_| Err(
                io::ErrorKind::Interrupted.into()
            ))
            .is_err()
        );
        let settings = Settings::read(dir);
        assert_eq!(settings.language(), Language::English);
        assert_eq!(
            settings.status_for(dir, Language::English, false),
            Status::Disabled
        );
        assert_eq!(
            settings.status_for(dir, Language::French, false),
            Status::Missing
        );
        let mut saved = [0; 6];
        fs::File::open(model)
            .unwrap()
            .read_exact(&mut saved)
            .unwrap();
        assert_eq!(&saved, b"legacy");
    }

    #[test]
    fn custom_model_uses_auto_until_the_player_selects_a_language() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let model = dir.join("custom.bin");
        fs::write(&model, []).unwrap();
        fs::write(dir.join("disabled"), []).unwrap();
        let recognition = resolve(dir, Some(model.clone())).unwrap();
        assert_eq!(recognition.model, model);
        assert_eq!(recognition.language, None);
        select_in(dir, Language::English, true).unwrap();
        let recognition = resolve(dir, Some(model.clone())).unwrap();
        assert_eq!(recognition.model, model);
        assert_eq!(recognition.language, Some(Language::English));
    }
}
