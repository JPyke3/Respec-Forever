use std::io::{self, BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use super::{Checks, Paths};

pub(super) struct Install {
    events: mpsc::Receiver<Event>,
    cancel: Option<mpsc::Sender<()>>,
}

enum Event {
    Progress(&'static str, Option<f32>),
    Finished(Result<(), String>),
}

impl Install {
    pub(super) fn start(paths: Arc<Paths>, steam: &Path) -> io::Result<Self> {
        let steam = steam.to_owned();
        let (sender, events) = mpsc::channel();
        let (cancel, stop) = mpsc::channel();
        thread::Builder::new()
            .name("respec-proton".into())
            .spawn(move || {
                let result = install(&paths, &steam, stop, &sender);
                let _ = sender.send(Event::Finished(result));
            })?;
        Ok(Self {
            events,
            cancel: Some(cancel),
        })
    }

    pub(super) fn cancelling(&self) -> bool {
        self.cancel.is_none()
    }

    pub(super) fn cancel(&mut self) {
        self.cancel.take();
    }

    pub(super) fn poll(&self, checks: &mut Checks) -> Option<Result<(), String>> {
        loop {
            match self.events.try_recv() {
                Ok(Event::Progress(status, progress)) => {
                    if !self.cancelling() {
                        checks.status = status.into();
                        checks.progress = progress;
                    }
                }
                Ok(Event::Finished(result)) => return Some(result),
                Err(mpsc::TryRecvError::Empty) => return None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Some(Err("The Proton installer stopped unexpectedly.".into()));
                }
            }
        }
    }
}

fn install(
    paths: &Paths,
    steam: &Path,
    stop: mpsc::Receiver<()>,
    events: &mpsc::Sender<Event>,
) -> Result<(), String> {
    paths.create_storage()?;
    let _lock = paths.lock_session()?;
    let tools = steam.join("compatibilitytools.d");
    std::fs::create_dir_all(&tools).map_err(|error| error.to_string())?;
    let staging = tempfile::Builder::new()
        .prefix(".respec-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(tools)
        .map_err(|error| error.to_string())?;
    let mut child = Command::new("/usr/bin/python3")
        .args(["-I", "-B", "-u"])
        .arg(paths.assets.join("proton/install.py"))
        .arg(steam)
        .arg(staging.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start the Proton installer: {error}"))?;
    let output = child.stdout.take().unwrap();
    thread::scope(|scope| {
        scope.spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Some(progress) = progress(&line) {
                    let _ = events.send(progress);
                }
            }
        });
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error.to_string());
                }
                Ok(None) => {}
            }
            if let Err(mpsc::RecvTimeoutError::Disconnected) =
                stop.recv_timeout(Duration::from_millis(100))
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Installation cancelled.".into());
            }
        }
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
        if output.status.success() {
            return Ok(());
        }
        let message = String::from_utf8_lossy(&output.stderr);
        Err(if message.trim().is_empty() {
            format!("Proton installer exited with {}.", output.status)
        } else {
            message.trim().to_owned()
        })
    })
}

fn progress(line: &str) -> Option<Event> {
    Some(match line {
        "verify" => Event::Progress("Verifying Armada Proton…", None),
        "extract" => Event::Progress("Unpacking Armada Proton…", None),
        "publish" => Event::Progress("Finishing installation…", None),
        _ => {
            let percent = line.strip_prefix("download ")?.parse::<u8>().ok()?;
            Event::Progress(
                "Downloading Armada Proton…",
                Some(f32::from(percent) / 100.0),
            )
        }
    })
}
