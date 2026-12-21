use super::LogTail;
use crate::platform::{overlay::VoiceCaption, touch};
use crate::speech::Talk;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
enum Edge {
    Down(u64),
    Up(u64),
    Cancel(u64),
    Reset,
}

fn parse(line: &[u8]) -> Option<Edge> {
    let line = std::str::from_utf8(line).ok()?.trim_end();
    let (prefix, body) = line.split_once("[N][Lua] RSV1|")?;
    if !prefix
        .bytes()
        .all(|b| b.is_ascii_digit() || b"/ :.".contains(&b))
    {
        return None;
    }
    let (id, action) = body.split_once('|')?;
    let id = id.parse().ok()?;
    match action {
        "down" => Some(Edge::Down(id)),
        "up" => Some(Edge::Up(id)),
        "cancel" => Some(Edge::Cancel(id)),
        _ => None,
    }
}

struct Events {
    tail: LogTail,
    pending: Vec<u8>,
    deferred: Vec<Edge>,
}

impl Events {
    fn new(path: PathBuf) -> Self {
        let mut tail = LogTail::new(path);
        // Old microphone requests must never start a recording on launch.
        while tail.read().chunk.len() == super::READ_BYTES {}
        Self {
            tail,
            pending: Vec::new(),
            deferred: Vec::new(),
        }
    }

    // A second hold interrupts delivery. Keep its edges for the next poll.
    fn uninterrupted(&mut self) -> bool {
        self.deferred = self.read();
        self.deferred.is_empty()
    }

    fn read(&mut self) -> Vec<Edge> {
        let read = self.tail.read();
        let mut edges = std::mem::take(&mut self.deferred);
        if read.restarted || read.status.is_some() {
            self.pending.clear();
            edges.push(Edge::Reset);
            if read.status.is_some() {
                return edges;
            }
        }
        if read.chunk.is_empty() {
            return edges;
        }
        self.pending.extend_from_slice(&read.chunk);
        if let Some(end) = self.pending.iter().rposition(|b| *b == b'\n') {
            edges.extend(self.pending[..end].split(|b| *b == b'\n').filter_map(parse));
            self.pending.drain(..=end);
        }
        if self.pending.len() > 1024 {
            self.pending.clear();
        }
        edges
    }
}

pub(crate) struct Session {
    stop: Option<mpsc::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

struct Request {
    id: u64,
    talk: Talk,
    caption: Option<(String, Option<VoiceCaption>)>,
}

impl Request {
    fn poll(&mut self) -> Result<Option<String>, &'static str> {
        let result = self.talk.poll()?;
        if let Some(words) = self.talk.preview()
            && self
                .caption
                .as_ref()
                .is_none_or(|(previous, _)| previous != words)
        {
            // Never send provisional words or corrections into a player's edit box.
            let caption = VoiceCaption::show(words)
                .inspect_err(|why| eprintln!("Respec Voice: {why}"))
                .ok();
            self.caption = Some((words.to_owned(), caption));
        }
        Ok(result)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn start(flavor: &Path, prefix: &Path, helper: PathBuf) -> std::io::Result<Session> {
    let flavor = flavor.to_owned();
    let prefix = prefix.to_owned();
    let (stop, end) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("respec-voice".into())
        .spawn(move || {
            let mut log = Events::new(flavor.join("Logs/General.log"));
            let mut active: Option<Request> = None;
            let mut last = None;
            while matches!(
                end.recv_timeout(Duration::from_millis(35)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                for edge in log.read() {
                    match edge {
                        Edge::Down(id) if last.is_none_or(|prev| id > prev) => {
                            last = Some(id);
                            active = Talk::start()
                                .map_err(|why| eprintln!("Respec Voice: {why}"))
                                .ok()
                                .map(|talk| Request {
                                    id,
                                    talk,
                                    caption: None,
                                });
                        }
                        Edge::Up(id) => {
                            if let Some(request) = &mut active
                                && request.id == id
                            {
                                request.talk.release();
                            }
                        }
                        Edge::Cancel(id)
                            if active.as_ref().is_some_and(|request| request.id == id) =>
                        {
                            active = None
                        }
                        Edge::Reset => active = None,
                        _ => {}
                    }
                }
                let Some(request) = &mut active else {
                    continue;
                };
                let words = match request.poll() {
                    Ok(None) => continue,
                    Ok(Some(words)) => words,
                    Err(why) => {
                        eprintln!("Respec Voice: {why}");
                        active = None;
                        continue;
                    }
                };
                active = None;
                let started = Instant::now();
                let result =
                    touch::bind_selected_game(&flavor, &prefix, &helper).and_then(|post| {
                        post.type_draft(&words, || {
                            started.elapsed() < Duration::from_secs(3)
                                && matches!(end.try_recv(), Err(mpsc::TryRecvError::Empty))
                                && log.uninterrupted()
                        })
                    });
                if let Err(error) = result {
                    eprintln!("Respec Voice could not enter the draft: {error}");
                }
            }
        })?;
    Ok(Session {
        stop: Some(stop),
        worker: Some(worker),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn follows_only_new_complete_voice_edges() {
        let mut log = tempfile::NamedTempFile::new().unwrap();
        writeln!(log, "[N][Lua] RSV1|11|down").unwrap();
        let mut events = Events::new(log.path().to_owned());
        assert!(events.read().is_empty());
        write!(log, "12/21 00:00:01.008  [N][Lua] RSV1|12|do").unwrap();
        assert!(events.read().is_empty());
        writeln!(
            log,
            "wn\r\n[N][Lua] RSV1|12|up\nchat [N][Lua] RSV1|42|down\n[N][Lua] RSV1|12|cancel"
        )
        .unwrap();
        assert!(!events.uninterrupted());
        assert_eq!(
            events.read(),
            [Edge::Down(12), Edge::Up(12), Edge::Cancel(12)]
        );
        assert!(events.read().is_empty());
    }
}
