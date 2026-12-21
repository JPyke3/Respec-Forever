use super::LogTail;
use crate::platform::{overlay::VoiceCaption, touch};
use crate::speech::Talk;
use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const READY_TIME: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq)]
enum Edge {
    Down(u64),
    Up(u64),
    Open(u64),
    Ready(u64),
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
        "open" => Some(Edge::Open(id)),
        "ready" => Some(Edge::Ready(id)),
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
        let mut edges = std::mem::take(&mut self.deferred);
        let mut discard = false;
        loop {
            let read = self.tail.read();
            if read.restarted || read.status.is_some() {
                self.pending.clear();
                edges.clear();
                edges.push(Edge::Reset);
                discard = true;
            }
            if !discard {
                self.pending.extend_from_slice(&read.chunk);
                if let Some(end) = self.pending.iter().rposition(|b| *b == b'\n') {
                    edges.extend(self.pending[..end].split(|b| *b == b'\n').filter_map(parse));
                    self.pending.drain(..=end);
                }
                if self.pending.len() > 1024 {
                    self.pending.clear();
                }
            }
            if read.chunk.len() < super::READ_BYTES {
                return edges;
            }
        }
    }
}

pub(crate) struct Session {
    stop: Option<mpsc::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}

struct Request<T> {
    id: u64,
    talk: T,
    release: Release,
    caption: Option<(String, Option<VoiceCaption>)>,
}

enum Release {
    Recording,
    Opening(Instant),
    AwaitingReady(Instant),
    Released,
}

struct Requests<T> {
    active: Option<Request<T>>,
    last: Option<u64>,
}

impl<T> Requests<T> {
    fn expire(&mut self, now: Instant) {
        if self.active.as_ref().is_some_and(|request| {
            matches!(request.release, Release::Opening(until) | Release::AwaitingReady(until) if now >= until)
        }) {
            self.active = None;
        }
    }

    fn edge(
        &mut self,
        edge: Edge,
        now: Instant,
        start: impl FnOnce() -> Option<T>,
        release: impl FnOnce(&mut T),
    ) {
        self.expire(now);
        match edge {
            Edge::Down(id) if self.last.is_none_or(|prev| id > prev) => {
                self.last = Some(id);
                self.active = start().map(|talk| Request {
                    id,
                    talk,
                    release: Release::Recording,
                    caption: None,
                });
            }
            Edge::Reset => self.active = None,
            _ => {
                let Some(request) = &mut self.active else {
                    return;
                };
                match (edge, &request.release) {
                    (Edge::Up(id), Release::Recording) if id == request.id => {
                        release(&mut request.talk);
                        request.release = Release::Released;
                    }
                    (Edge::Open(id), Release::Recording) if id == request.id => {
                        release(&mut request.talk);
                        request.release = Release::Opening(now + READY_TIME);
                    }
                    (Edge::Ready(id), Release::AwaitingReady(_)) if id == request.id => {
                        request.release = Release::Released;
                    }
                    (Edge::Cancel(id), _) | (Edge::Ready(id), Release::Opening(_))
                        if id == request.id =>
                    {
                        self.active = None;
                    }
                    _ => {}
                }
            }
        }
    }
}

struct Dictation<'a> {
    audio: Talk,
    keyboard: touch::PostChannel<'a>,
}

impl Request<Dictation<'_>> {
    fn poll(&mut self) -> Result<Option<String>, &'static str> {
        if matches!(
            self.release,
            Release::Opening(_) | Release::AwaitingReady(_)
        ) {
            return Ok(None);
        }
        let result = self.talk.audio.poll()?;
        if let Some(words) = self.talk.audio.preview()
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
        Ok(result.filter(|_| matches!(self.release, Release::Released)))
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
            let game = OnceCell::new();
            let start_recording = || {
                let audio = Talk::start()
                    .inspect_err(|why| eprintln!("Respec Voice: {why}"))
                    .ok()?;
                if game.get().is_none() {
                    let post = touch::bind_selected_game(&flavor, &prefix, &helper)
                        .inspect_err(|why| eprintln!("Respec Voice: {why}"))
                        .ok()?;
                    let _ = game.set(post);
                }
                let keyboard = game
                    .get()?
                    .channel()
                    .inspect_err(|why| eprintln!("Respec Voice: {why}"))
                    .ok()?;
                Some(Dictation { audio, keyboard })
            };
            let mut requests = Requests {
                active: None,
                last: None,
            };
            while matches!(
                end.recv_timeout(Duration::from_millis(35)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                for edge in log.read() {
                    requests.edge(edge, Instant::now(), start_recording, |talk| {
                        talk.audio.release()
                    });
                }
                let now = Instant::now();
                requests.expire(now);
                let Some(request) = &mut requests.active else {
                    continue;
                };
                if let Release::Opening(deadline) = request.release {
                    let started = SystemTime::now();
                    let expires = started + deadline.saturating_duration_since(now);
                    let result = request.talk.keyboard.open_chat_slash(started, expires, || {
                        Instant::now() < deadline
                            && matches!(end.try_recv(), Err(mpsc::TryRecvError::Empty))
                            && log.uninterrupted()
                    });
                    match result {
                        Ok(()) => request.release = Release::AwaitingReady(deadline),
                        Err(error) => {
                            requests.active = None;
                            eprintln!("Respec Voice could not open chat: {error}");
                        }
                    }
                    continue;
                }
                let words = match request.poll() {
                    Ok(None) => continue,
                    Ok(Some(words)) => words,
                    Err(why) => {
                        eprintln!("Respec Voice: {why}");
                        requests.active = None;
                        continue;
                    }
                };
                let started = Instant::now();
                let result = request.talk.keyboard.type_draft(&words, || {
                    started.elapsed() < Duration::from_secs(3)
                        && matches!(end.try_recv(), Err(mpsc::TryRecvError::Empty))
                        && log.uninterrupted()
                });
                requests.active = None;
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
            "wn\r\n[N][Lua] RSV1|12|open\nchat [N][Lua] RSV1|42|down\n[N][Lua] RSV1|12|ready\n[N][Lua] RSV1|12|cancel"
        )
        .unwrap();
        assert!(!events.uninterrupted());
        assert_eq!(
            events.read(),
            [
                Edge::Down(12),
                Edge::Open(12),
                Edge::Ready(12),
                Edge::Cancel(12)
            ]
        );
        assert!(events.read().is_empty());
    }

    #[test]
    fn reads_cancellation_after_a_full_log_chunk_before_posting() {
        let mut log = tempfile::NamedTempFile::new().unwrap();
        let mut events = Events::new(log.path().to_owned());
        writeln!(log, "[N][Lua] RSV1|12|open").unwrap();
        log.write_all(&vec![b'\n'; crate::world::READ_BYTES])
            .unwrap();
        writeln!(log, "[N][Lua] RSV1|12|cancel").unwrap();
        assert_eq!(events.read(), [Edge::Open(12), Edge::Cancel(12)]);
    }

    #[test]
    fn a_replaced_log_discards_deferred_edges_and_replacement_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        let mut events = Events::new(log.path().to_owned());
        writeln!(log, "[N][Lua] RSV1|12|down").unwrap();
        assert!(!events.uninterrupted());
        let mut replacement = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        writeln!(replacement, "[N][Lua] RSV1|13|down\n[N][Lua] RSV1|13|open").unwrap();
        let mut replacement = replacement.persist(log.path()).unwrap();
        assert_eq!(events.read(), [Edge::Reset]);
        writeln!(replacement, "[N][Lua] RSV1|14|down").unwrap();
        assert_eq!(events.read(), [Edge::Down(14)]);
    }

    fn apply(requests: &mut Requests<u32>, now: Instant, edges: impl IntoIterator<Item = Edge>) {
        for edge in edges {
            requests.edge(edge, now, || Some(0), |stops| *stops += 1);
        }
    }

    #[test]
    fn gameplay_requires_a_matching_ready_after_the_slash() {
        let now = Instant::now();
        let mut requests = Requests {
            active: None,
            last: None,
        };
        apply(
            &mut requests,
            now,
            [
                Edge::Down(12),
                Edge::Open(11),
                Edge::Ready(12),
                Edge::Up(11),
                Edge::Cancel(13),
            ],
        );
        let active = requests.active.as_ref().unwrap();
        assert_eq!(active.talk, 0);
        assert!(matches!(active.release, Release::Recording));

        apply(
            &mut requests,
            now,
            [Edge::Open(12), Edge::Open(12), Edge::Up(12)],
        );
        let active = requests.active.as_mut().unwrap();
        let Release::Opening(deadline) = active.release else {
            panic!("expected one slash");
        };
        assert_eq!(active.talk, 1);
        assert_eq!(deadline, now + Duration::from_secs(2));
        active.release = Release::AwaitingReady(deadline);

        apply(
            &mut requests,
            now,
            [
                Edge::Down(11),
                Edge::Ready(11),
                Edge::Open(12),
                Edge::Up(12),
            ],
        );
        assert!(matches!(
            requests.active.as_ref().unwrap().release,
            Release::AwaitingReady(_)
        ));
        apply(
            &mut requests,
            now,
            [Edge::Ready(12), Edge::Ready(12), Edge::Open(12)],
        );
        let active = requests.active.unwrap();
        assert_eq!(active.talk, 1);
        assert!(matches!(active.release, Release::Released));
    }

    #[test]
    fn cancelled_expired_or_premature_gameplay_never_becomes_a_draft() {
        let now = Instant::now();
        for stop in [Edge::Cancel(12), Edge::Reset, Edge::Ready(12)] {
            let mut requests = Requests {
                active: None,
                last: None,
            };
            apply(
                &mut requests,
                now,
                [
                    Edge::Down(12),
                    Edge::Open(12),
                    stop,
                    Edge::Down(12),
                    Edge::Open(12),
                    Edge::Ready(12),
                ],
            );
            assert!(requests.active.is_none());
        }
        for stop in [Edge::Cancel(12), Edge::Reset, Edge::Ready(12)] {
            let mut requests = Requests {
                active: None,
                last: None,
            };
            apply(&mut requests, now, [Edge::Down(12), Edge::Open(12)]);
            requests.active.as_mut().unwrap().release = Release::AwaitingReady(now + READY_TIME);
            let when = if matches!(stop, Edge::Ready(_)) {
                now + READY_TIME
            } else {
                now
            };
            apply(&mut requests, when, [stop, Edge::Ready(12), Edge::Up(12)]);
            assert!(requests.active.is_none());
        }
    }

    #[test]
    fn a_new_hold_supersedes_the_slash_and_can_release_to_focused_chat() {
        let now = Instant::now();
        let mut requests = Requests {
            active: None,
            last: None,
        };
        apply(
            &mut requests,
            now,
            [
                Edge::Down(12),
                Edge::Open(12),
                Edge::Down(13),
                Edge::Ready(12),
                Edge::Open(12),
                Edge::Cancel(12),
                Edge::Up(13),
                Edge::Open(13),
            ],
        );
        let active = requests.active.unwrap();
        assert_eq!(active.id, 13);
        assert_eq!(active.talk, 1);
        assert!(matches!(active.release, Release::Released));
    }
}
