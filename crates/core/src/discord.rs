//! Discord's local RPC: framing, messages, what each client shows, and who hears you. Nothing here opens a pipe.
//!
//! Switching never mutes. Clients that are not live are set to push to talk, which nobody presses, and the live one to
//! voice activity. Each client's own mode is written to the journal before the first change and put back afterwards.
use serde::{Deserialize, Serialize};
/// For whoever builds messages in a test without depending on serde_json.
pub use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

pub const HANDSHAKE: u32 = 0;
pub const FRAME: u32 = 1;
pub const CLOSE: u32 = 2;
pub const PING: u32 = 3;
pub const PONG: u32 = 4;

pub const SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "rpc.voice.write"];

const PTT: &str = "PUSH_TO_TALK";
const VA: &str = "VOICE_ACTIVITY";
/// A mode that does not read back within this counts as failed.
const DEADLINE: Duration = Duration::from_secs(3);
const ASK_AGAIN: Duration = Duration::from_millis(250);
const RETRY: Duration = Duration::from_secs(5);
/// Late echoes of our own changes are not taken for the user's hand.
const SETTLE: Duration = Duration::from_secs(1);
/// Larger than any voice channel list; anything above it is not Discord.
const LARGEST: usize = 4 << 20;

const PEOPLE_EVENTS: [&str; 5] = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];

pub fn encode(op: u32, body: &Value) -> Vec<u8> {
    let body = body.to_string();
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body.as_bytes());
    out
}

#[derive(Default)]
pub struct Decoder(Vec<u8>);
impl Decoder {
    pub fn push(&mut self, bytes: &[u8]) {
        self.0.extend_from_slice(bytes);
    }
    /// The next whole message. `Err` means the stream cannot be followed any further.
    #[allow(clippy::result_unit_err)]
    pub fn frame(&mut self) -> Result<Option<(u32, Value)>, ()> {
        let Some(head) = self.0.first_chunk::<8>() else { return Ok(None) };
        let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if len > LARGEST {
            return Err(());
        }
        if self.0.len() < 8 + len {
            return Ok(None);
        }
        let body = if len == 0 { Value::Null } else { serde_json::from_slice(&self.0[8..8 + len]).map_err(|_| ())? };
        self.0.drain(..8 + len);
        Ok(Some((op, body)))
    }
}

/// Base64 for URLs without padding, as PKCE wants it.
pub fn base64url(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = c.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        out.extend((0..=c.len()).map(|i| ABC[(n >> (18 - 6 * i)) as usize & 63] as char));
    }
    out
}

/// Whether the program at the other end of a pipe may be sent anything.
pub fn is_discord(exe: &str) -> bool {
    let name = exe.rsplit(['\\', '/']).next().unwrap_or_default().to_ascii_lowercase();
    name.starts_with("discord") && name.ends_with(".exe")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct User {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
}
fn user(v: &Value) -> Option<User> {
    Some(User {
        id: v["id"].as_str()?.into(),
        username: v["username"].as_str().unwrap_or_default().into(),
        global_name: v["global_name"].as_str().map(Into::into),
        avatar: v["avatar"].as_str().map(Into::into),
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub user: User,
    /// The server nickname, or else the name of the account.
    pub name: String,
    /// Muted or deafened, by themselves or by the server.
    pub muted: bool,
    pub deafened: bool,
    /// Muted by this client only.
    pub local_mute: bool,
    pub volume: f32,
    pub speaking: bool,
}
fn person(v: &Value) -> Option<Person> {
    let u = user(&v["user"])?;
    let s = &v["voice_state"];
    let any = |a: &str, b: &str| s[a].as_bool() == Some(true) || s[b].as_bool() == Some(true);
    Some(Person {
        name: v["nick"].as_str().filter(|n| !n.is_empty()).or(u.global_name.as_deref()).unwrap_or(&u.username).into(),
        muted: any("mute", "self_mute") || s["suppress"].as_bool() == Some(true),
        deafened: any("deaf", "self_deaf"),
        local_mute: v["mute"].as_bool() == Some(true),
        volume: v["volume"].as_f64().unwrap_or(100.0) as f32,
        speaking: false,
        user: u,
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channel {
    pub id: String,
    pub guild_id: Option<String>,
    pub name: String,
    /// The name of the server, once the client has told it. Empty in a direct call.
    pub server: String,
    pub people: Vec<Person>,
}

/// Who hears you.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Choice {
    /// Every client keeps its own mode.
    #[default]
    Off,
    /// Nobody does.
    Silent,
    /// The client signed in as this user id.
    Live(String),
}

/// What has to outlive a crash. It holds no tokens.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    #[serde(default)]
    pub choice: Choice,
    /// The `mode` object each account had before it was first changed, by user id.
    #[serde(default)]
    pub own: BTreeMap<String, Value>,
}

impl Journal {
    /// An unreadable journal is an empty one.
    pub fn read(bytes: &[u8]) -> Journal {
        serde_json::from_slice(bytes).unwrap_or_default()
    }
    pub fn write(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }
}

/// The access token and the next refresh token from Discord's answer.
pub fn tokens(answer: &str) -> (Option<String>, Option<String>) {
    let v: Value = serde_json::from_str(answer).unwrap_or_default();
    let text = |k: &str| v[k].as_str().map(str::to_string);
    (text("access_token"), text("refresh_token"))
}

/// The number of the pipe.
pub type Key = u8;

pub enum Effect {
    Send(Key, Vec<u8>),
    /// A client said who it is. The host signs in with a stored token if it has one.
    Ready {
        key: Key,
        user: String,
    },
    /// The consent window was accepted. The host trades the code for a token.
    Code {
        key: Key,
        user: String,
        code: String,
    },
    /// Discord did not accept the token or the request to sign in.
    Refused {
        key: Key,
        user: String,
    },
    /// The stream on this pipe is over. The host closes it and reports whether the program still runs.
    Close(Key),
    /// Must be on disk before anything after it is sent.
    Save(Journal),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Auth {
    #[default]
    SignedOut,
    /// The consent window is open, or the token is on its way.
    SigningIn,
    SignedIn,
}

/// What a client does with your voice, as far as it has been read back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mic {
    Unknown,
    Changing,
    /// Voice activity.
    Open,
    /// Push to talk.
    Closed,
    /// The change did not read back.
    Failed,
}

struct Pending {
    want: &'static str,
    since: Instant,
    asked: Instant,
    set: String,
    get: String,
}

#[derive(Default)]
struct Client {
    decoder: Decoder,
    user: Option<User>,
    auth: Auth,
    /// The host has found that it cannot sign this client in by itself. Until then the client may be about to join in.
    settled: bool,
    /// The pipe broke while the program kept running, so its mode cannot be known or changed.
    lost: bool,
    mode: Option<Value>,
    pending: Option<Pending>,
    failed: Option<Instant>,
    asked: Option<Instant>,
    confirmed: Option<Instant>,
    muted: bool,
    deafened: bool,
    channel: Option<Channel>,
    /// The id and the name of the server of that channel.
    server: (String, String),
    speaking: BTreeSet<String>,
}
impl Client {
    fn id(&self) -> &str {
        self.user.as_ref().map_or("", |u| &u.id)
    }
    fn kind(&self) -> Option<&str> {
        self.mode.as_ref()?["type"].as_str()
    }
    fn mic(&self) -> Mic {
        match (&self.pending, self.failed, self.kind()) {
            _ if self.lost => Mic::Failed,
            // Stays marked through retries, until a change reads back.
            (_, Some(_), _) => Mic::Failed,
            (Some(_), ..) => Mic::Changing,
            (None, None, Some(VA)) => Mic::Open,
            (None, None, Some(PTT)) => Mic::Closed,
            _ => Mic::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClientView {
    pub key: Key,
    pub user: Option<User>,
    pub auth: Auth,
    pub mic: Mic,
    /// The one that was chosen.
    pub chosen: bool,
    pub muted: bool,
    pub deafened: bool,
    pub channel: Option<Channel>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub choice: Choice,
    pub clients: Vec<ClientView>,
    /// While switching is on, some client could not be silenced or cannot be controlled.
    pub unsafe_: bool,
}

#[derive(Default)]
pub struct State {
    client_id: String,
    /// Follow a mode changed by hand in Discord instead of changing it back.
    follow: bool,
    journal: Journal,
    clients: BTreeMap<Key, Client>,
    out: Vec<Effect>,
    nonce: u64,
}

impl State {
    pub fn new(client_id: &str, follow: bool, journal: Journal) -> State {
        State { client_id: client_id.into(), follow, journal, ..Default::default() }
    }
    pub fn choice(&self) -> &Choice {
        &self.journal.choice
    }

    fn send(&mut self, key: Key, cmd: &str, args: Value, evt: Option<&str>) -> String {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        let mut body = json!({"cmd": cmd, "args": args, "nonce": nonce});
        if let Some(evt) = evt {
            body["evt"] = evt.into();
        }
        self.out.push(Effect::Send(key, encode(FRAME, &body)));
        nonce
    }

    /// A pipe was opened.
    pub fn connected(&mut self, key: Key) {
        self.clients.insert(key, Client::default());
        self.out.push(Effect::Send(key, encode(HANDSHAKE, &json!({"v": 1, "client_id": self.client_id}))));
    }
    /// A pipe closed. While the program still runs it stays listed, as it may be on voice activity.
    pub fn lost(&mut self, key: Key, still_running: bool) {
        match self.clients.get_mut(&key) {
            Some(c) if still_running && c.auth == Auth::SignedIn => {
                (c.lost, c.pending, c.mode, c.channel) = (true, None, None, None);
            }
            _ => drop(self.clients.remove(&key)),
        }
    }

    /// Opens the consent window in one client.
    pub fn authorize(&mut self, key: Key, challenge: &str) {
        if !self.clients.get(&key).is_some_and(|c| c.auth == Auth::SignedOut && c.user.is_some()) {
            return;
        }
        let args = json!({"client_id": self.client_id, "scopes": SCOPES, "code_challenge": challenge, "code_challenge_method": "S256"});
        self.send(key, "AUTHORIZE", args, None);
        self.set_auth(key, Auth::SigningIn);
    }
    /// A token is being fetched, so this client is about to be controllable.
    pub fn signing_in(&mut self, key: Key) {
        self.set_auth(key, Auth::SigningIn);
    }
    /// There is no token for this client, or it did not work.
    pub fn sign_in_failed(&mut self, key: Key) {
        if let Some(c) = self.clients.get_mut(&key) {
            (c.auth, c.settled) = (Auth::SignedOut, true);
        }
    }
    fn set_auth(&mut self, key: Key, auth: Auth) {
        if let Some(c) = self.clients.get_mut(&key) {
            c.auth = auth;
        }
    }
    /// The token goes into one message and is not kept.
    pub fn authenticate(&mut self, key: Key, user: &str, access_token: &str) {
        if self.clients.get(&key).is_some_and(|c| c.id() == user) {
            self.send(key, "AUTHENTICATE", json!({"access_token": access_token}), None);
            self.set_auth(key, Auth::SigningIn);
        }
    }

    pub fn choose(&mut self, choice: Choice) {
        if self.journal.choice != choice {
            self.journal.choice = choice;
            self.out.push(Effect::Save(self.journal.clone()));
        }
        for c in self.clients.values_mut() {
            c.failed = None;
        }
    }
    /// The next client that is in a voice channel.
    pub fn next(&mut self) {
        let ids: Vec<&str> = self.clients.values().filter(|c| c.auth == Auth::SignedIn && !c.lost && c.channel.is_some()).map(Client::id).collect();
        let at = match &self.journal.choice {
            Choice::Live(id) => ids.iter().position(|i| i == id),
            _ => None,
        };
        if let Some(id) = ids.get(at.map_or(0, |i| (i + 1) % ids.len())) {
            let id = id.to_string();
            self.choose(Choice::Live(id));
        }
    }

    pub fn received(&mut self, key: Key, bytes: &[u8], now: Instant) {
        let Some(c) = self.clients.get_mut(&key) else { return };
        c.decoder.push(bytes);
        loop {
            let Some(c) = self.clients.get_mut(&key) else { return };
            match c.decoder.frame() {
                Ok(Some((FRAME, m))) => self.message(key, &m, now),
                Ok(Some((PING, m))) => self.out.push(Effect::Send(key, encode(PONG, &m))),
                Ok(Some((CLOSE, _))) | Err(()) => return self.out.push(Effect::Close(key)),
                Ok(Some(_)) => {}
                Ok(None) => return,
            }
        }
    }

    fn message(&mut self, key: Key, m: &Value, now: Instant) {
        let (cmd, evt, data) = (m["cmd"].as_str().unwrap_or_default(), m["evt"].as_str(), &m["data"]);
        let nonce = m["nonce"].as_str();
        let Some(c) = self.clients.get_mut(&key) else { return };
        let id = c.id().to_string();
        if evt == Some("ERROR") {
            if matches!(cmd, "AUTHORIZE" | "AUTHENTICATE") {
                (c.auth, c.settled) = (Auth::SignedOut, true);
                self.out.push(Effect::Refused { key, user: id });
            } else if c.pending.as_ref().is_some_and(|p| nonce == Some(&p.set)) {
                (c.pending, c.mode, c.failed) = (None, None, Some(now));
            }
            return;
        }
        match (cmd, evt) {
            ("DISPATCH", Some("READY")) => {
                let Some(u) = user(&data["user"]) else { return };
                let id = u.id.clone();
                c.user = Some(u);
                // The same account came back after its pipe broke.
                self.clients.retain(|_, c| !(c.lost && c.id() == id));
                self.out.push(Effect::Ready { key, user: id });
            }
            ("AUTHORIZE", _) => {
                if let Some(code) = data["code"].as_str() {
                    self.out.push(Effect::Code { key, user: id, code: code.into() });
                }
            }
            ("AUTHENTICATE", _) => {
                c.auth = Auth::SignedIn;
                c.asked = Some(now);
                self.send(key, "GET_VOICE_SETTINGS", json!({}), None);
                self.send(key, "GET_SELECTED_VOICE_CHANNEL", json!({}), None);
                for event in ["VOICE_SETTINGS_UPDATE", "VOICE_CHANNEL_SELECT"] {
                    self.send(key, "SUBSCRIBE", json!({}), Some(event));
                }
            }
            ("GET_VOICE_SETTINGS", _) => {
                flags(c, data);
                match &c.pending {
                    Some(p) if nonce == Some(&p.get) => {
                        if data["mode"]["type"].as_str() == Some(p.want) {
                            (c.pending, c.failed, c.confirmed) = (None, None, Some(now));
                            c.mode = Some(data["mode"].clone());
                        }
                    }
                    // Answers to older questions say nothing about the change under way.
                    Some(_) => {}
                    None => c.mode = data.get("mode").cloned(),
                }
            }
            ("DISPATCH", Some("VOICE_SETTINGS_UPDATE")) => {
                flags(c, data);
                if c.pending.is_none() && data["mode"]["type"].is_string() {
                    let before = c.kind().map(str::to_string);
                    c.mode = Some(data["mode"].clone());
                    let changed = before.is_some() && before.as_deref() != c.kind();
                    if changed && c.confirmed.is_none_or(|t| now.duration_since(t) >= SETTLE) {
                        self.by_hand(key);
                    }
                }
            }
            ("DISPATCH", Some("VOICE_CHANNEL_SELECT")) => {
                self.send(key, "GET_SELECTED_VOICE_CHANNEL", json!({}), None);
            }
            ("GET_SELECTED_VOICE_CHANNEL", _) => self.channel(key, data),
            ("GET_GUILD", _) => {
                if data["id"].as_str() == Some(&c.server.0) {
                    c.server.1 = data["name"].as_str().unwrap_or_default().into();
                }
            }
            ("DISPATCH", Some(event)) => {
                let Some(channel) = &mut c.channel else { return };
                match event {
                    "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => {
                        let Some(p) = person(data) else { return };
                        match channel.people.iter_mut().find(|o| o.user.id == p.user.id) {
                            Some(o) => *o = p,
                            None => channel.people.push(p),
                        }
                    }
                    "VOICE_STATE_DELETE" => {
                        let gone = data["user"]["id"].as_str().unwrap_or_default();
                        channel.people.retain(|p| p.user.id != gone);
                        c.speaking.remove(gone);
                    }
                    "SPEAKING_START" => drop(data["user_id"].as_str().map(|u| c.speaking.insert(u.into()))),
                    "SPEAKING_STOP" => drop(data["user_id"].as_str().map(|u| c.speaking.remove(u))),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn channel(&mut self, key: Key, data: &Value) {
        let Some(c) = self.clients.get_mut(&key) else { return };
        let new = data["id"].as_str().map(|id| Channel {
            id: id.into(),
            guild_id: data["guild_id"].as_str().map(Into::into),
            name: data["name"].as_str().unwrap_or_default().into(),
            server: String::new(),
            people: data["voice_states"].as_array().into_iter().flatten().filter_map(person).collect(),
        });
        let (old_id, new_id) = (c.channel.as_ref().map(|c| c.id.clone()), new.as_ref().map(|c| c.id.clone()));
        c.channel = new;
        if old_id == new_id {
            return;
        }
        c.speaking.clear();
        let guild = c.channel.as_ref().and_then(|c| c.guild_id.clone());
        if let Some(guild) = guild.filter(|g| *g != c.server.0) {
            c.server = (guild.clone(), String::new());
            self.send(key, "GET_GUILD", json!({"guild_id": guild}), None);
        }
        for (cmd, id) in [("UNSUBSCRIBE", &old_id), ("SUBSCRIBE", &new_id)] {
            let Some(id) = id else { continue };
            for event in PEOPLE_EVENTS {
                self.send(key, cmd, json!({"channel_id": id}), Some(event));
            }
        }
        // Whoever came or went before the subscriptions took hold.
        if new_id.is_some() {
            self.send(key, "GET_SELECTED_VOICE_CHANNEL", json!({}), None);
        }
    }

    /// The user changed a mode in Discord.
    fn by_hand(&mut self, key: Key) {
        if !self.follow || self.journal.choice == Choice::Off || self.clients.values().any(|c| c.pending.is_some()) {
            return;
        }
        let Some(c) = self.clients.get(&key) else { return };
        let chosen = self.live_key() == Some(key);
        match c.kind() {
            Some(VA) if !chosen => {
                let id = c.id().to_string();
                self.choose(Choice::Live(id));
            }
            Some(PTT) if chosen => self.choose(Choice::Silent),
            _ => {}
        }
    }

    fn live_key(&self) -> Option<Key> {
        let Choice::Live(id) = &self.journal.choice else { return None };
        let of = || self.clients.iter().filter(|(_, c)| c.auth == Auth::SignedIn && !c.lost && c.id() == id);
        of().find(|(_, c)| c.channel.is_some()).or_else(|| of().next()).map(|(k, _)| *k)
    }
    /// Every other client has read back as push to talk, so this one may open.
    fn others_closed(&self, live: Key) -> bool {
        self.clients.iter().filter(|(k, _)| **k != live).all(|(_, c)| match c.auth {
            Auth::SignedIn => !c.lost && c.pending.is_none() && c.kind() == Some(PTT),
            Auth::SigningIn => false,
            Auth::SignedOut => c.settled,
        })
    }

    /// Moves every client towards the choice, and hands out what has to be done.
    pub fn tick(&mut self, now: Instant) -> Vec<Effect> {
        for key in self.clients.keys().copied().collect::<Vec<_>>() {
            self.step(key, now);
        }
        std::mem::take(&mut self.out)
    }

    fn step(&mut self, key: Key, now: Instant) {
        let live = self.live_key();
        let open = live == Some(key) && self.others_closed(key);
        let off = self.journal.choice == Choice::Off;
        let Some(c) = self.clients.get_mut(&key) else { return };
        if c.auth != Auth::SignedIn || c.lost {
            return;
        }
        if c.pending.as_ref().is_some_and(|p| now.duration_since(p.since) >= DEADLINE) {
            (c.pending, c.mode, c.failed) = (None, None, Some(now));
        }
        let id = c.id().to_string();
        if !off && c.pending.is_none() && !self.journal.own.contains_key(&id) {
            if let Some(mode) = c.mode.as_ref().filter(|m| m["type"].is_string()) {
                self.journal.own.insert(id.clone(), mode.clone());
                self.out.push(Effect::Save(self.journal.clone()));
            }
        }
        let Some(own) = self.journal.own.get(&id) else {
            // Nothing may be changed before the client's own mode is known.
            if !off && c.pending.is_none() && c.asked.is_none_or(|t| now.duration_since(t) >= RETRY) {
                c.asked = Some(now);
                self.send(key, "GET_VOICE_SETTINGS", json!({}), None);
            }
            return;
        };
        let want = match (off, open) {
            (true, _) if own["type"].as_str() == Some(VA) => VA,
            (true, _) => PTT,
            (false, true) => VA,
            (false, false) => PTT,
        };
        match &c.pending {
            Some(p) if p.want == want => {
                if now.duration_since(p.asked) >= ASK_AGAIN {
                    let nonce = self.send(key, "GET_VOICE_SETTINGS", json!({}), None);
                    if let Some(p) = self.clients.get_mut(&key).and_then(|c| c.pending.as_mut()) {
                        (p.get, p.asked) = (nonce, now);
                    }
                }
            }
            None if c.kind() == Some(want) => {
                c.failed = None;
                if off {
                    self.journal.own.remove(&id);
                    self.out.push(Effect::Save(self.journal.clone()));
                }
            }
            None if c.failed.is_some_and(|t| now.duration_since(t) < RETRY) => {}
            _ => {
                let mut mode = own.clone();
                mode["type"] = want.into();
                // Discord's answer to a change can go missing, so the mode is read back instead.
                let set = self.send(key, "SET_VOICE_SETTINGS", json!({"mode": mode}), None);
                let get = self.send(key, "GET_VOICE_SETTINGS", json!({}), None);
                if let Some(c) = self.clients.get_mut(&key) {
                    c.pending = Some(Pending { want, since: now, asked: now, set, get });
                    c.mode = None;
                }
            }
        }
    }

    /// The tokens are gone, so no client is signed in any more. For after their own modes are back.
    pub fn forget_sign_ins(&mut self) {
        for c in self.clients.values_mut() {
            (c.auth, c.settled, c.lost, c.pending, c.mode, c.channel) = (Auth::SignedOut, true, false, None, None, None);
        }
    }

    /// Every reachable client has its own mode back. Used before closing the pipes.
    pub fn restored(&self) -> bool {
        self.clients.values().filter(|c| c.auth == Auth::SignedIn && !c.lost).all(|c| c.pending.is_none() && !self.journal.own.contains_key(c.id()))
    }

    pub fn view(&self) -> View {
        let live = self.live_key();
        let on = self.journal.choice != Choice::Off;
        let clients: Vec<ClientView> = self
            .clients
            .iter()
            .map(|(k, c)| {
                let mut channel = c.channel.clone();
                if let Some(channel) = &mut channel {
                    if channel.guild_id.as_deref() == Some(&c.server.0) {
                        channel.server = c.server.1.clone();
                    }
                    for p in &mut channel.people {
                        p.speaking = c.speaking.contains(&p.user.id);
                    }
                }
                ClientView { key: *k, user: c.user.clone(), auth: c.auth, mic: c.mic(), chosen: live == Some(*k), muted: c.muted, deafened: c.deafened, channel }
            })
            .collect();
        let unsafe_ = on && clients.iter().any(|c| c.mic == Mic::Failed || c.auth == Auth::SignedOut || (c.mic == Mic::Open && !c.chosen));
        View { choice: self.journal.choice.clone(), clients, unsafe_ }
    }
}

fn flags(c: &mut Client, settings: &Value) {
    if let Some(m) = settings["mute"].as_bool() {
        c.muted = m;
    }
    if let Some(d) = settings["deaf"].as_bool() {
        c.deafened = d;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Discord clients in memory. Each keeps a mode and answers what it is asked.
    struct World {
        state: State,
        now: Instant,
        modes: BTreeMap<Key, Value>,
        /// Clients that accept a change and do nothing.
        deaf: BTreeSet<Key>,
        silent: BTreeSet<Key>,
        saved: Journal,
        sent: Vec<(Key, String)>,
        /// After every change applied, how many clients were on voice activity.
        most_open: usize,
    }
    fn own(kind: &str) -> Value {
        json!({"type": kind, "threshold": -40.0, "shortcut": [], "delay": 20.0})
    }
    impl World {
        fn new(journal: Journal) -> World {
            World {
                saved: journal.clone(),
                state: State::new("1", true, journal),
                now: Instant::now(),
                modes: BTreeMap::new(),
                deaf: BTreeSet::new(),
                silent: BTreeSet::new(),
                sent: vec![],
                most_open: 0,
            }
        }
        fn dispatch(&mut self, key: Key, cmd: &str, evt: Option<&str>, nonce: Option<&str>, data: Value) {
            let bytes = encode(FRAME, &json!({"cmd": cmd, "evt": evt, "nonce": nonce, "data": data}));
            self.state.received(key, &bytes, self.now);
        }
        fn join(&mut self, key: Key, kind: &str) {
            self.modes.entry(key).or_insert_with(|| own(kind));
            self.state.connected(key);
            self.dispatch(key, "DISPATCH", Some("READY"), None, json!({"user": {"id": format!("u{key}"), "username": "n"}}));
            self.state.authenticate(key, &format!("u{key}"), "token");
            self.dispatch(key, "AUTHENTICATE", None, None, json!({}));
        }
        fn run(&mut self, steps: usize) {
            for _ in 0..steps {
                for e in self.state.tick(self.now) {
                    match e {
                        Effect::Save(j) => self.saved = j,
                        Effect::Send(key, bytes) => self.answer(key, &bytes),
                        _ => {}
                    }
                }
                self.now += Duration::from_millis(300);
            }
        }
        fn answer(&mut self, key: Key, bytes: &[u8]) {
            let mut d = Decoder::default();
            d.push(bytes);
            let (_, m) = d.frame().unwrap().unwrap();
            let (cmd, nonce) = (m["cmd"].as_str().unwrap_or_default().to_string(), m["nonce"].as_str().map(str::to_string));
            self.sent.push((key, cmd.clone()));
            if self.silent.contains(&key) {
                return;
            }
            match cmd.as_str() {
                "SET_VOICE_SETTINGS" => {
                    assert!(m["args"].get("mute").is_none(), "never mutes");
                    assert!(self.saved.own.contains_key(&format!("u{key}")), "own mode saved first");
                    if !self.deaf.contains(&key) {
                        self.modes.insert(key, m["args"]["mode"].clone());
                        self.most_open = self.most_open.max(self.open().len());
                    }
                }
                "GET_VOICE_SETTINGS" => {
                    let data = json!({"mode": self.modes[&key], "mute": false, "deaf": false});
                    self.dispatch(key, &cmd, None, nonce.as_deref(), data);
                }
                _ => {}
            }
        }
        fn open(&self) -> Vec<Key> {
            self.modes.iter().filter(|(_, m)| m["type"] == VA).map(|(k, _)| *k).collect()
        }
        fn live(&mut self, key: Key) {
            self.state.choose(Choice::Live(format!("u{key}")));
        }
        fn three() -> World {
            let mut w = World::new(Journal::default());
            (0..3).for_each(|k| w.join(k, VA));
            w.run(2);
            w
        }
    }

    #[test]
    fn nothing_changes_until_something_is_chosen() {
        let w = World::three();
        assert_eq!(w.open(), [0, 1, 2]);
        assert!(!w.sent.iter().any(|(_, c)| c == "SET_VOICE_SETTINGS"));
        assert!(!w.state.view().unsafe_ && w.saved.own.is_empty());
    }
    #[test]
    fn one_is_live_and_never_two_on_the_way() {
        let mut w = World::three();
        w.live(1);
        w.run(5);
        assert_eq!(w.open(), [1]);
        assert_eq!(w.modes[&0], json!({"type": PTT, "threshold": -40.0, "shortcut": [], "delay": 20.0}));
        // Only the starting state had several open.
        w.most_open = 0;
        for k in [2, 0, 1, 2] {
            w.live(k);
            w.run(1);
        }
        w.run(5);
        assert_eq!((w.open(), w.most_open), (vec![2], 1));
        assert!(!w.state.view().unsafe_);
    }
    #[test]
    fn a_client_that_cannot_be_closed_keeps_the_others_closed() {
        let mut w = World::three();
        w.deaf.insert(0);
        w.live(1);
        w.run(30);
        assert_eq!(w.open(), [0]);
        assert!(w.state.view().unsafe_);
        w.deaf.clear();
        w.run(30);
        assert_eq!(w.open(), [1]);
    }
    #[test]
    fn a_newcomer_is_closed_before_the_live_one_reopens() {
        let mut w = World::three();
        w.live(1);
        w.run(5);
        w.join(3, VA);
        w.run(8);
        assert_eq!(w.open(), [1]);
        assert_eq!(w.saved.own["u3"]["type"], VA);
    }
    #[test]
    fn a_client_that_is_still_saying_hello_keeps_the_live_one_closed() {
        let mut w = World::three();
        w.live(1);
        w.run(5);
        w.state.connected(3);
        w.run(5);
        assert_eq!(w.modes[&1]["type"], PTT);
        w.dispatch(3, "DISPATCH", Some("READY"), None, json!({"user": {"id": "u3"}}));
        w.run(5);
        assert_eq!(w.modes[&1]["type"], PTT);
        w.state.sign_in_failed(3);
        w.run(5);
        assert_eq!(w.modes[&1]["type"], VA);
        assert!(w.state.view().unsafe_);
    }
    #[test]
    fn a_broken_pipe_of_a_running_client_closes_the_live_one() {
        let mut w = World::three();
        w.live(1);
        w.run(5);
        w.state.lost(0, true);
        w.run(5);
        assert_eq!(w.modes[&1]["type"], PTT);
        assert!(w.state.view().unsafe_);
        w.state.lost(0, false);
        w.run(5);
        assert_eq!(w.modes[&1]["type"], VA);
    }
    #[test]
    fn switching_off_gives_every_client_its_own_mode_back() {
        let mut w = World::new(Journal::default());
        w.join(0, VA);
        w.join(1, PTT);
        w.run(2);
        w.live(1);
        w.run(5);
        assert_eq!(w.open(), [1]);
        w.state.choose(Choice::Off);
        w.run(5);
        assert_eq!((w.open(), &w.modes[&1]), (vec![0], &own(PTT)));
        assert!(w.state.restored() && w.saved.own.is_empty());
    }
    #[test]
    fn after_a_crash_the_saved_mode_wins_over_what_is_read() {
        let mut journal = Journal::default();
        journal.own.insert("u0".into(), own(VA));
        let mut w = World::new(journal);
        // Discord brought the old app's push to talk back.
        w.modes.insert(0, own(PTT));
        w.join(0, PTT);
        w.run(5);
        assert_eq!(w.open(), [0]);
        assert!(w.saved.own.is_empty());
    }
    #[test]
    fn after_a_crash_the_choice_is_taken_up_again() {
        let mut journal = Journal { choice: Choice::Live("u1".into()), ..Default::default() };
        journal.own.insert("u0".into(), own(VA));
        let mut w = World::new(journal);
        w.join(0, VA);
        w.join(1, VA);
        w.run(5);
        assert_eq!(w.open(), [1]);
    }
    #[test]
    fn a_client_that_stops_answering_is_marked() {
        let mut w = World::three();
        w.silent.insert(2);
        w.live(0);
        w.run(15);
        assert_eq!(w.state.view().clients[2].mic, Mic::Failed);
        assert_eq!(w.modes[&0]["type"], PTT);
    }
    #[test]
    fn a_change_by_hand_is_followed() {
        let mut w = World::three();
        w.live(0);
        w.run(10);
        w.modes.insert(2, own(VA));
        let data = json!({"mode": own(VA)});
        w.dispatch(2, "DISPATCH", Some("VOICE_SETTINGS_UPDATE"), None, data);
        w.run(5);
        assert_eq!((w.state.choice(), w.open()), (&Choice::Live("u2".into()), vec![2]));
    }
    #[test]
    fn people_come_speak_and_go() {
        let mut w = World::new(Journal::default());
        w.join(0, VA);
        w.run(1);
        let one = json!({"nick": "Nick", "volume": 80, "voice_state": {"self_mute": true}, "user": {"id": "9", "username": "name"}});
        w.dispatch(0, "GET_SELECTED_VOICE_CHANNEL", None, None, json!({"id": "c", "name": "General", "voice_states": [one]}));
        w.dispatch(0, "DISPATCH", Some("SPEAKING_START"), None, json!({"user_id": "9"}));
        let people = |w: &World| w.state.view().clients[0].channel.clone().unwrap().people;
        let p = &people(&w)[0];
        assert_eq!((p.name.as_str(), p.muted, p.deafened, p.speaking, p.volume), ("Nick", true, false, true, 80.0));
        w.dispatch(0, "DISPATCH", Some("VOICE_STATE_DELETE"), None, json!({"user": {"id": "9"}}));
        assert!(people(&w).is_empty());
        w.dispatch(0, "GET_SELECTED_VOICE_CHANNEL", None, None, Value::Null);
        assert!(w.state.view().clients[0].channel.is_none());
    }
    #[test]
    fn frames_arrive_in_pieces() {
        let bytes = [encode(PING, &json!({"a": 1})), encode(FRAME, &json!({}))].concat();
        let mut d = Decoder::default();
        let mut got = vec![];
        for b in bytes {
            d.push(&[b]);
            got.extend(d.frame().unwrap());
        }
        assert_eq!(got, [(PING, json!({"a": 1})), (FRAME, json!({}))]);
        d.push(&[1, 0, 0, 0, 255, 255, 255, 255]);
        assert_eq!(d.frame(), Err(()));
    }
    #[test]
    fn pkce_and_exe_names() {
        assert_eq!(base64url(b"Ma"), "TWE");
        assert_eq!(base64url(&[0xfb, 0xff, 0xfe]), "-__-");
        assert!(is_discord(r"C:\a\DiscordCanary.exe") && is_discord("Discord.exe"));
        assert!(!is_discord(r"C:\discord\evil.exe"));
    }
}
