//! The pipes of the running Discord clients, sign-in, and the files that outlive Smooth. One thread owns all of it.
use crate::util::{data_dir, process_path, sha256, thread};
use crate::Post;
use smooth_core::discord::{base64url, is_discord, tokens, Ask, Choice, Effect, Journal, Key, State, View};
use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Pipes::*;

const PIPES: u8 = 10;
const LOOK: Duration = Duration::from_secs(5);
/// Discord limits how often a client accepts connections.
const BACK_OFF: Duration = Duration::from_secs(30);
/// How long an access token is used for clients that start later. Discord keeps it valid for days.
const FRESH: Duration = Duration::from_secs(3600);
/// How long quitting waits for the clients to get their own modes back.
const GOODBYE: Duration = Duration::from_secs(2);

enum Cmd {
    Choose(Choice),
    Next,
    SignIn(Key),
    Ask(Key, Ask),
    SignOut,
    Token { key: Key, user: String, access: Option<String> },
    Stop(Sender<()>),
}

/// The handle the shell keeps while the island is on.
pub struct Discord(Sender<Cmd>);
impl Discord {
    /// `application` is the ID of the user's own Discord application.
    /// Revokes and deletes the stored tokens while the island is off.
    pub fn forget(application: &str) {
        sign_out(&data_dir().join("discord"), application);
    }
    pub fn start(application: String, follow: bool, post: Post<View>) -> Discord {
        let (tx, rx) = channel();
        let again = tx.clone();
        thread("discord", move || run(application, follow, post, again, rx));
        Discord(tx)
    }
    pub fn choose(&self, choice: Choice) {
        let _ = self.0.send(Cmd::Choose(choice));
    }
    pub fn next(&self) {
        let _ = self.0.send(Cmd::Next);
    }
    pub fn ask(&self, key: Key, ask: Ask) {
        let _ = self.0.send(Cmd::Ask(key, ask));
    }
    /// Opens the consent window in that client.
    pub fn sign_in(&self, key: Key) {
        let _ = self.0.send(Cmd::SignIn(key));
    }
    /// Gives every client its own mode back, then revokes and deletes the stored tokens.
    pub fn sign_out(&self) {
        let _ = self.0.send(Cmd::SignOut);
    }
    /// Gives every client its own mode back and closes the pipes. Blocks, so that quitting does not cut it short.
    pub fn stop(self) {
        let (tx, rx) = channel();
        if self.0.send(Cmd::Stop(tx)).is_ok() {
            let _ = rx.recv_timeout(GOODBYE + Duration::from_secs(1));
        }
    }
}

trait Pipe {
    /// Whatever has arrived, without waiting.
    fn receive(&mut self) -> io::Result<Vec<u8>>;
    fn send(&mut self, bytes: &[u8]) -> io::Result<()>;
    fn still_running(&self) -> bool;
    /// Which Discord is at the other end, from the name of its program.
    fn program(&self) -> String;
    /// The full path of that program.
    fn exe(&self) -> String;
}

struct Named {
    file: File,
    server: u32,
}
impl Named {
    fn open(n: u8) -> io::Result<Named> {
        const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
        // Whoever serves the pipe may not act as this user.
        let file = OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(format!(r"\\.\pipe\discord-ipc-{n}"))?;
        let mut server = 0;
        unsafe { GetNamedPipeServerProcessId(HANDLE(file.as_raw_handle()), &mut server) }.map_err(io::Error::other)?;
        let pipe = Named { file, server };
        if pipe.still_running() {
            Ok(pipe)
        } else {
            Err(io::Error::other("the pipe is not served by Discord"))
        }
    }
}
impl Pipe for Named {
    fn receive(&mut self) -> io::Result<Vec<u8>> {
        let mut waiting = 0;
        // Reading a handle that has nothing would block writing to it too.
        unsafe { PeekNamedPipe(HANDLE(self.file.as_raw_handle()), None, 0, None, Some(&mut waiting), None) }.map_err(io::Error::other)?;
        let mut b = vec![0; waiting.min(1 << 16) as usize];
        if !b.is_empty() {
            self.file.read_exact(&mut b)?;
        }
        Ok(b)
    }
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)
    }
    fn still_running(&self) -> bool {
        process_path(self.server).is_some_and(|p| is_discord(&p))
    }
    fn program(&self) -> String {
        PathBuf::from(self.exe()).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
    }
    fn exe(&self) -> String {
        process_path(self.server).unwrap_or_default()
    }
}

/// The state and the pipes that feed it.
struct Hub {
    state: State,
    pipes: BTreeMap<Key, Box<dyn Pipe>>,
    /// Broken pipes of programs that may still run.
    broken: BTreeMap<Key, Box<dyn Pipe>>,
    dir: PathBuf,
}
impl Hub {
    fn new(application: &str, follow: bool, dir: PathBuf) -> Hub {
        let journal = std::fs::read(dir.join("modes.json")).map(|b| Journal::read(&b)).unwrap_or_default();
        Hub { state: State::new(application, follow, journal), pipes: BTreeMap::new(), broken: BTreeMap::new(), dir }
    }
    fn add(&mut self, key: Key, pipe: Box<dyn Pipe>) {
        self.broken.remove(&key);
        let (program, exe) = (pipe.program(), pipe.exe());
        self.pipes.insert(key, pipe);
        self.state.connected(key, &program, &exe);
    }
    fn drop_pipe(&mut self, key: Key) {
        let Some(pipe) = self.pipes.remove(&key) else { return };
        let running = pipe.still_running();
        self.state.lost(key, running);
        if running {
            self.broken.insert(key, pipe);
        }
    }
    /// Reads, moves the switch along, writes. Returns what needs the outside world.
    fn turn(&mut self, now: Instant) -> Vec<Effect> {
        for key in self.pipes.keys().copied().collect::<Vec<_>>() {
            match self.pipes.get_mut(&key).map(|p| p.receive()) {
                Some(Ok(b)) if !b.is_empty() => self.state.received(key, &b, now),
                Some(Err(_)) => self.drop_pipe(key),
                _ => {}
            }
        }
        for key in self.broken.iter().filter(|(_, p)| !p.still_running()).map(|(k, _)| *k).collect::<Vec<_>>() {
            self.broken.remove(&key);
            self.state.lost(key, false);
        }
        let mut rest = vec![];
        let mut queue: VecDeque<Effect> = self.state.tick(now).into();
        while let Some(e) = queue.pop_front() {
            match e {
                Effect::Send(key, bytes) => {
                    if self.pipes.get_mut(&key).is_some_and(|p| p.send(&bytes).is_err()) {
                        self.drop_pipe(key);
                    }
                }
                Effect::Close(key) => self.drop_pipe(key),
                // Without the saved modes nothing may be changed. The changes then show as failed.
                Effect::Save(journal) => {
                    if self.save(&journal).is_err() {
                        queue.clear();
                    }
                }
                other => rest.push(other),
            }
        }
        rest
    }
    fn save(&self, journal: &Journal) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let part = self.dir.join("modes.part");
        std::fs::write(&part, journal.write())?;
        std::fs::rename(part, self.dir.join("modes.json"))
    }
    /// One file per account, readable by this Windows user only through DPAPI.
    fn token_file(&self, user: &str) -> Option<PathBuf> {
        (!user.is_empty() && user.bytes().all(|b| b.is_ascii_digit())).then(|| self.dir.join(format!("{user}.token")))
    }
}

fn run(application: String, follow: bool, post: Post<View>, again: Sender<Cmd>, rx: Receiver<Cmd>) {
    let mut hub = Hub::new(&application, follow, data_dir().join("discord"));
    let mut retry = [None::<Instant>; PIPES as usize];
    let mut looked: Option<Instant> = None;
    let mut verifiers: BTreeMap<Key, String> = BTreeMap::new();
    // A stored token works once, so clients of the same account share what it was traded for.
    let mut waiting: BTreeMap<String, Vec<Key>> = BTreeMap::new();
    let mut fresh: BTreeMap<String, (String, Instant)> = BTreeMap::new();
    let mut shown = View::default();
    let mut goodbye: Option<(Instant, Sender<()>)> = None;
    // Signing out: how long the clients have to take their own modes back.
    let mut leaving: Option<Instant> = None;
    loop {
        let now = Instant::now();
        if goodbye.is_none() && looked.is_none_or(|t| now - t >= LOOK) {
            looked = Some(now);
            for n in 0..PIPES {
                if hub.pipes.contains_key(&n) || retry[n as usize].is_some_and(|t| now < t) {
                    continue;
                }
                match Named::open(n) {
                    Ok(p) => {
                        hub.add(n, Box::new(p));
                        retry[n as usize] = Some(now + BACK_OFF);
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => retry[n as usize] = Some(now + BACK_OFF),
                }
            }
        }
        for e in hub.turn(now) {
            match e {
                Effect::Ready { key, user } => {
                    if let Some((access, _)) = fresh.get(&user).filter(|f| now - f.1 < FRESH) {
                        hub.state.authenticate(key, &user, access);
                        continue;
                    }
                    if let Some(keys) = waiting.get_mut(&user) {
                        keys.push(key);
                        hub.state.signing_in(key);
                        continue;
                    }
                    let Some((path, refresh)) = hub.token_file(&user).and_then(|p| unprotect(&std::fs::read(&p).ok()?).map(|t| (p, t))) else {
                        hub.state.sign_in_failed(key);
                        continue;
                    };
                    hub.state.signing_in(key);
                    waiting.insert(user.clone(), vec![key]);
                    let form = format!("grant_type=refresh_token&client_id={}&refresh_token={}", encoded(&application), encoded(&refresh));
                    exchange(form, path, key, user, again.clone());
                }
                Effect::Code { key, user, code } => {
                    let (Some(path), Some(verifier)) = (hub.token_file(&user), verifiers.remove(&key)) else { continue };
                    let form = format!("grant_type=authorization_code&client_id={}&code={}&code_verifier={verifier}", encoded(&application), encoded(&code));
                    exchange(form, path, key, user, again.clone());
                }
                Effect::Refused { key, user } => {
                    verifiers.remove(&key);
                    fresh.remove(&user);
                }
                Effect::Send(..) | Effect::Close(_) | Effect::Save(_) => {}
            }
        }
        if leaving.is_some_and(|t| hub.state.restored() || now >= t) {
            leaving = None;
            hub.state.forget_sign_ins();
        }
        let view = hub.state.view();
        if view != shown {
            shown = view.clone();
            post(view);
        }
        if goodbye.as_ref().is_some_and(|(t, _)| hub.state.restored() || now >= *t) {
            if let Some((_, done)) = goodbye.take() {
                drop(hub);
                let _ = done.send(());
                return;
            }
        }
        let wait = if hub.pipes.is_empty() { Duration::from_secs(1) } else { Duration::from_millis(30) };
        match rx.recv_timeout(wait) {
            Ok(Cmd::Choose(c)) if goodbye.is_none() && leaving.is_none() => hub.state.choose(c),
            Ok(Cmd::Next) if goodbye.is_none() && leaving.is_none() => hub.state.next(),
            Ok(Cmd::Ask(key, ask)) if goodbye.is_none() && leaving.is_none() => hub.state.ask(key, ask),
            Ok(Cmd::SignIn(key)) => {
                if let Some((verifier, challenge)) = pkce() {
                    verifiers.insert(key, verifier);
                    hub.state.authorize(key, &challenge);
                }
            }
            Ok(Cmd::SignOut) => {
                hub.state.choose(Choice::Off);
                leaving = Some(Instant::now() + GOODBYE);
                fresh.clear();
                sign_out(&hub.dir, &application);
            }
            Ok(Cmd::Token { key, user, access }) => {
                let mut keys = waiting.remove(&user).unwrap_or_default();
                keys.push(key);
                if let Some(access) = access.filter(|_| leaving.is_none()) {
                    keys.extend(hub.state.signed_out(&user));
                    keys.sort();
                    keys.dedup();
                    for key in keys {
                        hub.state.authenticate(key, &user, &access);
                    }
                    fresh.insert(user, (access, Instant::now()));
                } else {
                    for key in keys {
                        hub.state.sign_in_failed(key);
                    }
                }
            }
            Ok(Cmd::Stop(done)) => {
                hub.state.choose(Choice::Off);
                goodbye = Some((Instant::now() + GOODBYE, done));
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            // `again` keeps the channel open, so this does not happen.
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Trades a code or a refresh token for new tokens, away from the thread that switches.
fn exchange(form: String, path: PathBuf, key: Key, user: String, back: Sender<Cmd>) {
    thread("discord-token", move || {
        let access = match post_form("/api/oauth2/token", &form) {
            Ok((200, body)) => {
                let (access, refresh) = tokens(&body);
                // Refresh tokens change with each use.
                if let Some(sealed) = refresh.as_deref().and_then(protect) {
                    let _ = path.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(&path, sealed);
                }
                access
            }
            // Revoked or used up. A network failure keeps the file.
            Ok((400 | 401, _)) => {
                let _ = std::fs::remove_file(&path);
                None
            }
            _ => None,
        };
        let _ = back.send(Cmd::Token { key, user, access });
    });
}

fn sign_out(dir: &std::path::Path, application: &str) {
    let Ok(files) = std::fs::read_dir(dir) else { return };
    for path in files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "token")) {
        let token = std::fs::read(&path).ok().and_then(|b| unprotect(&b));
        let _ = std::fs::remove_file(&path);
        if let Some(token) = token {
            let form = format!("client_id={}&token={}", encoded(application), encoded(&token));
            thread("discord-revoke", move || drop(post_form("/api/oauth2/token/revoke", &form)));
        }
    }
}

/// A PKCE verifier and its S256 challenge.
fn pkce() -> Option<(String, String)> {
    let mut random = [0u8; 32];
    unsafe { BCryptGenRandom(None, &mut random, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok().ok()?;
    let verifier = base64url(&random);
    let hex = sha256(verifier.as_bytes());
    let sum: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect();
    (sum.len() == 32).then(|| (verifier, base64url(&sum)))
}

fn encoded(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}
/// Takes over what DPAPI allocated.
unsafe fn taken(b: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let v = std::slice::from_raw_parts(b.pbData, b.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(b.pbData as *mut c_void)));
        v
    }
}
fn protect(secret: &str) -> Option<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(&blob(secret.as_bytes()), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        Some(taken(out))
    }
}
fn unprotect(sealed: &[u8]) -> Option<String> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&blob(sealed), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).ok()?;
        String::from_utf8(taken(out)).ok()
    }
}

struct Internet(*mut c_void);
impl Internet {
    fn new(p: *mut c_void) -> Result<Internet> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Internet(p))
        }
    }
}
impl Drop for Internet {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
/// A form posted to discord.com. The status and the answer.
fn post_form(path: &str, form: &str) -> Result<(u32, String)> {
    const LIMIT: usize = 1 << 16;
    unsafe {
        let s = Internet::new(WinHttpOpen(w!("Smooth"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 10000)?;
        let c = Internet::new(WinHttpConnect(s.0, w!("discord.com"), 443, 0))?;
        let r = Internet::new(WinHttpOpenRequest(c.0, w!("POST"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        // A redirect would carry the form elsewhere.
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()))?;
        let head: Vec<u16> = "Content-Type: application/x-www-form-urlencoded".encode_utf16().collect();
        WinHttpSendRequest(r.0, Some(&head), Some(form.as_ptr() as _), form.len() as u32, form.len() as u32, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        let (mut out, mut b) = (vec![], [0u8; 4096]);
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > LIMIT {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
        }
        Ok((code, String::from_utf8_lossy(&out).into_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::discord::{encode, json, Decoder, Value, FRAME, HANDSHAKE};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Wire {
        arrived: Vec<u8>,
        sent: Vec<(u32, Value)>,
        broken: bool,
    }
    struct Fake(Arc<Mutex<Wire>>);
    impl Pipe for Fake {
        fn receive(&mut self) -> io::Result<Vec<u8>> {
            let mut w = self.0.lock().unwrap();
            if w.broken {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            Ok(std::mem::take(&mut w.arrived))
        }
        fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
            let mut d = Decoder::default();
            d.push(bytes);
            self.0.lock().unwrap().sent.extend(d.frame().unwrap());
            Ok(())
        }
        fn still_running(&self) -> bool {
            false
        }
        fn program(&self) -> String {
            "discord".into()
        }
        fn exe(&self) -> String {
            r"C:\made-up\Discord.exe".into()
        }
    }

    #[test]
    fn a_fake_pipe_is_greeted_and_dropped_when_it_breaks() {
        // Nothing is chosen, so nothing is written to the folder.
        let mut hub = Hub::new("42", true, PathBuf::from("unused-discord-test"));
        let wire = Arc::new(Mutex::new(Wire::default()));
        hub.add(0, Box::new(Fake(wire.clone())));
        assert!(hub.turn(Instant::now()).is_empty());
        assert_eq!(wire.lock().unwrap().sent, [(HANDSHAKE, json!({"v": 1, "client_id": "42"}))]);
        wire.lock().unwrap().arrived = encode(FRAME, &json!({"cmd": "DISPATCH", "evt": "READY", "data": {"user": {"id": "7"}}}));
        assert!(matches!(hub.turn(Instant::now())[..], [Effect::Ready { key: 0, .. }]));
        assert_eq!(hub.state.view().clients[0].exe, r"C:\made-up\Discord.exe");
        wire.lock().unwrap().broken = true;
        hub.turn(Instant::now());
        assert!(hub.state.view().clients.is_empty() && hub.pipes.is_empty());
    }
    #[test]
    fn a_token_is_unreadable_on_disk_and_reads_back() {
        let sealed = protect("not-a-real-token").unwrap();
        assert!(!sealed.windows(5).any(|w| w == b"token"));
        assert_eq!(unprotect(&sealed).as_deref(), Some("not-a-real-token"));
    }
    #[test]
    fn challenge_and_form() {
        let (verifier, challenge) = pkce().unwrap();
        assert_eq!((verifier.len(), challenge.len()), (43, 43));
        assert_eq!(encoded("a b&c=d"), "a%20b%26c%3Dd");
        let hub = Hub::new("1", true, PathBuf::from("unused-discord-test"));
        assert!(hub.token_file("123").is_some() && hub.token_file(r"..\x").is_none() && hub.token_file("").is_none());
    }
}
