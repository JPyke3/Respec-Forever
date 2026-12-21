use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

enum Stage {
    Recording,
    Stopping,
    Accelerated,
    Transcribing,
}

pub(crate) struct Talk {
    dir: tempfile::TempDir,
    model: PathBuf,
    recognizer: PathBuf,
    child: Child,
    stage: Stage,
    deadline: Instant,
}

fn local(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

impl Talk {
    pub(crate) fn start() -> Result<Self, &'static str> {
        Self::record(
            Path::new("pw-record"),
            crate::speech::recognizer(),
            crate::speech::model()?,
        )
    }

    fn record(recorder: &Path, recognizer: PathBuf, model: PathBuf) -> Result<Self, &'static str> {
        let dir = tempfile::tempdir().map_err(|_| "Cannot create a private recording.")?;
        let child = local(recorder)
            .args(["--rate=16000", "--channels=1", "--format=s16"])
            .arg(dir.path().join("speech.wav"))
            .spawn()
            .map_err(|_| "Hold to Talk needs pw-record.")?;
        Ok(Self {
            dir,
            model,
            recognizer,
            child,
            stage: Stage::Recording,
            deadline: Instant::now() + Duration::from_secs(30),
        })
    }

    pub(crate) fn recording(&self) -> bool {
        matches!(self.stage, Stage::Recording)
    }

    pub(crate) fn release(&mut self) {
        if self.recording() {
            // PipeWire closes the WAV header on SIGINT.
            unsafe {
                libc::kill(self.child.id() as libc::pid_t, libc::SIGINT);
            }
            self.stage = Stage::Stopping;
            self.deadline = Instant::now() + Duration::from_secs(3);
        }
    }

    fn transcribe(&self, program: &Path) -> std::io::Result<Child> {
        let path = self.dir.path();
        let bytes = path.join("speech.wav").metadata()?.len();
        // PipeWire writes 32 kB/s. Whisper consumes 50 context frames per second.
        // Leave two seconds of padding and keep the full window for long clips.
        let context = (bytes.div_ceil(640) + 100).clamp(384, 1500);
        let mut command = local(program);
        if self
            .model
            .file_name()
            .is_some_and(|name| name == super::MODEL)
        {
            command.args(["--prompt", "World of Warcraft. Raid, party, group, summon, invite, healer, mana, tank, dungeon, quest, pull, loot, guild, boss, Stormwind, Orgrimmar, Azeroth."]);
        }
        command
            .current_dir(path)
            .arg("-m")
            .arg(&self.model)
            .args(["-ac", &context.to_string(), "-bs", "3", "-nf", "-t", "4"])
            .args([
                "-l",
                "auto",
                "-f",
                "speech.wav",
                "-nt",
                "-otxt",
                "-of",
                "draft",
            ])
            .spawn()
    }

    fn cpu(&mut self) -> Result<Option<String>, &'static str> {
        let _ = std::fs::remove_file(self.dir.path().join("draft.txt"));
        self.child = self
            .transcribe(&self.recognizer)
            .map_err(|_| "Hold to Talk needs whisper-cli.")?;
        self.stage = Stage::Transcribing;
        self.deadline = Instant::now() + Duration::from_secs(60);
        Ok(None)
    }

    pub(crate) fn poll(&mut self) -> Result<Option<String>, &'static str> {
        if Instant::now() >= self.deadline {
            if matches!(self.stage, Stage::Accelerated) {
                let _ = self.child.kill();
                let _ = self.child.wait();
                crate::speech::npu_failed();
                return self.cpu();
            }
            return Err("Hold to Talk timed out.");
        }
        let Some(exit) = self
            .child
            .try_wait()
            .map_err(|_| "Could not read the recording.")?
        else {
            return Ok(None);
        };
        match self.stage {
            Stage::Recording => Err("The microphone is unavailable."),
            Stage::Stopping => {
                let path = self.dir.path();
                let bytes = path.join("speech.wav").metadata().map_or(0, |m| m.len());
                if bytes < 6400 {
                    return Err("No audio recorded.");
                }
                if let Some(program) = crate::speech::npu() {
                    if let Ok(child) = self.transcribe(&program) {
                        self.child = child;
                        self.stage = Stage::Accelerated;
                        self.deadline = Instant::now() + Duration::from_secs(8);
                        return Ok(None);
                    }
                    crate::speech::npu_failed();
                }
                self.cpu()
            }
            Stage::Accelerated if !exit.success() => {
                crate::speech::npu_failed();
                self.cpu()
            }
            Stage::Accelerated | Stage::Transcribing if exit.success() => {
                let words = std::fs::read_to_string(self.dir.path().join("draft.txt"))
                    .map_err(|_| "Could not read the transcript.")?;
                let text = words.split_whitespace().collect::<Vec<_>>().join(" ");
                if !text.chars().any(char::is_alphanumeric) {
                    return Err("No speech detected.");
                }
                Ok(Some(text))
            }
            Stage::Accelerated | Stage::Transcribing => Err("Check the local Whisper model."),
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn failed_accelerator_retries_the_same_clip_on_cpu() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("speech.wav"), b"recorded").unwrap();
        fs::write(dir.path().join("draft.txt"), "partial").unwrap();
        let recognizer = dir.path().join("cpu");
        fs::write(
            &recognizer,
            "#!/bin/sh\ntest ! -e draft.txt && cat speech.wav > draft.txt",
        )
        .unwrap();
        fs::set_permissions(&recognizer, fs::Permissions::from_mode(0o700)).unwrap();
        let mut talk = Talk {
            dir,
            model: "model.bin".into(),
            recognizer,
            child: Command::new("false").spawn().unwrap(),
            stage: Stage::Accelerated,
            deadline: Instant::now() + Duration::from_secs(3),
        };
        talk.child.wait().unwrap();
        assert_eq!(talk.poll().unwrap(), None);
        talk.child.wait().unwrap();
        assert_eq!(talk.poll().unwrap().as_deref(), Some("recorded"));
    }

    #[test]
    fn synthetic_speech_stays_local_and_is_removed_on_release_or_cancel() {
        let temp = tempfile::tempdir().unwrap();
        let helper = |name: &str, script: &str| {
            let path = temp.path().join(name);
            fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path
        };
        let mic = helper(
            "recorder",
            "trap 'exit 0' INT\ntruncate -s 32000 \"$4\"\nwhile :; do sleep .02; done",
        );
        let decoder = helper(
            "decoder",
            "test -f speech.wav && printf ' Meet\\nat the inn ' > draft.txt",
        );
        for cancel in [true, false] {
            let mut talk = Talk::record(&mic, decoder.clone(), "test.bin".into()).unwrap();
            let path = talk.dir.path().to_owned();
            let until = Instant::now() + Duration::from_secs(3);
            while !path.join("speech.wav").exists() {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
            if !cancel {
                talk.release();
                loop {
                    assert!(Instant::now() < until);
                    if let Some(words) = talk.poll().unwrap() {
                        assert_eq!(words, "Meet at the inn");
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            drop(talk);
            assert!(!path.exists());
        }
    }
}
