//! The link to an AI agent on the user's computer: off until turned on, it asks the helper there
//! (`tools/agent/procraft_agent.py`) for scripts and answers with what they did. See `docs/agent.md`.
//!
//! One thread does the asking while the link is on. Turning it off, or on again, doesn't wait for
//! that thread, which may be in the middle of a call held for twenty seconds: it only stops being
//! the current one, and a thread that isn't current runs nothing, calls nobody and ends.

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use ureq::http::HeaderValue;

use crate::CanvasSession;

/// The helper's own port, assumed when an address has none.
const DEFAULT_PORT: u16 = 8765;
/// The header the pairing code goes in.
const CODE_HEADER: &str = "X-ProCraft-Code";
/// How long the helper may take to pick up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a call for the next script may take: the helper holds it up to 20 s.
const NEXT_TIMEOUT: Duration = Duration::from_secs(30);
/// Answers carry pictures: give a large one time over Wi-Fi.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// The most read of what the helper sends, in bytes.
const MOST_READ: u64 = 4 << 20;
/// The wait after a first call that failed; it doubles with each one after, up to the longest.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(10);
/// The least time from one call for a script to the next, for a helper that doesn't hold them.
const LEAST_BETWEEN: Duration = Duration::from_millis(250);
/// How often an answer is tried before it's given up.
const ANSWER_TRIES: u32 = 3;
/// The most letters of a script's name that are shown.
const NAME_LETTERS: usize = 60;

const CONNECTING: &str = "Connecting…";
const WAITING: &str = "Connected. Waiting for the agent.";
const WRONG_CODE: &str = "Wrong code";
const TOO_MANY: &str = "Too many wrong codes. It tries again in a moment.";
const UNREACHABLE: &str = "Can't reach the helper";
const BAD_ADDRESS: &str = "That address doesn't look right";
const NO_ARTWORK: &str = "No artwork is open in ProCraft.";

/// How the link stands, for the interface to show.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct AgentLinkStatus {
    /// Turned on.
    pub on: bool,
    /// The helper answered the last call.
    pub connected: bool,
    /// Plain words for how it stands ("Connected", "Wrong code", ...).
    pub words: String,
    /// The name of the last script run, empty for none.
    pub last_script: String,
    /// How many scripts have run since it was turned on.
    pub scripts_run: u32,
}

/// The link. One for the whole app; it works on whichever artwork it was last told is open.
#[derive(Default, uniffi::Object)]
pub struct AgentLink {
    shared: Arc<Shared>,
}

#[uniffi::export]
impl AgentLink {
    #[uniffi::constructor]
    pub fn new() -> Arc<AgentLink> {
        Arc::new(AgentLink::default())
    }

    /// The artwork open now, or none (the gallery).
    pub fn set_session(&self, session: Option<Arc<CanvasSession>>) {
        // the one before is let go of after the lock is
        let _before = std::mem::replace(&mut *self.shared.session.lock(), session);
    }

    /// Turns the link on, to the helper at `address` ("192.168.1.5", port 8765 unless given) with
    /// its pairing `code`. Returns at once.
    pub fn start(&self, address: String, code: String) {
        let turn_on = |words: &str| {
            self.shared.turn(AgentLinkStatus { on: true, words: words.to_owned(), ..AgentLinkStatus::default() })
        };
        let Some(address) = helper_address(&address) else {
            turn_on(BAD_ADDRESS);
            return;
        };
        // a code a header can't carry can't be the helper's
        let Ok(mut code) = HeaderValue::from_str(code.trim()) else {
            turn_on(WRONG_CODE);
            return;
        };
        code.set_sensitive(true);
        let turn = turn_on(CONNECTING);
        let worker = Worker { shared: self.shared.clone(), turn, helper: Helper::new(address, code) };
        let thread = std::thread::Builder::new().name("procraft-agent-link".to_owned());
        if let Err(e) = thread.spawn(move || worker.work()) {
            log::error!("no thread for the agent link: {e}");
            self.shared.turn(AgentLinkStatus::default());
        }
    }

    /// Turns it off. Returns at once.
    pub fn stop(&self) {
        self.shared.turn(AgentLinkStatus::default());
    }

    pub fn status(&self) -> AgentLinkStatus {
        self.shared.state.lock().status.clone()
    }
}

impl Drop for AgentLink {
    fn drop(&mut self) {
        self.stop();
        // the thread may hold what's shared a while yet: not the artwork with it
        self.set_session(None);
    }
}

/// What the link and its thread both hold.
#[derive(Default)]
struct Shared {
    session: Mutex<Option<Arc<CanvasSession>>>,
    state: Mutex<State>,
    /// Told when the link is turned on or off, for a thread waiting to try again.
    turned: Condvar,
    /// Held while a script runs, so one still running when the link is turned off and on again
    /// ends before the next begins.
    running: Mutex<()>,
}

#[derive(Default)]
struct State {
    status: AgentLinkStatus,
    /// Counts the times the link was turned on or off: a thread works only while it's the one it
    /// was started with.
    turn: u64,
}

impl Shared {
    /// Ends the current thread's work and sets `status`; returns the new turn.
    fn turn(&self, status: AgentLinkStatus) -> u64 {
        let mut state = self.state.lock();
        state.turn = state.turn.wrapping_add(1);
        state.status = status;
        self.turned.notify_all();
        state.turn
    }
}

/// Why a call to the helper came to nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failed {
    /// It wouldn't take the code.
    Refused,
    /// It takes no code for a while, after too many wrong ones.
    Slowed,
    /// It isn't there, or doesn't answer as the helper does.
    Unreachable,
}

/// A script the helper handed over.
struct Script {
    id: String,
    name: String,
    text: String,
}

/// The link's thread, for one turn of being on.
struct Worker {
    shared: Arc<Shared>,
    turn: u64,
    helper: Helper,
}

impl Worker {
    fn work(self) {
        let mut wait = FIRST_WAIT;
        // the first call that gets through is answered at once, so the link shows as connected
        let mut first = true;
        while self.is_current() {
            let asked = Instant::now();
            let artwork = self.shared.session.lock().is_some();
            match self.helper.next(artwork, first) {
                Ok(script) => {
                    wait = FIRST_WAIT;
                    first = false;
                    match script {
                        Some(script) => self.run(&script),
                        None => self.say(true, WAITING),
                    }
                    self.pause(LEAST_BETWEEN.saturating_sub(asked.elapsed()));
                }
                Err(Failed::Refused) => {
                    self.say(false, WRONG_CODE);
                    self.pause(LONGEST_WAIT);
                }
                Err(Failed::Slowed) => {
                    self.say(false, TOO_MANY);
                    self.pause(LONGEST_WAIT);
                }
                Err(Failed::Unreachable) => {
                    first = true;
                    self.say(false, UNREACHABLE);
                    self.pause(wait);
                    wait = (wait * 2).min(LONGEST_WAIT);
                }
            }
        }
    }

    /// Runs `script` on the open artwork and answers with what it gave; nothing if the link has
    /// been turned off since the script was asked for.
    fn run(&self, script: &Script) {
        let session = self.shared.session.lock().clone();
        let answer = match session {
            Some(session) => {
                let _running = self.shared.running.lock();
                if !self.begin(&script.name) {
                    return;
                }
                let answer = crate::run_agent_script(&session, &script.text);
                self.update(|status| status.scripts_run = status.scripts_run.saturating_add(1));
                serde_json::from_str(&answer).unwrap_or_else(|_| failed("ProCraft couldn't write the script's answer."))
            }
            None => failed(NO_ARTWORK),
        };
        self.answer(&json!({ "id": script.id, "answer": answer }));
    }

    /// Sends an answer, trying again a few times if the helper can't be reached.
    fn answer(&self, answer: &Value) {
        let body = answer.to_string();
        let mut wait = FIRST_WAIT;
        for _ in 0..ANSWER_TRIES {
            if !self.is_current() {
                return;
            }
            match self.helper.answer(&body) {
                Ok(()) => return self.say(true, WAITING),
                Err(Failed::Refused) => return self.say(false, WRONG_CODE),
                Err(Failed::Slowed) => self.say(false, TOO_MANY),
                Err(Failed::Unreachable) => self.say(false, UNREACHABLE),
            }
            self.pause(wait);
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }

    fn is_current(&self) -> bool {
        self.shared.state.lock().turn == self.turn
    }

    /// Changes the status if the link is still on with this thread; returns whether it is.
    fn update(&self, change: impl FnOnce(&mut AgentLinkStatus)) -> bool {
        let mut state = self.shared.state.lock();
        let current = state.turn == self.turn;
        if current {
            change(&mut state.status);
        }
        current
    }

    fn say(&self, connected: bool, words: &str) {
        self.update(|status| {
            status.connected = connected;
            status.words = words.to_owned();
        });
    }

    /// Marks the script `name` as running; false if it mustn't, the link having been turned off.
    /// Asked and marked under one lock, so no script begins once `stop` has returned.
    fn begin(&self, name: &str) -> bool {
        self.update(|status| {
            status.connected = true;
            status.words = format!("Running: {name}");
            status.last_script = name.to_owned();
        })
    }

    /// Waits for `time`, or until the link is turned off.
    fn pause(&self, time: Duration) {
        let mut state = self.shared.state.lock();
        if state.turn == self.turn && !time.is_zero() {
            self.shared.turned.wait_for(&mut state, time);
        }
    }
}

/// The answer to a script that couldn't be run at all, for the reason `error`.
fn failed(error: &str) -> Value {
    json!({ "ok": false, "error": error, "results": [] })
}

/// The helper's HTTP calls (`docs/agent.md`).
struct Helper {
    /// Its host and port.
    address: String,
    code: HeaderValue,
    next_agent: ureq::Agent,
    answer_agent: ureq::Agent,
}

impl Helper {
    fn new(address: String, code: HeaderValue) -> Helper {
        // a connection for each call, as one kept may have been closed since; and no going where
        // the answer points, which would take the code along
        let agent = |timeout| {
            ureq::Agent::config_builder()
                .timeout_global(Some(timeout))
                .timeout_connect(Some(CONNECT_TIMEOUT))
                .http_status_as_error(false)
                .max_redirects(0)
                .max_idle_connections(0)
                .proxy(None)
                .build()
                .new_agent()
        };
        Helper { address, code, next_agent: agent(NEXT_TIMEOUT), answer_agent: agent(ANSWER_TIMEOUT) }
    }

    /// Asks for the next script, waiting while the helper holds the call; none if there's none yet.
    fn next(&self, artwork: bool, first: bool) -> Result<Option<Script>, Failed> {
        let body = json!({ "app": "ProCraft", "version": 1, "artwork": artwork, "first": first }).to_string();
        let mut answer = self.post(&self.next_agent, "/app/next", &body)?;
        if answer.status() == 204 {
            return Ok(None);
        }
        let text =
            answer.body_mut().with_config().limit(MOST_READ).read_to_string().map_err(|_| Failed::Unreachable)?;
        read_script(&text).map(Some).ok_or(Failed::Unreachable)
    }

    fn answer(&self, body: &str) -> Result<(), Failed> {
        self.post(&self.answer_agent, "/app/answer", body).map(drop)
    }

    fn post(&self, agent: &ureq::Agent, path: &str, body: &str) -> Result<ureq::http::Response<ureq::Body>, Failed> {
        let answer = agent
            .post(format!("http://{}{path}", self.address))
            .header("Content-Type", "application/json")
            .header(CODE_HEADER, self.code.clone())
            .send(body)
            .map_err(|_| Failed::Unreachable)?;
        match answer.status().as_u16() {
            403 => Err(Failed::Refused),
            429 => Err(Failed::Slowed),
            200..=299 => Ok(answer),
            _ => Err(Failed::Unreachable),
        }
    }
}

/// The script in what the helper sent; none if it isn't one.
fn read_script(text: &str) -> Option<Script> {
    let sent: Value = serde_json::from_str(text).ok()?;
    let id = sent.get("id")?.as_str()?.to_owned();
    let script = sent.get("script")?;
    let name = sent.get("name").and_then(Value::as_str).unwrap_or_default();
    // on one line, and not too long for it
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(NAME_LETTERS).collect();
    let name = if name.is_empty() { "a script".to_owned() } else { name };
    Some(Script { id, name, text: script.to_string() })
}

/// The helper's host and port in `text` as people type it: `192.168.1.5`, `my-pc:8765`,
/// `http://my-pc.local:8765/`. None if it doesn't read as one.
fn helper_address(text: &str) -> Option<String> {
    let text = text.trim();
    let text = match text.split_once("://") {
        Some((scheme, rest)) => scheme.eq_ignore_ascii_case("http").then_some(rest)?,
        None => text,
    };
    let text = text.split('/').next()?;
    let (host, port) = match text.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok().filter(|&port: &u16| port != 0)?),
        None => (text, DEFAULT_PORT),
    };
    let reads = host.contains(|c: char| c.is_ascii_alphanumeric())
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    reads.then(|| format!("{host}:{port}"))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};

    use super::*;

    const SOON: Duration = Duration::from_secs(10);
    const SCRIPT: &str = r#"{"id":"s1","name":"Night sky","script":{"name":"Night sky","steps":[{"do":"info"}]}}"#;

    /// A helper that answers as each test tells it to, on a port of its own.
    struct TestHelper {
        listener: TcpListener,
    }

    /// A call the app made, not answered yet.
    struct Call {
        stream: TcpStream,
        path: String,
        code: String,
        body: Value,
    }

    impl TestHelper {
        fn new() -> TestHelper {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            TestHelper { listener }
        }

        fn address(&self) -> String {
            self.listener.local_addr().unwrap().to_string()
        }

        /// The app's next call, if it makes one within `time`.
        fn call_within(&self, time: Duration) -> Option<Call> {
            let mut stream = None;
            until(time, || {
                stream = self.listener.accept().ok();
                stream.is_some()
            });
            let (stream, _) = stream?;
            stream.set_nonblocking(false).unwrap();
            stream.set_read_timeout(Some(SOON)).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = || {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                line.trim_end().to_owned()
            };
            let path = line().split(' ').nth(1).unwrap().to_owned();
            let (mut code, mut length) = (String::new(), 0);
            loop {
                let header = line();
                let Some((name, value)) = header.split_once(':') else { break };
                match name.to_ascii_lowercase().as_str() {
                    "x-procraft-code" => code = value.trim().to_owned(),
                    "content-length" => length = value.trim().parse().unwrap(),
                    _ => {}
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            Some(Call { stream, path, code, body: serde_json::from_slice(&body).unwrap() })
        }

        fn call(&self) -> Call {
            self.call_within(SOON).expect("the app calls")
        }
    }

    impl Call {
        fn reply(mut self, status: &str, body: &str) {
            let length = body.len();
            // the app may have gone, which is its right
            let _ = write!(self.stream, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\n\r\n{body}");
        }
    }

    fn until(time: Duration, mut done: impl FnMut() -> bool) -> bool {
        let began = Instant::now();
        while began.elapsed() < time {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        done()
    }

    /// Whether the link's threads have all ended: each holds what's shared.
    fn alone(shared: &Arc<Shared>, held: usize) -> bool {
        until(SOON, || Arc::strong_count(shared) == held)
    }

    #[test]
    fn a_script_is_run_and_answered() {
        let helper = TestHelper::new();
        let link = AgentLink::new();
        link.set_session(Some(CanvasSession::new(16, 16)));
        link.start(helper.address(), " abc-123 ".to_owned());
        assert_eq!(link.status().words, CONNECTING);

        let call = helper.call();
        assert_eq!((call.path.as_str(), call.code.as_str()), ("/app/next", "abc-123"));
        assert_eq!(call.body, json!({ "app": "ProCraft", "version": 1, "artwork": true, "first": true }));
        call.reply("200 OK", SCRIPT);

        let call = helper.call();
        assert_eq!((call.path.as_str(), call.code.as_str()), ("/app/answer", "abc-123"));
        assert_eq!(call.body.get("id"), Some(&json!("s1")));
        assert!(call.body.pointer("/answer/ok").is_some_and(Value::is_boolean), "{}", call.body);
        call.reply("200 OK", "{}");

        // it asks again, and nothing yet is no trouble
        let call = helper.call();
        assert_eq!((call.path.as_str(), call.body.get("first")), ("/app/next", Some(&json!(false))));
        let status = link.status();
        assert_eq!((status.words.as_str(), status.connected, status.on), (WAITING, true, true));
        assert_eq!((status.last_script.as_str(), status.scripts_run), ("Night sky", 1));
        call.reply("204 No Content", "");
        assert_eq!(helper.call().path, "/app/next");
    }

    #[test]
    fn a_wrong_code_is_said() {
        let helper = TestHelper::new();
        let link = AgentLink::new();
        link.start(helper.address(), "nope".to_owned());
        helper.call().reply("403 Forbidden", "{}");
        assert!(until(SOON, || link.status().words == WRONG_CODE), "{:?}", link.status());
        assert!(link.status().on && !link.status().connected);
        // turned off while it waits to try again: the wait ends too
        link.stop();
        assert!(alone(&link.shared, 1));
        assert_eq!(link.status(), AgentLinkStatus::default());
    }

    #[test]
    fn too_many_wrong_codes_is_said() {
        let helper = TestHelper::new();
        let link = AgentLink::new();
        link.start(helper.address(), "nope".to_owned());
        helper.call().reply("429 Too Many Requests", "{}");
        assert!(until(SOON, || link.status().words == TOO_MANY), "{:?}", link.status());
        assert!(!link.status().connected);
    }

    #[test]
    fn a_script_that_comes_after_stop_is_not_run() {
        let helper = TestHelper::new();
        let link = AgentLink::new();
        link.set_session(Some(CanvasSession::new(16, 16)));
        link.start(helper.address(), "abc".to_owned());
        let held = helper.call();
        link.stop();
        held.reply("200 OK", SCRIPT);
        assert!(alone(&link.shared, 1));
        assert_eq!(link.status(), AgentLinkStatus::default());
        assert!(helper.call_within(Duration::from_millis(100)).is_none(), "nothing is answered");
    }

    #[test]
    fn turned_off_and_on_only_the_new_thread_works() {
        let helper = TestHelper::new();
        let link = AgentLink::new();
        link.set_session(Some(CanvasSession::new(16, 16)));
        link.start(helper.address(), "old".to_owned());
        let old = helper.call();
        link.stop();
        link.start(helper.address(), "new".to_owned());
        let new = helper.call();
        assert_eq!((old.code.as_str(), new.code.as_str()), ("old", "new"));
        old.reply("200 OK", &SCRIPT.replace("s1", "late"));
        // the old thread ends: the link and the new one are left
        assert!(alone(&link.shared, 2));
        assert_eq!(link.status().scripts_run, 0);
        new.reply("200 OK", SCRIPT);
        let answer = helper.call();
        assert_eq!((answer.path.as_str(), answer.code.as_str()), ("/app/answer", "new"));
        assert_eq!(answer.body.get("id"), Some(&json!("s1")));
        assert_eq!(link.status().scripts_run, 1);
    }

    #[test]
    fn a_link_let_go_of_ends_its_thread_and_lets_go_of_the_artwork() {
        let helper = TestHelper::new();
        let session = CanvasSession::new(16, 16);
        let link = AgentLink::new();
        link.set_session(Some(session.clone()));
        link.start(helper.address(), "abc".to_owned());
        let held = helper.call();
        let shared = link.shared.clone();
        drop(link);
        assert!(shared.session.lock().is_none());
        held.reply("200 OK", SCRIPT);
        assert!(alone(&shared, 1));
        assert!(helper.call_within(Duration::from_millis(100)).is_none(), "nothing is answered");
    }

    #[test]
    fn with_nothing_open_a_script_is_told_so() {
        let helper = TestHelper::new();
        let link = AgentLink::new();
        link.start(helper.address(), "abc".to_owned());
        let call = helper.call();
        assert_eq!(call.body.get("artwork"), Some(&json!(false)));
        call.reply("200 OK", SCRIPT);
        let answer = helper.call();
        let said = json!({ "ok": false, "error": "No artwork is open in ProCraft.", "results": [] });
        assert_eq!(answer.body, json!({ "id": "s1", "answer": said }));
        assert_eq!(link.status().scripts_run, 0);
    }

    #[test]
    fn a_helper_that_fails_is_tried_again() {
        let helper = TestHelper::new();
        let link = AgentLink::new();
        link.start(helper.address(), "abc".to_owned());
        // more than is read of a body
        helper.call().reply("200 OK", &" ".repeat(MOST_READ as usize + 1));
        assert!(until(SOON, || link.status().words == UNREACHABLE), "{:?}", link.status());
        helper.call().reply("204 No Content", "");
        assert!(until(SOON, || link.status().words == WAITING), "{:?}", link.status());
    }

    #[test]
    fn addresses_are_read_as_typed() {
        let reads = |text: &str, address: &str| assert_eq!(helper_address(text).as_deref(), Some(address), "{text}");
        reads("192.168.1.5", "192.168.1.5:8765");
        reads(" my-pc:9000 ", "my-pc:9000");
        reads("http://my-pc.local:8765/", "my-pc.local:8765");
        reads("Http://localhost", "localhost:8765");
        for bad in ["", "  ", "http://", "pc:port", "pc:0", "pc:70000", ":8765", "my pc", "https://pc", "a@pc", "..."] {
            assert_eq!(helper_address(bad), None, "{bad}");
        }
    }

    /// Works for the real helper, started beside it: `PROCRAFT_AGENT_AT` its address and
    /// `PROCRAFT_AGENT_CODE` its code, until the file `PROCRAFT_AGENT_STOP` is there. The artwork as
    /// it then stands goes to that path with `.png` after it, and once all is undone `.undone.png`.
    #[test]
    #[ignore = "needs the helper running"]
    fn the_real_helper_is_worked_for() {
        let of = |name: &str| std::env::var(name).unwrap();
        let session = crate::tests::session(1024, 1024).unwrap();
        let link = AgentLink::new();
        link.set_session(Some(session.clone()));
        link.start(of("PROCRAFT_AGENT_AT"), of("PROCRAFT_AGENT_CODE"));
        assert!(until(SOON, || link.status().connected), "{:?}", link.status());
        println!("connected: {}", link.status().words);
        let stop = of("PROCRAFT_AGENT_STOP");
        until(Duration::from_secs(400), || std::path::Path::new(&stop).exists());
        println!("{:?}", link.status());
        link.stop();
        session.export_png(format!("{stop}.png")).unwrap();
        println!("layers: {:?}", session.layers().iter().map(|l| l.name.clone()).collect::<Vec<_>>());
        // each script is one step at most (one that only looks is none)
        let mut undone = 0;
        while session.layers().len() > 1 && undone < 100 {
            session.undo();
            undone += 1;
        }
        println!("undone: {undone}, layers left: {}", session.layers().len());
        assert_eq!(session.layers().len(), 1);
        session.export_png(format!("{stop}.undone.png")).unwrap();
    }

    #[test]
    fn a_bad_address_is_said_and_starts_nothing() {
        let link = AgentLink::new();
        link.start("my pc".to_owned(), "abc".to_owned());
        assert_eq!(link.status().words, BAD_ADDRESS);
        assert!(!link.status().connected);
        assert_eq!(Arc::strong_count(&link.shared), 1);
    }
}
