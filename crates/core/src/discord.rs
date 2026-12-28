//! Discord's local RPC: framing, messages, what each client shows, and who hears you. Nothing here opens a pipe.
//!
//! Switching never mutes. Clients that are not live are set to push to talk, which nobody presses, and the live one to
//! voice activity. Each client's own mode is written to the journal before the first change and put back afterwards.
use serde::{Deserialize, Serialize};
/// For whoever builds messages in a test without depending on serde_json.
pub use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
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
/// Dragging a volume slider asks far more often than Discord needs to hear.
const VOLUME_EVERY: Duration = Duration::from_millis(100);
/// The pictures of a long list of servers are asked for one at a time.
const PICTURE_EVERY: Duration = Duration::from_millis(50);
/// More of anything than this, or longer names, is not taken from a client.
const PEOPLE: usize = 100;
const SERVERS: usize = 200;
const ROOMS: usize = 200;
const NAME: usize = 100;
/// The only place pictures are loaded from.
pub const PICTURES: &str = "https://cdn.discordapp.com/";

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

/// An id of Discord's. They go into messages and addresses, so nothing but digits will do.
fn snowflake(v: &str) -> Option<&str> {
    (!v.is_empty() && v.len() <= 24 && v.bytes().all(|b| b.is_ascii_digit())).then_some(v)
}
fn snow(v: &Value) -> Option<String> {
    v.as_str().and_then(snowflake).map(Into::into)
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().chars().filter(|c| !c.is_control()).take(NAME).collect()
}
fn picture(v: &Value) -> Option<String> {
    v.as_str().filter(|a| a.starts_with(PICTURES) && a.len() <= 256).map(Into::into)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct User {
    pub id: String,
    pub username: String,
    pub global_name: Option<String>,
    pub avatar: Option<String>,
}
impl User {
    /// The address of the picture, or of the one Discord gives to accounts without.
    pub fn picture(&self) -> String {
        match &self.avatar {
            Some(a) => format!("https://cdn.discordapp.com/avatars/{}/{a}.png?size=64", self.id),
            None => format!("https://cdn.discordapp.com/embed/avatars/{}.png", (self.id.parse::<u64>().unwrap_or_default() >> 22) % 6),
        }
    }
}
fn user(v: &Value) -> Option<User> {
    Some(User {
        id: snow(&v["id"])?,
        username: text(&v["username"]),
        global_name: Some(text(&v["global_name"])).filter(|n| !n.is_empty()),
        avatar: v["avatar"].as_str().filter(|a| a.len() <= 64 && a.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).map(Into::into),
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
        name: Some(text(&v["nick"])).filter(|n| !n.is_empty()).or_else(|| u.global_name.clone()).unwrap_or_else(|| u.username.clone()),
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
    /// The address of the picture of the server.
    pub server_icon: Option<String>,
    pub people: Vec<Person>,
}

/// A server of the account, for the list to join from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}
/// A voice channel of the server that is looked at.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    pub id: String,
    pub name: String,
}

/// What the user asks one client to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Mute(bool),
    Deafen(bool),
    Leave,
    Join(String),
    /// The servers, or with an id the voice channels of that one.
    Browse(Option<String>),
    /// Only for this client, by user id.
    MutePerson(String, bool),
    /// 0 to 200, by user id.
    Volume(String, f32),
}

/// Who hears you.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Choice {
    /// Every client keeps its own mode.
    #[default]
    Off,
    /// Nobody does.
    Silent,
    /// The client with this name, see `Client::name`.
    Live(String),
}

/// What has to outlive a crash. It holds no tokens.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    #[serde(default)]
    pub choice: Choice,
    /// The `mode` object each client had before it was first changed, by `Client::name`.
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
    /// Which Discord it is, such as `discordcanary`.
    program: String,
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
    speaking: BTreeSet<String>,
    /// The full path of the program.
    exe: String,
    ping: Option<u32>,
    servers: Vec<Server>,
    /// The name and picture of each server it has told about, by id.
    guilds: BTreeMap<String, (String, Option<String>)>,
    /// Servers whose pictures are still to be asked for.
    unpictured: VecDeque<String>,
    rooms: Option<(String, Vec<Room>)>,
    /// The question about the voice channels of a server, and which server.
    browsing: Option<(String, String)>,
    /// The question that reads back a mute or deafen. It says nothing about the mode.
    reading: Option<String>,
    /// Volumes still to be sent, by user id.
    volumes: BTreeMap<String, f32>,
    volume_sent: Option<Instant>,
    picture_asked: Option<Instant>,
}
impl Client {
    fn id(&self) -> &str {
        self.user.as_ref().map_or("", |u| &u.id)
    }
    /// The same after a restart. One account may be in several programs, each with its own mode.
    fn name(&self) -> String {
        format!("{}@{}", self.id(), self.program)
    }
    /// Drops what only a signed-in pipe can keep up to date.
    fn forget(&mut self) {
        (self.pending, self.mode, self.channel, self.ping, self.rooms, self.browsing, self.reading) = (None, None, None, None, None, None, None);
        self.servers.clear();
        self.guilds.clear();
        self.unpictured.clear();
        self.volumes.clear();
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
    /// What `Choice::Live` calls it.
    pub name: String,
    /// Such as `discordcanary`, and the full path of it, whose icon tells the clients apart.
    pub program: String,
    pub exe: String,
    pub user: Option<User>,
    pub auth: Auth,
    pub mic: Mic,
    /// The one that was chosen.
    pub chosen: bool,
    pub muted: bool,
    pub deafened: bool,
    pub channel: Option<Channel>,
    /// Milliseconds to the voice server.
    pub ping: Option<u32>,
    pub servers: Vec<Server>,
    /// The server that is looked at and its voice channels.
    pub rooms: Option<(String, Vec<Room>)>,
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
    pub fn connected(&mut self, key: Key, program: &str, exe: &str) {
        self.clients.insert(key, Client { program: program.into(), exe: exe.into(), ..Default::default() });
        self.out.push(Effect::Send(key, encode(HANDSHAKE, &json!({"v": 1, "client_id": self.client_id}))));
    }
    /// A pipe closed. While the program still runs it stays listed, as it may be on voice activity.
    pub fn lost(&mut self, key: Key, still_running: bool) {
        match self.clients.get_mut(&key) {
            Some(c) if still_running && c.auth == Auth::SignedIn => {
                c.lost = true;
                c.forget();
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

    /// The clients of this account that nobody has signed in.
    pub fn signed_out(&self, user: &str) -> Vec<Key> {
        self.clients.iter().filter(|(_, c)| c.auth == Auth::SignedOut && c.id() == user).map(|(k, _)| *k).collect()
    }

    /// Something the user wants one client to do. Nothing else ever mutes, deafens or moves anyone.
    pub fn ask(&mut self, key: Key, ask: Ask) {
        let Some(c) = self.clients.get_mut(&key).filter(|c| c.auth == Auth::SignedIn && !c.lost) else { return };
        match ask {
            Ask::Mute(mute) => {
                // Unmuting undeafens, as it does in Discord.
                let args = if !mute && c.deafened { json!({"mute": false, "deaf": false}) } else { json!({"mute": mute}) };
                self.set_voice(key, args);
            }
            Ask::Deafen(deaf) => self.set_voice(key, json!({"deaf": deaf})),
            Ask::Leave => drop(self.send(key, "SELECT_VOICE_CHANNEL", json!({"channel_id": null}), None)),
            Ask::Join(channel) => {
                if snowflake(&channel).is_some() {
                    // Discord refuses to move somebody who is in a call without force, and moving is what was asked.
                    let force = c.channel.is_some();
                    self.send(key, "SELECT_VOICE_CHANNEL", json!({"channel_id": channel, "force": force}), None);
                }
            }
            Ask::Browse(None) => drop(self.send(key, "GET_GUILDS", json!({}), None)),
            Ask::Browse(Some(guild)) => {
                if snowflake(&guild).is_some() {
                    let nonce = self.send(key, "GET_CHANNELS", json!({"guild_id": guild}), None);
                    if let Some(c) = self.clients.get_mut(&key) {
                        c.browsing = Some((nonce, guild));
                    }
                }
            }
            Ask::MutePerson(user, mute) => {
                if snowflake(&user).is_none() {
                    return;
                }
                // Shown at once. A refusal reads the channel again.
                if let Some(p) = c.channel.iter_mut().flat_map(|c| &mut c.people).find(|p| p.user.id == user) {
                    p.local_mute = mute;
                }
                self.send(key, "SET_USER_VOICE_SETTINGS", json!({"user_id": user, "mute": mute}), None);
            }
            Ask::Volume(user, volume) => {
                if snowflake(&user).is_none() || !volume.is_finite() {
                    return;
                }
                let volume = volume.clamp(0.0, 200.0).round();
                // Only people who are there, which also bounds what waits to be sent.
                if let Some(p) = c.channel.iter_mut().flat_map(|c| &mut c.people).find(|p| p.user.id == user) {
                    p.volume = volume;
                    c.volumes.insert(user, volume);
                }
            }
        }
    }
    /// Discord's answer to a change can go missing, so it is read back.
    fn set_voice(&mut self, key: Key, args: Value) {
        self.send(key, "SET_VOICE_SETTINGS", args, None);
        let nonce = self.send(key, "GET_VOICE_SETTINGS", json!({}), None);
        if let Some(c) = self.clients.get_mut(&key) {
            c.reading = Some(nonce);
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
        let names: Vec<String> = self.clients.values().filter(|c| c.auth == Auth::SignedIn && !c.lost && c.channel.is_some()).map(Client::name).collect();
        let at = match &self.journal.choice {
            Choice::Live(name) => names.iter().position(|n| n == name),
            _ => None,
        };
        if let Some(name) = names.get(at.map_or(0, |i| (i + 1) % names.len())) {
            self.choose(Choice::Live(name.clone()));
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
            } else if cmd == "SET_USER_VOICE_SETTINGS" {
                self.send(key, "GET_SELECTED_VOICE_CHANNEL", json!({}), None);
            }
            return;
        }
        match (cmd, evt) {
            ("DISPATCH", Some("READY")) => {
                let Some(u) = user(&data["user"]) else { return };
                let id = u.id.clone();
                c.user = Some(u);
                let name = c.name();
                // The same client came back after its pipe broke.
                self.clients.retain(|_, c| !(c.lost && c.name() == name));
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
                for event in ["VOICE_SETTINGS_UPDATE", "VOICE_CHANNEL_SELECT", "VOICE_CONNECTION_STATUS"] {
                    self.send(key, "SUBSCRIBE", json!({}), Some(event));
                }
            }
            ("GET_VOICE_SETTINGS", _) => {
                flags(c, data);
                if nonce.is_some() && nonce == c.reading.as_deref() {
                    c.reading = None;
                    return;
                }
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
            ("SET_VOICE_SETTINGS", _) => flags(c, data),
            ("DISPATCH", Some("VOICE_CONNECTION_STATUS")) => {
                if data["state"].as_str().is_some_and(|s| s.ends_with("DISCONNECTED") || s == "NO_ROUTE") {
                    c.ping = None;
                } else if let Some(ms) = data["last_ping"].as_f64().or_else(|| data["average_ping"].as_f64()).filter(|ms| *ms > 0.0) {
                    c.ping = Some(ms.min(99_999.0).round() as u32);
                }
            }
            ("GET_GUILD", _) => {
                let Some(guild) = snow(&data["id"]) else { return };
                // Only servers that were asked about are kept.
                let room = c.guilds.len() < 2 * SERVERS || c.guilds.contains_key(&guild);
                if room && c.channel.as_ref().and_then(|c| c.guild_id.as_ref()) == Some(&guild) || room && c.servers.iter().any(|s| s.id == guild) {
                    c.guilds.insert(guild, (text(&data["name"]), picture(&data["icon_url"])));
                }
            }
            ("GET_GUILDS", _) => {
                let Some(list) = data["guilds"].as_array() else { return };
                c.servers = list.iter().filter_map(|g| Some(Server { id: snow(&g["id"])?, name: text(&g["name"]), icon: picture(&g["icon_url"]) })).take(SERVERS).collect();
                c.unpictured = c.servers.iter().filter(|s| s.icon.is_none() && !c.guilds.contains_key(&s.id)).map(|s| s.id.clone()).collect();
            }
            ("GET_CHANNELS", _) => {
                let Some((_, guild)) = c.browsing.take_if(|(asked, _)| nonce == Some(asked)) else { return };
                let mut voice: Vec<&Value> = data["channels"].as_array().into_iter().flatten().filter(|r| matches!(r["type"].as_u64(), Some(2 | 13))).collect();
                // Stable, so without positions Discord's order stays.
                voice.sort_by_key(|r| r["position"].as_i64().unwrap_or_default());
                c.rooms = Some((guild, voice.iter().filter_map(|r| Some(Room { id: snow(&r["id"])?, name: text(&r["name"]) })).take(ROOMS).collect()));
            }
            ("DISPATCH", Some(event)) => {
                let Some(channel) = &mut c.channel else { return };
                match event {
                    "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => {
                        let Some(p) = person(data) else { return };
                        let room = channel.people.len() < PEOPLE;
                        match channel.people.iter_mut().find(|o| o.user.id == p.user.id) {
                            Some(o) => *o = p,
                            None if room => channel.people.push(p),
                            None => {}
                        }
                    }
                    "VOICE_STATE_DELETE" => {
                        let gone = data["user"]["id"].as_str().unwrap_or_default();
                        channel.people.retain(|p| p.user.id != gone);
                        c.speaking.remove(gone);
                    }
                    "SPEAKING_START" => {
                        if let Some(u) = snow(&data["user_id"]).filter(|_| c.speaking.len() < PEOPLE) {
                            c.speaking.insert(u);
                        }
                    }
                    "SPEAKING_STOP" => drop(data["user_id"].as_str().map(|u| c.speaking.remove(u))),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn channel(&mut self, key: Key, data: &Value) {
        let Some(c) = self.clients.get_mut(&key) else { return };
        let new = snow(&data["id"]).map(|channel| Channel {
            id: channel,
            guild_id: snow(&data["guild_id"]),
            name: text(&data["name"]),
            server: String::new(),
            server_icon: None,
            people: data["voice_states"].as_array().into_iter().flatten().filter_map(person).take(PEOPLE).collect(),
        });
        let (old_id, new_id) = (c.channel.as_ref().map(|c| c.id.clone()), new.as_ref().map(|c| c.id.clone()));
        c.channel = new;
        if old_id == new_id {
            return;
        }
        c.speaking.clear();
        c.volumes.clear();
        if c.channel.is_none() {
            c.ping = None;
        }
        if let Some(guild) = c.channel.as_ref().and_then(|c| c.guild_id.clone()) {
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
                let name = c.name();
                self.choose(Choice::Live(name));
            }
            Some(PTT) if chosen => self.choose(Choice::Silent),
            _ => {}
        }
    }

    fn live_key(&self) -> Option<Key> {
        let Choice::Live(name) = &self.journal.choice else { return None };
        let of = || self.clients.iter().filter(|(_, c)| c.auth == Auth::SignedIn && !c.lost && c.name() == *name);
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
        self.paced(key, now);
        let Some(c) = self.clients.get_mut(&key) else { return };
        if c.pending.as_ref().is_some_and(|p| now.duration_since(p.since) >= DEADLINE) {
            (c.pending, c.mode, c.failed) = (None, None, Some(now));
        }
        let name = c.name();
        if !off && c.pending.is_none() && !self.journal.own.contains_key(&name) {
            if let Some(mode) = c.mode.as_ref().filter(|m| m["type"].is_string()) {
                self.journal.own.insert(name.clone(), mode.clone());
                self.out.push(Effect::Save(self.journal.clone()));
            }
        }
        let Some(own) = self.journal.own.get(&name) else {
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
                    self.journal.own.remove(&name);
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

    /// Sends what may only go out so often.
    fn paced(&mut self, key: Key, now: Instant) {
        let Some(c) = self.clients.get_mut(&key) else { return };
        let due = |last: Option<Instant>, every| last.is_none_or(|t| now.duration_since(t) >= every);
        let volume = due(c.volume_sent, VOLUME_EVERY).then(|| c.volumes.pop_first()).flatten();
        let guild = due(c.picture_asked, PICTURE_EVERY).then(|| c.unpictured.pop_front()).flatten();
        if volume.is_some() {
            c.volume_sent = Some(now);
        }
        if guild.is_some() {
            c.picture_asked = Some(now);
        }
        if let Some((user, volume)) = volume {
            // Discord takes whole numbers.
            self.send(key, "SET_USER_VOICE_SETTINGS", json!({"user_id": user, "volume": volume as u32}), None);
        }
        if let Some(guild) = guild {
            self.send(key, "GET_GUILD", json!({"guild_id": guild}), None);
        }
    }

    /// The tokens are gone, so no client is signed in any more. For after their own modes are back.
    pub fn forget_sign_ins(&mut self) {
        for c in self.clients.values_mut() {
            (c.auth, c.settled, c.lost) = (Auth::SignedOut, true, false);
            c.forget();
        }
    }

    /// Every reachable client has its own mode back. Used before closing the pipes.
    pub fn restored(&self) -> bool {
        self.clients.values().filter(|c| c.auth == Auth::SignedIn && !c.lost).all(|c| c.pending.is_none() && !self.journal.own.contains_key(&c.name()))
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
                    if let Some((name, icon)) = channel.guild_id.as_ref().and_then(|g| c.guilds.get(g)) {
                        (channel.server, channel.server_icon) = (name.clone(), icon.clone());
                    }
                    for p in &mut channel.people {
                        p.speaking = c.speaking.contains(&p.user.id);
                    }
                }
                ClientView {
                    key: *k,
                    name: c.name(),
                    program: c.program.clone(),
                    exe: c.exe.clone(),
                    ping: c.ping,
                    servers: c.servers.iter().map(|s| Server { icon: s.icon.clone().or_else(|| c.guilds.get(&s.id)?.1.clone()), ..s.clone() }).collect(),
                    rooms: c.rooms.clone(),
                    user: c.user.clone(),
                    auth: c.auth,
                    mic: c.mic(),
                    chosen: live == Some(*k),
                    muted: c.muted,
                    deafened: c.deafened,
                    channel,
                }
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
        /// Set where the user asks for a mute. Switching never does.
        may_mute: bool,
        messages: Vec<Value>,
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
                may_mute: false,
                messages: vec![],
            }
        }
        fn dispatch(&mut self, key: Key, cmd: &str, evt: Option<&str>, nonce: Option<&str>, data: Value) {
            let bytes = encode(FRAME, &json!({"cmd": cmd, "evt": evt, "nonce": nonce, "data": data}));
            self.state.received(key, &bytes, self.now);
        }
        fn join(&mut self, key: Key, kind: &str) {
            self.join_as(key, kind, &format!("10{key}"), "discord");
        }
        fn join_as(&mut self, key: Key, kind: &str, user: &str, program: &str) {
            self.modes.entry(key).or_insert_with(|| own(kind));
            self.state.connected(key, program, "");
            self.dispatch(key, "DISPATCH", Some("READY"), None, json!({"user": {"id": user, "username": "n"}}));
            self.state.authenticate(key, user, "token");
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
            self.messages.push(m.clone());
            if self.silent.contains(&key) {
                return;
            }
            match cmd.as_str() {
                "SET_VOICE_SETTINGS" => {
                    if m["args"].get("mode").is_none() {
                        assert!(self.may_mute, "never mutes");
                        return;
                    }
                    assert!(m["args"].get("mute").is_none(), "never mutes");
                    assert!(self.saved.own.contains_key(&self.state.clients[&key].name()), "own mode saved first");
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
            self.state.choose(Choice::Live(self.state.clients[&key].name()));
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
        assert_eq!(w.saved.own["103@discord"]["type"], VA);
    }
    #[test]
    fn a_client_that_is_still_saying_hello_keeps_the_live_one_closed() {
        let mut w = World::three();
        w.live(1);
        w.run(5);
        w.state.connected(3, "discord", "");
        w.run(5);
        assert_eq!(w.modes[&1]["type"], PTT);
        w.dispatch(3, "DISPATCH", Some("READY"), None, json!({"user": {"id": "103"}}));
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
    fn one_account_in_two_programs_keeps_two_modes() {
        let mut w = World::new(Journal::default());
        w.join_as(0, PTT, "7", "discord");
        w.join_as(1, VA, "7", "discordcanary");
        w.run(4);
        for live in [0, 1] {
            w.live(live);
            w.run(12);
            assert_eq!(w.open(), [live]);
            let chosen: Vec<Key> = w.state.view().clients.iter().filter(|c| c.chosen).map(|c| c.key).collect();
            assert_eq!(chosen, [live]);
        }
        w.state.choose(Choice::Off);
        w.run(12);
        assert!(w.state.restored() && w.saved.own.is_empty());
        assert_eq!(w.modes, [(0, own(PTT)), (1, own(VA))].into());
        assert_eq!(w.most_open, 1);
    }
    #[test]
    fn after_a_crash_the_saved_mode_wins_over_what_is_read() {
        let mut journal = Journal::default();
        journal.own.insert("100@discord".into(), own(VA));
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
        let mut journal = Journal { choice: Choice::Live("101@discord".into()), ..Default::default() };
        journal.own.insert("100@discord".into(), own(VA));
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
        assert_eq!((w.state.choice(), w.open()), (&Choice::Live("102@discord".into()), vec![2]));
    }
    #[test]
    fn people_come_speak_and_go() {
        let mut w = World::new(Journal::default());
        w.join(0, VA);
        w.run(1);
        let one = json!({"nick": "Nick", "volume": 80, "voice_state": {"self_mute": true}, "user": {"id": "9", "username": "name"}});
        w.dispatch(0, "GET_SELECTED_VOICE_CHANNEL", None, None, json!({"id": "8", "name": "General", "voice_states": [one]}));
        w.dispatch(0, "DISPATCH", Some("SPEAKING_START"), None, json!({"user_id": "9"}));
        let people = |w: &World| w.state.view().clients[0].channel.clone().unwrap().people;
        let p = &people(&w)[0];
        assert_eq!((p.name.as_str(), p.muted, p.deafened, p.speaking, p.volume), ("Nick", true, false, true, 80.0));
        w.dispatch(0, "DISPATCH", Some("VOICE_STATE_DELETE"), None, json!({"user": {"id": "9"}}));
        assert!(people(&w).is_empty());
        w.dispatch(0, "GET_SELECTED_VOICE_CHANNEL", None, None, Value::Null);
        assert!(w.state.view().clients[0].channel.is_none());
    }
    /// What the client was sent since the last look, without the reading back.
    fn told(w: &mut World) -> Vec<(String, Value)> {
        w.run(1);
        let told = w.messages.drain(..).map(|m| (m["cmd"].as_str().unwrap_or_default().to_string(), m["args"].clone()));
        told.filter(|(c, _)| c != "GET_VOICE_SETTINGS").collect()
    }
    /// One client in channel 8 of server 5, with one other person.
    fn in_a_call() -> World {
        let mut w = World::new(Journal::default());
        w.join(0, VA);
        w.run(1);
        let one = json!({"nick": "Nick", "user": {"id": "9", "username": "name"}, "voice_state": {}});
        w.dispatch(0, "GET_SELECTED_VOICE_CHANNEL", None, None, json!({"id": "8", "guild_id": "5", "name": "General", "voice_states": [one]}));
        w.run(1);
        w.messages.clear();
        w
    }
    #[test]
    fn only_an_ask_mutes_and_unmuting_undeafens() {
        let mut w = in_a_call();
        w.may_mute = true;
        w.state.ask(0, Ask::Mute(true));
        assert_eq!(told(&mut w), [("SET_VOICE_SETTINGS".into(), json!({"mute": true}))]);
        w.state.ask(0, Ask::Deafen(true));
        assert_eq!(told(&mut w), [("SET_VOICE_SETTINGS".into(), json!({"deaf": true}))]);
        w.dispatch(0, "DISPATCH", Some("VOICE_SETTINGS_UPDATE"), None, json!({"mute": true, "deaf": true}));
        w.state.ask(0, Ask::Mute(false));
        assert_eq!(told(&mut w), [("SET_VOICE_SETTINGS".into(), json!({"mute": false, "deaf": false}))]);
    }
    #[test]
    fn a_mute_leaves_switching_alone() {
        let mut w = World::three();
        w.live(1);
        w.may_mute = true;
        w.run(1);
        w.state.ask(1, Ask::Mute(true));
        w.run(8);
        assert_eq!((w.open(), w.state.choice()), (vec![1], &Choice::Live("101@discord".into())));
        assert!(!w.state.view().unsafe_ && !w.saved.write().windows(6).any(|b| b == br#""mute""#));
    }
    #[test]
    fn leaving_and_joining() {
        let mut w = in_a_call();
        w.state.ask(0, Ask::Leave);
        w.state.ask(0, Ask::Join("12".into()));
        w.state.ask(0, Ask::Join("12a".into()));
        let select = |args| ("SELECT_VOICE_CHANNEL".to_string(), args);
        assert_eq!(told(&mut w), [select(json!({"channel_id": null})), select(json!({"channel_id": "12", "force": true}))]);
        w.dispatch(0, "GET_SELECTED_VOICE_CHANNEL", None, None, Value::Null);
        told(&mut w);
        w.state.ask(0, Ask::Join("12".into()));
        assert_eq!(told(&mut w), [select(json!({"channel_id": "12", "force": false}))]);
    }
    #[test]
    fn volumes_are_clamped_paced_and_the_last_one_arrives() {
        let mut w = in_a_call();
        let volume = |v| ("SET_USER_VOICE_SETTINGS".to_string(), json!({"user_id": "9", "volume": v}));
        w.state.ask(0, Ask::Volume("9".into(), 500.0));
        assert_eq!(told(&mut w), [volume(200)]);
        w.now -= Duration::from_millis(290);
        for v in [10.0, 20.0, -3.0] {
            w.state.ask(0, Ask::Volume("9".into(), v));
        }
        assert!(told(&mut w).is_empty());
        assert_eq!(told(&mut w), [volume(0)]);
        w.state.ask(0, Ask::Volume("9".into(), f32::NAN));
        w.state.ask(0, Ask::Volume("77".into(), 50.0));
        assert!(told(&mut w).is_empty());
        w.state.ask(0, Ask::MutePerson("9".into(), true));
        assert_eq!(told(&mut w), [("SET_USER_VOICE_SETTINGS".into(), json!({"user_id": "9", "mute": true}))]);
        assert!(w.state.view().clients[0].channel.as_ref().unwrap().people[0].local_mute);
    }
    #[test]
    fn a_refused_ask_signs_nobody_out() {
        let mut w = in_a_call();
        for cmd in ["SET_VOICE_SETTINGS", "SELECT_VOICE_CHANNEL", "SET_USER_VOICE_SETTINGS", "GET_GUILDS"] {
            w.dispatch(0, cmd, Some("ERROR"), Some("999"), json!({"code": 5003}));
        }
        assert!(w.state.tick(w.now).iter().all(|e| matches!(e, Effect::Send(..))));
        let c = &w.state.view().clients[0];
        assert_eq!((c.auth, c.mic, c.channel.is_some()), (Auth::SignedIn, Mic::Open, true));
    }
    #[test]
    fn servers_their_pictures_and_voice_channels() {
        let mut w = in_a_call();
        w.state.ask(0, Ask::Browse(None));
        told(&mut w);
        let guilds = json!([{"id": "5", "name": "Five"}, {"id": "no", "name": "x"}, {"id": "6", "name": "n".repeat(500)}]);
        w.dispatch(0, "GET_GUILDS", None, None, json!({"guilds": guilds}));
        let asked = [told(&mut w), told(&mut w)].concat();
        assert_eq!(asked, [("GET_GUILD".into(), json!({"guild_id": "5"})), ("GET_GUILD".into(), json!({"guild_id": "6"}))]);
        let picture = "https://cdn.discordapp.com/icons/5/a.png";
        w.dispatch(0, "GET_GUILD", None, None, json!({"id": "5", "name": "Five", "icon_url": picture}));
        w.dispatch(0, "GET_GUILD", None, None, json!({"id": "6", "name": "Six", "icon_url": "https://elsewhere.example/a.png"}));
        let c = w.state.view().clients.remove(0);
        assert_eq!((c.servers.len(), c.servers[0].icon.as_deref(), &c.servers[1].icon, c.servers[1].name.len()), (2, Some(picture), &None, NAME));
        let channel = c.channel.unwrap();
        assert_eq!((channel.server.as_str(), channel.server_icon.as_deref()), ("Five", Some(picture)));

        w.state.ask(0, Ask::Browse(Some("5".into())));
        w.run(1);
        let nonce = w.messages.iter().find(|m| m["cmd"] == "GET_CHANNELS").unwrap()["nonce"].as_str().unwrap().to_string();
        let channels = json!([
            {"id": "1", "name": "text", "type": 0},
            {"id": "2", "name": "Late", "type": 2, "position": 4},
            {"id": "3", "name": "Stage", "type": 13, "position": 1},
        ]);
        w.dispatch(0, "GET_CHANNELS", None, Some(&nonce), json!({"channels": channels}));
        let (guild, rooms) = w.state.view().clients[0].rooms.clone().unwrap();
        assert_eq!((guild.as_str(), rooms.iter().map(|r| r.name.as_str()).collect::<Vec<_>>()), ("5", vec!["Stage", "Late"]));
    }
    #[test]
    fn the_ping_comes_and_goes() {
        let mut w = in_a_call();
        let status = |w: &mut World, data| w.dispatch(0, "DISPATCH", Some("VOICE_CONNECTION_STATUS"), None, data);
        status(&mut w, json!({"state": "VOICE_CONNECTED", "last_ping": 31, "average_ping": 40}));
        assert_eq!(w.state.view().clients[0].ping, Some(31));
        status(&mut w, json!({"state": "VOICE_DISCONNECTED"}));
        assert_eq!(w.state.view().clients[0].ping, None);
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
