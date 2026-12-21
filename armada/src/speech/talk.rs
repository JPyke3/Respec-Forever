use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::{Language, Recognition};

pub(crate) struct Talk {
    session: Option<Session>,
}

struct Session {
    files: Files,
    stage: Stage,
    preview: Option<Preview>,
}

struct Preview {
    words: String,
    bytes: usize,
}

struct Files {
    dir: tempfile::TempDir,
    recognition: Recognition,
    recognizer: PathBuf,
}

enum Stage {
    Recording {
        recorder: Child,
        deadline: Instant,
        live: Option<Live>,
    },
    Final(Decode),
}

#[derive(Default)]
struct Live {
    seen: usize,
    pending: Option<Decode>,
}

#[derive(Clone, Copy)]
enum Pass {
    Preview,
    Final,
}

struct Decode {
    child: Child,
    accelerated: bool,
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

fn cancel(mut child: Child) {
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

impl Talk {
    pub(crate) fn start() -> Result<Self, &'static str> {
        Self::record(
            Path::new("pw-record"),
            crate::speech::recognizer(),
            super::recognition()?,
        )
    }

    fn record(
        recorder: &Path,
        recognizer: PathBuf,
        recognition: Recognition,
    ) -> Result<Self, &'static str> {
        let dir = tempfile::tempdir().map_err(|_| "Cannot create a private recording.")?;
        let recorder = local(recorder)
            .args(["--rate=16000", "--channels=1", "--format=s16"])
            .arg(dir.path().join("speech.wav"))
            .spawn()
            .map_err(|_| "Hold to Talk needs pw-record.")?;
        Ok(Self {
            session: Some(Session {
                files: Files {
                    dir,
                    recognition,
                    recognizer,
                },
                stage: Stage::Recording {
                    recorder,
                    deadline: Instant::now() + Duration::from_secs(30),
                    live: Some(Live::default()),
                },
                preview: None,
            }),
        })
    }

    pub(crate) fn recording(&self) -> bool {
        matches!(
            self.session.as_ref().map(|s| &s.stage),
            Some(Stage::Recording { live: Some(_), .. })
        )
    }

    pub(crate) fn preview(&self) -> Option<&str> {
        Some(&self.session.as_ref()?.preview.as_ref()?.words)
    }

    pub(crate) fn release(&mut self) {
        if let Some(Session {
            stage:
                Stage::Recording {
                    recorder,
                    deadline,
                    live,
                },
            ..
        }) = &mut self.session
            && let Some(preview) = live.take()
        {
            // PipeWire closes the WAV header on SIGINT.
            unsafe {
                libc::kill(recorder.id() as libc::pid_t, libc::SIGINT);
            }
            *deadline = Instant::now() + Duration::from_secs(3);
            if let Some(decode) = preview.pending {
                cancel(decode.child);
            }
        }
    }

    pub(crate) fn poll(&mut self) -> Result<Option<String>, &'static str> {
        let Some(session) = &mut self.session else {
            return Ok(None);
        };
        let result = session.poll();
        if !matches!(result, Ok(None)) {
            self.finish();
        }
        result
    }

    fn finish(&mut self) {
        let Some(session) = self.session.take() else {
            return;
        };
        match session.stage {
            Stage::Recording { recorder, live, .. } => {
                cancel(recorder);
                if let Some(decode) = live.and_then(|p| p.pending) {
                    cancel(decode.child);
                }
            }
            Stage::Final(decode) => cancel(decode.child),
        }
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Session {
    fn poll(&mut self) -> Result<Option<String>, &'static str> {
        match &mut self.stage {
            Stage::Recording {
                recorder,
                deadline,
                live,
            } => {
                if Instant::now() >= *deadline {
                    return Err("Hold to Talk timed out.");
                }
                let stopped = recorder
                    .try_wait()
                    .map_err(|_| "Could not read the recording.")?
                    .is_some();
                if let Some(live) = live {
                    if stopped {
                        return Err("The microphone is unavailable.");
                    }
                    live.poll(&self.files, &mut self.preview);
                } else if stopped {
                    let wav = self.files.dir.path().join("speech.wav");
                    let bytes = wav.metadata().map_or(0, |m| m.len());
                    if bytes < 6400 {
                        return Err("No audio recorded.");
                    }
                    // pw-record appends samples and only revises the header on close.
                    if let Some(preview) = &self.preview
                        && preview.bytes as u64 == bytes
                    {
                        return Ok(Some(preview.words.clone()));
                    }
                    self.stage = Stage::Final(self.files.decode(Pass::Final)?);
                }
                Ok(None)
            }
            Stage::Final(decode) => decode.poll(&self.files, Pass::Final),
        }
    }
}

impl Live {
    fn poll(&mut self, files: &Files, preview: &mut Option<Preview>) {
        if let Some(decode) = &mut self.pending {
            match decode.poll(files, Pass::Preview) {
                Ok(None) => return,
                Ok(Some(words)) if !words.starts_with(['[', '(']) => {
                    *preview = Some(Preview {
                        words,
                        bytes: self.seen,
                    });
                }
                _ => (),
            }
            if let Some(decode) = self.pending.take() {
                cancel(decode.child);
            }
        }
        if self.snapshot(files).unwrap_or(false) {
            self.pending = files.decode(Pass::Preview).ok();
        }
    }

    fn snapshot(&mut self, files: &Files) -> io::Result<bool> {
        let mut input = fs::File::open(files.dir.path().join("speech.wav"))?;
        // At 32 kB/s, start at 800 ms and refresh after another half second.
        let bytes = input.metadata()?.len() as usize & !1;
        if bytes < 44 + 25_600 || bytes < self.seen + 16_000 || bytes > 1_048_576 {
            return Ok(false);
        }
        let mut wav = vec![0; bytes];
        input.read_exact(&mut wav)?;
        let Some(start) = pcm_start(&wav) else {
            return Ok(false);
        };
        if bytes - start < 25_600 {
            return Ok(false);
        }
        let previous = self.seen.max(start);
        self.seen = bytes;
        // Require 20 ms above roughly -48 dBFS in the new audio.
        let audible = wav[previous..].chunks(640).any(|frame| {
            let energy: i64 = frame
                .chunks_exact(2)
                .map(|s| i64::from(i16::from_le_bytes([s[0], s[1]])).pow(2))
                .sum();
            energy > 320 * 128 * 128
        });
        if !audible {
            return Ok(false);
        }
        wav[4..8].copy_from_slice(&((bytes - 8) as u32).to_le_bytes());
        wav[start - 4..start].copy_from_slice(&((bytes - start) as u32).to_le_bytes());
        let dir = files.path(Pass::Preview);
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("speech.wav"), wav)?;
        Ok(true)
    }
}

// pw-record leaves the RIFF and data sizes unfinished until it exits.
fn pcm_start(wav: &[u8]) -> Option<usize> {
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut offset = 12;
    let mut pcm = false;
    loop {
        let header = wav.get(offset..offset + 8)?;
        offset += 8;
        if &header[..4] == b"data" {
            return pcm.then_some(offset);
        }
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        if &header[..4] == b"fmt " {
            pcm = size >= 16
                && wav.get(offset..offset + 16)?
                    == b"\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0";
        }
        offset = offset.checked_add(size)?.checked_add(size & 1)?;
    }
}

impl Pass {
    fn configure_decoder(self, command: &mut Command, bytes: u64, accelerated: bool) -> u64 {
        const FULL_CONTEXT: u64 = 0;
        let frames = bytes.div_ceil(640);
        let context = if accelerated && (matches!(self, Self::Final) || frames > 150) {
            FULL_CONTEXT
        } else {
            (frames + 250).next_multiple_of(128).clamp(512, 1500)
        };
        if matches!(self, Self::Preview) || context == FULL_CONTEXT {
            command.args(["-bs", "1", "-bo", "1", "-sns"]);
        } else {
            command.args(["-bs", "3"]);
        }
        context
    }
}

impl Files {
    fn path(&self, pass: Pass) -> PathBuf {
        match pass {
            Pass::Preview => self.dir.path().join("preview"),
            Pass::Final => self.dir.path().to_owned(),
        }
    }

    fn spawn(&self, program: &Path, pass: Pass, accelerated: bool) -> io::Result<Decode> {
        let path = self.path(pass);
        let bytes = path.join("speech.wav").metadata()?.len();
        let _ = fs::remove_file(path.join("draft.txt"));
        let mut command = local(program);
        if accelerated {
            super::configure_accelerator(&mut command);
        }
        let Recognition { model, language } = &self.recognition;
        if *language == Some(Language::English)
            && model
                .file_name()
                .is_some_and(|name| name == super::ENGLISH.name)
        {
            command.args([
                "--prompt",
                "World of Warcraft. Slash dance. Slash invite. Slash follow. Slash reload. \
                 Slash party. Slash whisper. Slash target. Raid, healer, mana, tank, dungeon, \
                 quest, guild, boss, loot, pull, training dummy, Stormwind, Azeroth.",
            ]);
        }
        let context = pass.configure_decoder(&mut command, bytes, accelerated);
        let child = command
            .current_dir(path)
            .arg("-m")
            .arg(model)
            .args(["-ac", &context.to_string(), "-nf", "-t", "4"])
            .args([
                "-l",
                language.map_or("auto", Language::code),
                "-f",
                "speech.wav",
                "-nt",
                "-otxt",
                "-of",
                "draft",
            ])
            .spawn()?;
        let seconds = match (pass, accelerated) {
            (Pass::Preview, true) => 3,
            (Pass::Preview, false) => 5,
            (Pass::Final, true) => 8,
            (Pass::Final, false) => 60,
        };
        Ok(Decode {
            child,
            accelerated,
            deadline: Instant::now() + Duration::from_secs(seconds),
        })
    }

    fn decode(&self, pass: Pass) -> Result<Decode, &'static str> {
        if let Some(program) = crate::speech::npu() {
            if let Ok(decode) = self.spawn(&program, pass, true) {
                return Ok(decode);
            }
            crate::speech::npu_failed();
        }
        self.cpu(pass)
    }

    fn cpu(&self, pass: Pass) -> Result<Decode, &'static str> {
        self.spawn(&self.recognizer, pass, false)
            .map_err(|_| "Hold to Talk needs whisper-cli.")
    }
}

impl Decode {
    fn poll(&mut self, files: &Files, pass: Pass) -> Result<Option<String>, &'static str> {
        let Some(exit) = self
            .child
            .try_wait()
            .map_err(|_| "Could not read the recording.")?
        else {
            if Instant::now() >= self.deadline {
                // A stale preview shouldn't disable the NPU for the final pass.
                if matches!(pass, Pass::Preview) || !self.accelerated {
                    return Err("Hold to Talk timed out.");
                }
                let _ = self.child.kill();
            }
            return Ok(None);
        };
        if !exit.success() {
            if self.accelerated {
                crate::speech::npu_failed();
                *self = files.cpu(pass)?;
                return Ok(None);
            }
            return Err("Check the local Whisper model.");
        }
        let words = fs::read_to_string(files.path(pass).join("draft.txt"))
            .map_err(|_| "Could not read the transcript.")?;
        let text = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.chars().any(char::is_alphanumeric) {
            return Err("No speech detected.");
        }
        let language = files.recognition.language.map_or("auto", Language::code);
        Ok(Some(super::commands::normalize(text, language)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    fn helper(dir: &Path, name: &str, script: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, format!("#!/bin/sh\nset -eu\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    fn until(mut ready: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !ready() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn finish(talk: &mut Talk) -> Result<String, &'static str> {
        let mut result = None;
        until(|| {
            result = talk.poll().transpose();
            result.is_some()
        });
        result.unwrap()
    }

    #[test]
    fn failed_accelerator_retries_the_same_clip_on_cpu() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("speech.wav"), b"recorded").unwrap();
        fs::write(dir.path().join("draft.txt"), "partial").unwrap();
        let recognizer = helper(
            dir.path(),
            "cpu",
            r#"
            case " $* " in *" --prompt "*) exit 1 ;; esac
            case " $* " in *" -l fr "*) ;; *) exit 1 ;; esac
            test ! -e draft.txt
            cat speech.wav > draft.txt
            "#,
        );
        let mut talk = Talk {
            session: Some(Session {
                files: Files {
                    dir,
                    recognition: Recognition {
                        model: super::super::ENGLISH.name.into(),
                        language: Some(Language::French),
                    },
                    recognizer,
                },
                stage: Stage::Final(Decode {
                    child: Command::new("false").spawn().unwrap(),
                    accelerated: true,
                    deadline: Instant::now() + Duration::from_secs(3),
                }),
                preview: None,
            }),
        };
        assert_eq!(finish(&mut talk).unwrap(), "recorded");
    }

    fn recording(temp: &Path, script: &str) -> (Talk, PathBuf) {
        recording_with(
            temp,
            script,
            Recognition {
                model: super::super::ENGLISH.name.into(),
                language: Some(Language::English),
            },
        )
    }

    fn recording_with(temp: &Path, script: &str, recognition: Recognition) -> (Talk, PathBuf) {
        let mic = helper(
            temp,
            "recorder",
            r#"
            trap 'exit 0' INT
            truncate -s 32000 "$4"
            echo $$ > "$4.pid"
            while :; do sleep .02; done
        "#,
        );
        let decoder = helper(temp, "decoder", script);
        let talk = Talk::record(&mic, decoder, recognition).unwrap();
        let path = talk.session.as_ref().unwrap().files.dir.path().to_owned();
        until(|| path.join("speech.wav.pid").exists());
        (talk, path)
    }

    #[test]
    fn synthetic_speech_stays_local_and_is_removed_on_release_or_cancel() {
        for cancel in [true, false] {
            let temp = tempfile::tempdir().unwrap();
            let (mut talk, path) = recording(
                temp.path(),
                "test -f speech.wav && printf ' Meet\\nat the inn ' > draft.txt",
            );
            assert_eq!(talk.poll().unwrap(), None);
            assert_eq!(talk.preview(), None);
            if !cancel {
                talk.release();
                assert_eq!(finish(&mut talk).unwrap(), "Meet at the inn");
            }
            drop(talk);
            assert!(!path.exists());
        }
    }

    fn start_audio(path: &Path, amplitude: i16) {
        let mut file = fs::File::create(path.join("speech.wav")).unwrap();
        // Include a padded chunk and placeholders for both unfinished lengths.
        file.write_all(b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0JUNK\x01\0\0\0x\0data\xff\xff\xff\xff").unwrap();
        file.write_all(&amplitude.to_le_bytes().repeat(12_800))
            .unwrap();
    }

    fn append_audio(path: &Path) {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(path.join("speech.wav"))
            .unwrap();
        file.write_all(&1024_i16.to_le_bytes().repeat(8_000))
            .unwrap();
    }

    fn await_preview(talk: &mut Talk, words: &str) {
        until(|| {
            assert!(talk.recording());
            assert_eq!(talk.poll().unwrap(), None);
            talk.preview() == Some(words)
        });
    }

    fn pid(path: &Path) -> u32 {
        let mut pid = None;
        until(|| {
            pid = fs::read_to_string(path)
                .ok()
                .and_then(|s| s.trim().parse().ok());
            pid.is_some()
        });
        pid.unwrap()
    }

    fn reaped(pid: u32) {
        until(|| !Path::new("/proc").join(pid.to_string()).exists());
    }

    #[test]
    fn previews_grow_before_release_and_only_the_full_decode_finishes_the_talk() {
        let temp = tempfile::tempdir().unwrap();
        let (mut talk, path) = recording(
            temp.path(),
            r#"
            case " $* " in *" -l en "*) ;; *) exit 1 ;; esac
            case " $* " in
              *" --prompt "*" -bs 1 "*" -ac 512 "*)
                bytes=$(wc -c < speech.wav)
                test "$(od -An -tu4 -j4 -N4 speech.wav)" -eq "$((bytes - 8))"
                test "$(od -An -tu4 -j50 -N4 speech.wav)" -eq "$((bytes - 54))"
                echo "$bytes" >> ../runs
                case "$bytes" in
                  25654) echo Meet > draft.txt ;;
                  41654) echo 'Meet at the end' > draft.txt ;;
                  57654) echo $$ > ../pending; exec sleep 60 ;;
                  *) exit 1 ;;
                esac ;;
              *" --prompt "*" -bs 3 "*)
                test "$(od -An -tu4 -j4 -N4 speech.wav)" -eq 0
                test "$(wc -c < speech.wav)" -eq 57654
                echo 'Meet at the inn' > draft.txt ;;
              *) exit 1 ;;
            esac
        "#,
        );
        start_audio(&path, 1024);
        await_preview(&mut talk, "Meet");
        for _ in 0..4 {
            assert_eq!(talk.poll().unwrap(), None);
        }
        append_audio(&path);
        await_preview(&mut talk, "Meet at the end");
        append_audio(&path);
        assert_eq!(talk.poll().unwrap(), None);
        let pending = pid(&path.join("pending"));
        assert_eq!(
            fs::read_to_string(path.join("runs")).unwrap(),
            "25654\n41654\n57654\n"
        );
        talk.release();
        assert!(!talk.recording());
        assert_eq!(talk.preview(), Some("Meet at the end"));
        reaped(pending);
        assert_eq!(finish(&mut talk).unwrap(), "Meet at the inn");
        assert_eq!(talk.preview(), None);
        assert!(!path.exists());
    }

    #[test]
    fn language_selection_during_recording_preserves_both_passes() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let model = dir.join(super::super::MULTILINGUAL.name);
        fs::File::create(&model)
            .unwrap()
            .set_len(super::super::MULTILINGUAL.size)
            .unwrap();
        super::super::select_in(dir, Language::French, false).unwrap();
        let (mut talk, path) = recording_with(
            dir,
            r#"
            case " $* " in *" --prompt "*) exit 1 ;; esac
            case " $* " in *" -m "*"ggml-base-q5_1.bin -ac "*" -l fr "*) ;; *) exit 1 ;; esac
            case " $* " in
              *" -bs 1 "*) echo 'Barre oblique saluer.' > draft.txt ;;
              *" -bs 3 "*) echo 'Barre oblique saluer Luc' > draft.txt ;;
              *) exit 1 ;;
            esac
            "#,
            super::super::resolve(dir, None).unwrap(),
        );
        super::super::select_in(dir, Language::German, false).unwrap();
        start_audio(&path, 1024);
        await_preview(&mut talk, "/saluer");
        append_audio(&path);
        talk.release();
        assert_eq!(finish(&mut talk).unwrap(), "/saluer Luc");
    }

    #[test]
    fn silence_is_skipped_and_cancelling_reaps_both_children() {
        let temp = tempfile::tempdir().unwrap();
        let (mut talk, path) = recording(temp.path(), "echo $$ > ../pending; exec sleep 60");
        let recorder = pid(&path.join("speech.wav.pid"));
        start_audio(&path, 0);
        assert_eq!(talk.poll().unwrap(), None);
        append_audio(&path);
        assert_eq!(talk.poll().unwrap(), None);
        let decoder = pid(&path.join("pending"));
        assert_eq!(
            path.join("preview/speech.wav").metadata().unwrap().len(),
            41_654
        );
        drop(talk);
        reaped(recorder);
        reaped(decoder);
        assert!(!path.exists());
    }

    #[test]
    fn releasing_after_the_complete_preview_does_not_decode_twice() {
        let temp = tempfile::tempdir().unwrap();
        let (mut talk, path) = recording(
            temp.path(),
            "test -d ../preview && echo 'Slash wave.' > draft.txt",
        );
        start_audio(&path, 1024);
        await_preview(&mut talk, "/wave");
        talk.release();
        assert_eq!(finish(&mut talk).unwrap(), "/wave");
        assert!(!path.exists());
    }

    #[test]
    fn failed_final_decode_discards_the_preview() {
        let temp = tempfile::tempdir().unwrap();
        let (mut talk, path) = recording(
            temp.path(),
            r#"
            case " $* " in
              *" -bs 1 "*) echo provisional > draft.txt ;;
              *) exit 1 ;;
            esac
        "#,
        );
        start_audio(&path, 1024);
        await_preview(&mut talk, "provisional");
        append_audio(&path);
        talk.release();
        assert!(finish(&mut talk).is_err());
        assert_eq!(talk.preview(), None);
        assert!(!path.exists());
    }
}
