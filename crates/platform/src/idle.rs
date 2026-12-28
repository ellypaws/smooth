//! The connection to Idle. One thread owns all of it and has one request under way at most.
use crate::util::thread;
use crate::{web, Post};
use smooth_core::idle::{self, Cmd, Live, More, Totals, View};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

#[derive(Clone, Copy)]
struct Timing {
    /// Between looks while the panel is closed, and while it is open.
    closed: Duration,
    open: Duration,
    /// Between looks at the history, which is half a megabyte.
    history: Duration,
    /// The longest between looks while Idle does not answer.
    longest: Duration,
    /// How long a temperature waits for the next click before it is sent.
    settle: Duration,
    /// How long a look and a command may take. An air conditioner that moved makes Idle search for it first.
    get: Duration,
    command: Duration,
}

const TIMING: Timing = Timing {
    closed: Duration::from_secs(5),
    open: Duration::from_secs(2),
    history: Duration::from_secs(6),
    longest: Duration::from_secs(30),
    settle: Duration::from_millis(400),
    get: Duration::from_millis(1500),
    command: Duration::from_secs(15),
};

/// How long quitting waits for a request under way.
const GOODBYE: Duration = Duration::from_secs(2);

enum Msg {
    Open(bool),
    Send(Cmd),
    Stop,
}

/// The handle the shell keeps while the island is on. Dropping it ends the thread.
pub struct Idle {
    tx: Sender<Msg>,
    /// Disconnects when the thread has ended.
    done: Receiver<()>,
}

impl Idle {
    pub fn start(post: Post<View>) -> Idle {
        Idle::at(SocketAddr::from(([127, 0, 0, 1], idle::PORT)), TIMING, post)
    }

    fn at(to: SocketAddr, timing: Timing, post: Post<View>) -> Idle {
        let (tx, rx) = channel();
        let (alive, done) = channel();
        thread("idle", move || {
            Worker::new(to, timing, post, rx).run();
            drop(alive);
        });
        Idle { tx, done }
    }

    /// The panel is showing, or no longer.
    pub fn open(&self, open: bool) {
        let _ = self.tx.send(Msg::Open(open));
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(Msg::Send(cmd));
    }

    /// Ends the thread and waits a moment for it. Commands not yet sent are dropped.
    pub fn stop(self) {
        if self.tx.send(Msg::Stop).is_ok() {
            let _ = self.done.recv_timeout(GOODBYE);
        }
    }
}

struct Worker {
    to: SocketAddr,
    timing: Timing,
    post: Post<View>,
    rx: Receiver<Msg>,
    stopped: bool,
    open: bool,
    /// Commands not yet sent, each with when it was asked.
    queue: VecDeque<(Cmd, Instant)>,
    /// What `/api/status` last said, with the error of the last command.
    view: View,
    totals: Option<Totals>,
    live: Option<Live>,
    heard: Instant,
    /// Air conditioner commands that no reading is new enough to carry, with when Idle took them.
    taken: Vec<(Cmd, i64)>,
    /// When the last air conditioner command went out, until its failure has been heard.
    asked_ac: Option<i64>,
    shown: View,
    next: Instant,
    /// Looks in a row that got no answer.
    misses: u32,
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn for_the_ac(cmd: &Cmd) -> bool {
    matches!(cmd, Cmd::AcOn(_) | Cmd::AcMode(_) | Cmd::AcSet(_) | Cmd::AcOffIn(_))
}

impl Worker {
    fn new(to: SocketAddr, timing: Timing, post: Post<View>, rx: Receiver<Msg>) -> Worker {
        Worker {
            to,
            timing,
            post,
            rx,
            stopped: false,
            open: false,
            queue: VecDeque::new(),
            view: View::default(),
            totals: None,
            live: None,
            heard: Instant::now(),
            taken: vec![],
            asked_ac: None,
            shown: View::default(),
            next: Instant::now(),
            misses: 0,
        }
    }

    fn run(mut self) {
        while !self.stopped {
            let now = Instant::now();
            let due = self.command_due().map_or(self.next, |t| t.min(self.next));
            match self.rx.recv_timeout(due.saturating_duration_since(now)) {
                Ok(msg) => self.take(msg),
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if !self.listen() {
                return;
            }
            if self.command_due().is_some_and(|t| t <= Instant::now()) {
                self.command();
            } else if Instant::now() >= self.next {
                self.look();
            }
        }
    }

    /// Take what has arrived, without waiting. False to end.
    fn listen(&mut self) -> bool {
        while !self.stopped {
            match self.rx.try_recv() {
                Ok(msg) => self.take(msg),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.stopped = true,
            }
        }
        !self.stopped
    }

    fn take(&mut self, msg: Msg) {
        match msg {
            Msg::Stop => self.stopped = true,
            Msg::Open(open) if open != self.open => {
                self.open = open;
                if open {
                    self.misses = 0;
                    self.next = Instant::now();
                } else {
                    self.totals = None;
                    self.live = None;
                    self.taken.clear();
                }
                self.publish();
            }
            Msg::Open(_) => {}
            Msg::Send(cmd) => {
                if matches!(cmd, Cmd::AcSet(_)) && matches!(self.queue.back(), Some((Cmd::AcSet(_), _))) {
                    self.queue.pop_back();
                }
                self.queue.push_back((cmd, Instant::now()));
                self.publish();
            }
        }
    }

    /// When the first command in line is to be sent.
    fn command_due(&self) -> Option<Instant> {
        let (cmd, asked) = self.queue.front()?;
        let settles = matches!(cmd, Cmd::AcSet(_)) && self.queue.len() == 1;
        Some(if settles { *asked + self.timing.settle } else { *asked })
    }

    /// Send the first command in line, once, and look again at once.
    fn command(&mut self) {
        let Some((cmd, _)) = self.queue.pop_front() else { return };
        let r = idle::request(&cmd);
        if cmd == Cmd::Show {
            // Idle's window may only come forward if the program in front lets it.
            unsafe {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
            }
        }
        if for_the_ac(&cmd) {
            self.asked_ac = Some(now_ms());
        }
        match web::call(r.method, self.to, &r.path, r.body.as_deref(), self.timing.command) {
            Ok((200..=299, _)) => {
                self.view.error = None;
                if for_the_ac(&cmd) {
                    self.taken.push((cmd, now_ms()));
                }
            }
            Ok((code, body)) => self.view.error = Some(idle::refusal(code, &body)),
            Err(_) => self.view.error = Some("Idle did not answer".into()),
        }
        self.next = Instant::now();
        self.publish();
    }

    /// A successful answer to a GET.
    fn get(&mut self, path: &str) -> Option<String> {
        if !self.listen() {
            return None;
        }
        match web::call("GET", self.to, path, None, self.timing.get) {
            Ok((200, body)) => Some(body),
            _ => None,
        }
    }

    fn look(&mut self) {
        let answered = self.get("/api/status").is_some_and(|s| idle::status(&s, &mut self.view));
        if answered {
            self.misses = 0;
            if self.open {
                if let Some(t) = self.get("/api/state").and_then(|s| idle::totals(&s)) {
                    self.totals = Some(t);
                }
                if !self.history_due() {
                    // The last one will do.
                } else if let Some(live) = self.get("/api/history").and_then(|s| idle::live(&s)) {
                    self.hear(live);
                }
            }
        } else {
            self.view.online = false;
            self.misses = self.misses.saturating_add(1);
        }
        let usual = if self.open { self.timing.open } else { self.timing.closed };
        let wait = usual.saturating_mul(1 << self.misses.saturating_sub(1).min(8)).min(self.timing.longest.max(usual));
        self.next = Instant::now() + wait;
        self.publish();
    }

    /// A change of the air conditioner under way is followed closely.
    fn history_due(&self) -> bool {
        let changing = !self.taken.is_empty() || self.live.as_ref().and_then(|l| l.ac.as_ref()).is_some_and(|ac| ac.waiting);
        changing || self.live.is_none() || self.heard.elapsed() >= self.timing.history
    }

    fn hear(&mut self, mut live: Live) {
        // The panel may have closed while this was on its way.
        if !self.open {
            return;
        }
        self.taken.retain(|(_, at)| *at > live.at_ms);
        if let Some((at, why)) = live.ac_failed.take() {
            if self.asked_ac.is_some_and(|asked| at >= asked) {
                self.asked_ac = None;
                self.view.error = Some(why);
            }
        }
        self.live = Some(live);
        self.heard = Instant::now();
    }

    /// The view as it should show now.
    fn current(&self) -> View {
        let mut view = self.view.clone();
        if !self.open || (self.totals.is_none() && self.live.is_none()) {
            return view;
        }
        let totals = self.totals.clone().unwrap_or_default();
        let live = self.live.clone().unwrap_or_default();
        let mut ac = live.ac;
        if let Some(ac) = &mut ac {
            for (cmd, at) in &self.taken {
                idle::expect(ac, cmd, at / 1000);
            }
            for (cmd, _) in &self.queue {
                idle::expect(ac, cmd, now_ms() / 1000);
            }
        }
        view.more = Some(More {
            cpu_w: live.cpu_w,
            gpu_w: live.gpu_w,
            today: totals.today,
            month: totals.month,
            month_expected: totals.month_expected,
            paused_until: totals.paused_until,
            recent: live.recent,
            ac,
        });
        view
    }

    fn publish(&mut self) {
        let view = self.current();
        if view != self.shown && !self.stopped {
            self.shown = view.clone();
            (self.post)(view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::idle::AcMode;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    const STATUS: &str = r#"{"WallW":100.4,"ACW":500,"HourCost":10,"Currency":"PHP","Profile":"Quiet","Holders":null,"Profiles":["Stock","Quiet"]}"#;
    const STATE: &str = r#"{"settings":{"tariff":10,"tariffCurrency":"PHP","currency":"PHP","perUSD":{"PHP":58}},"summary":{"today":{"pc":1},"month":{"pc":2},"projectedMonth":{"pc":3}}}"#;
    const HISTORY: &str = r#"{"recent":[{"t":1000,"cpu":{"powerW":40},"ac":{"at":1,"on":true,"mode":1,"setC":24}}],"minutes":[{"t":500,"wallW":90}]}"#;

    enum Reply {
        Answer(u32, String),
        After(Duration, u32, String),
        Silence,
        HangUp,
    }

    #[derive(Default)]
    struct Seen {
        /// `METHOD path body`.
        requests: Mutex<Vec<String>>,
        /// Connections that were still open when a newer one arrived.
        overlaps: AtomicUsize,
        hosts: Mutex<Vec<String>>,
    }
    impl Seen {
        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
        fn commands(&self) -> Vec<String> {
            self.requests().into_iter().filter(|r| !r.starts_with("GET ")).collect()
        }
        fn count(&self, start: &str) -> usize {
            self.requests().iter().filter(|r| r.starts_with(start)).count()
        }
    }

    fn still_open(s: &TcpStream) -> bool {
        s.set_read_timeout(Some(Duration::from_millis(250))).unwrap();
        let mut b = [0u8; 4096];
        loop {
            match (&*s).read(&mut b) {
                Ok(0) => return false,
                Ok(_) => {}
                Err(e) => return matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
            }
        }
    }

    fn read_request(s: &mut TcpStream, seen: &Seen) -> Option<String> {
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (mut all, mut b) = (vec![], [0u8; 4096]);
        loop {
            let text = String::from_utf8_lossy(&all).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let header = |name: &str| head.lines().find_map(|l| l.split_once(": ").filter(|h| h.0.eq_ignore_ascii_case(name)).map(|h| h.1.to_string()));
                let length = header("Content-Length").and_then(|n| n.parse().ok()).unwrap_or(0);
                if body.len() >= length {
                    assert!(header("Origin").is_none());
                    if length > 0 {
                        assert_eq!(header("Content-Type").as_deref(), Some("application/json"));
                    }
                    seen.hosts.lock().unwrap().extend(header("Host"));
                    let mut line = head.lines().next()?.split(' ');
                    let request = format!("{} {} {body}", line.next()?, line.next()?);
                    return Some(request.trim_end().to_string());
                }
            }
            match s.read(&mut b) {
                Ok(0) | Err(_) => return None,
                Ok(n) => all.extend_from_slice(&b[..n]),
            }
        }
    }

    /// An Idle that answers as `how` says, from the request so far and how many came before it.
    fn server(how: impl Fn(&str, usize) -> Reply + Send + 'static) -> (SocketAddr, Arc<Seen>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = listener.local_addr().unwrap();
        let seen = Arc::new(Seen::default());
        let s = seen.clone();
        std::thread::spawn(move || {
            let mut held: Vec<TcpStream> = vec![];
            for (n, stream) in listener.incoming().enumerate() {
                let Ok(mut stream) = stream else { break };
                // A connection the client still holds here means two requests at once.
                for old in held.drain(..) {
                    if still_open(&old) {
                        s.overlaps.fetch_add(1, Ordering::SeqCst);
                    }
                }
                // Other programs look at whatever listens on this PC.
                let Some(request) = read_request(&mut stream, &s).filter(|r| r.contains(" /api/")) else { continue };
                s.requests.lock().unwrap().push(request.clone());
                let answer = |stream: &mut TcpStream, code: u32, body: &str| {
                    let _ = write!(stream, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                };
                match how(&request, n) {
                    Reply::Answer(code, body) => answer(&mut stream, code, &body),
                    Reply::After(wait, code, body) => {
                        std::thread::sleep(wait);
                        answer(&mut stream, code, &body);
                    }
                    Reply::Silence => held.push(stream),
                    Reply::HangUp => {}
                }
            }
        });
        (to, seen)
    }

    fn well(request: &str) -> Reply {
        let body = match request {
            "GET /api/status" => STATUS,
            "GET /api/state" => STATE,
            "GET /api/history" => HISTORY,
            _ => return Reply::Answer(204, String::new()),
        };
        Reply::Answer(200, body.into())
    }

    const QUICK: Timing = Timing {
        closed: Duration::from_millis(50),
        open: Duration::from_millis(50),
        history: Duration::ZERO,
        longest: Duration::from_millis(100),
        settle: Duration::from_millis(100),
        get: Duration::from_millis(1000),
        command: Duration::from_millis(2000),
    };

    fn start(to: SocketAddr, timing: Timing) -> (Idle, Receiver<View>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let post: Post<View> = Arc::new(move |v| drop(tx.lock().unwrap().send(v)));
        (Idle::at(to, timing, post), rx)
    }

    fn until(views: &Receiver<View>, what: impl Fn(&View) -> bool) -> View {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let v = views.recv_timeout(end.saturating_duration_since(Instant::now())).expect("no such view");
            if what(&v) {
                return v;
            }
        }
    }

    fn wait_for(what: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !what() {
            assert!(Instant::now() < end, "it did not happen");
            std::thread::yield_now();
        }
    }

    fn stops_in_time(idle: Idle) {
        let started = Instant::now();
        let done = idle.tx.clone();
        idle.stop();
        assert!(started.elapsed() < GOODBYE, "{:?}", started.elapsed());
        // The thread has dropped its end.
        assert!(done.send(Msg::Stop).is_err());
    }

    #[test]
    fn closed_asks_only_for_the_status_and_open_for_the_rest() {
        let (to, seen) = server(|r, _| well(r));
        let (idle, views) = start(to, QUICK);
        let v = until(&views, |v| v.online);
        assert_eq!((v.pc_w, v.ac_w, v.more), (100.0, Some(500.0), None));
        wait_for(|| seen.count("GET /api/status") >= 3);
        assert_eq!(seen.requests().len(), seen.count("GET /api/status"));
        assert_eq!(seen.hosts.lock().unwrap()[0], to.to_string());
        // Nothing changed, so nothing more was posted.
        assert!(views.try_recv().is_err());
        idle.open(true);
        let more = until(&views, |v| v.more.is_some()).more.unwrap();
        assert_eq!((more.cpu_w, more.today.cost, more.month_expected.kwh), (40.0, 10.0, 3.0));
        assert_eq!((more.recent, more.ac.unwrap().set_c), (vec![90.0], 24));
        idle.open(false);
        until(&views, |v| v.more.is_none());
        stops_in_time(idle);
        assert_eq!(seen.overlaps.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn commands_go_once_and_say_why_they_failed() {
        let (to, seen) = server(|r, _| match r {
            "POST /api/profiles/Nope/apply" => Reply::Answer(502, r#"{"error":"no profile is named Nope"}"#.into()),
            _ => well(r),
        });
        let (idle, views) = start(to, QUICK);
        idle.open(true);
        until(&views, |v| v.more.is_some());
        idle.send(Cmd::Profile("Nope".into()));
        assert_eq!(until(&views, |v| v.error.is_some()).error.as_deref(), Some("no profile is named Nope"));
        idle.send(Cmd::Pause(None));
        until(&views, |v| v.error.is_none());
        for c in [20, 21, 22] {
            idle.send(Cmd::AcSet(c));
        }
        // It shows at once, and the old reading does not take it back.
        let ac = until(&views, |v| v.more.as_ref().is_some_and(|m| m.ac.as_ref().is_some_and(|a| a.set_c == 22))).more.unwrap().ac.unwrap();
        assert!(ac.waiting);
        idle.send(Cmd::AcMode(AcMode::Dry));
        wait_for(|| seen.commands().len() >= 4);
        let looked = seen.count("GET /api/status");
        wait_for(|| seen.count("GET /api/status") >= looked + 3);
        assert_eq!(seen.commands(), ["POST /api/profiles/Nope/apply", "DELETE /api/pause", r#"POST /api/ac/command {"SetTem":22}"#, r#"POST /api/ac/command {"Mod":2}"#]);
        stops_in_time(idle);
        assert_eq!(seen.overlaps.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn slow_answers_are_waited_for() {
        let (to, seen) = server(|r, _| match well(r) {
            Reply::Answer(code, body) => Reply::After(Duration::from_millis(300), code, body),
            other => other,
        });
        let (idle, views) = start(to, QUICK);
        until(&views, |v| v.online);
        stops_in_time(idle);
        assert_eq!(seen.overlaps.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn silence_hang_ups_and_errors_are_offline_and_keep_the_last_values() {
        for fault in 0..3 {
            let (to, seen) = server(move |r, n| match (n, fault) {
                (1 | 2, 0) => Reply::Silence,
                (1 | 2, 1) => Reply::HangUp,
                (1 | 2, _) => Reply::Answer(500, "broken".into()),
                _ => well(r),
            });
            let (idle, views) = start(to, Timing { get: Duration::from_millis(200), ..QUICK });
            until(&views, |v| v.online);
            let off = until(&views, |v| !v.online);
            assert_eq!(off.pc_w, 100.0);
            until(&views, |v| v.online);
            stops_in_time(idle);
            assert_eq!(seen.overlaps.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn a_stop_does_not_wait_long_for_a_silent_server() {
        let (to, seen) = server(|_, _| Reply::Silence);
        let (idle, _views) = start(to, TIMING);
        wait_for(|| !seen.requests().is_empty());
        stops_in_time(idle);
    }

    #[test]
    fn dropping_the_handle_ends_the_thread() {
        let (to, _) = server(|r, _| well(r));
        let post: Post<View> = Arc::new(|_| {});
        let idle = Idle::at(to, QUICK, post.clone());
        drop(idle);
        wait_for(|| Arc::strong_count(&post) == 1);
    }

    #[test]
    fn a_hundred_unanswered_polls_never_overlap() {
        let (to, seen) = server(|_, _| Reply::Silence);
        let short = Duration::from_millis(50);
        let (idle, _views) = start(to, Timing { closed: Duration::from_millis(1), longest: Duration::from_millis(1), get: short, ..QUICK });
        let started = Instant::now();
        while seen.requests().len() < 101 {
            assert!(started.elapsed() < Duration::from_secs(50), "only {} polls", seen.requests().len());
            std::thread::yield_now();
        }
        stops_in_time(idle);
        assert_eq!(seen.overlaps.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn the_history_is_read_seldom_unless_the_air_conditioner_changes() {
        let (to, seen) = server(|r, _| well(r));
        let (idle, views) = start(to, Timing { history: Duration::from_secs(3600), ..QUICK });
        idle.open(true);
        until(&views, |v| v.more.as_ref().is_some_and(|m| m.ac.is_some()));
        wait_for(|| seen.count("GET /api/state") >= 5);
        assert_eq!(seen.count("GET /api/history"), 1);
        // The fake reading stays older than the command, so it is asked for again until one is new enough.
        idle.send(Cmd::AcOn(false));
        wait_for(|| seen.count("GET /api/history") >= 3);
        idle.stop();
    }
}
