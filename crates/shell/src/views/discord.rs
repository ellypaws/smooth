//! The panel of the Discord island: the calls of all clients, or the way into one.
use super::bar::channel_name;
use crate::state::*;
use crate::ui::*;
use smooth_compose::Painter;
use smooth_core::color::{Color, Palette};
use smooth_core::discord::{Ask, Auth, Choice, ClientView, Key, Mic, Person};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const WIDTH: f32 = 380.0;
const PAD: f32 = 16.0;
/// One of several clients next to each other.
const COLUMN: f32 = 320.0;
/// The space around what a card holds, and its first line.
const RIM: f32 = 10.0;
const TOP: f32 = 34.0;
/// Under the cards of several clients.
const FOOT: f32 = 36.0;
/// The button of a card that is signed out.
const SIGN_IN: f32 = 34.0;
const GAP: f32 = 10.0;
const WARNING: f32 = 24.0;
const HEAD: f32 = 48.0;
const TITLE: f32 = 32.0;
const PERSON: f32 = 40.0;
const SERVER: f32 = 44.0;
const ROOM: f32 = 36.0;
const CONTROLS: f32 = 44.0;
const SWITCHING: f32 = 58.0;
const SIGNED_OUT: f32 = 118.0;
const LINE: f32 = 44.0;

/// What the panel is looking at.
#[derive(Default)]
pub struct Shown {
    pub client: Option<Key>,
    /// The server whose voice channels are listed.
    pub server: Option<String>,
    /// Another person with their controls out, by a press or by pointing.
    pub person: Option<(Key, String)>,
    pub pointed: Option<(Key, String)>,
}

/// The program, as its users call it. All of them may be signed in to one account, so this is what tells them apart.
/// Several Phoenix clients go by their release instead.
pub fn program(st: &State, c: &ClientView) -> &'static str {
    let phoenix = |c: &ClientView| c.exe.to_ascii_lowercase().contains(r"\phoenix-");
    if phoenix(c) && st.discord.clients.iter().filter(|c| phoenix(c)).count() == 1 {
        return "Phoenix";
    }
    match c.program.to_ascii_lowercase().as_str() {
        "discordcanary" => "Canary",
        "discordptb" => "PTB",
        "discorddevelopment" => "Development",
        _ => "Discord",
    }
}

/// Cannot be silenced or heard as asked.
pub fn failed(c: &ClientView) -> bool {
    c.mic == Mic::Failed || c.auth == Auth::SignedOut && c.user.is_some()
}

/// Then each has a card of its own.
pub fn several(st: &State) -> bool {
    st.discord.clients.len() > 1
}
/// Whether the card of a client holds more than its name.
fn open(st: &State, c: &ClientView) -> bool {
    c.channel.is_some() || st.discord_shown.client == Some(c.key)
}
/// Whether the open panel already shows this client.
pub fn showing(st: &State, key: Key) -> bool {
    if several(st) {
        return st.discord.clients.iter().any(|c| c.key == key && open(st, c));
    }
    selected(st).is_some_and(|c| c.key == key)
}
/// The server whose voice channels this client lists.
fn server<'a>(st: &'a State, c: &ClientView) -> Option<&'a String> {
    st.discord_shown.server.as_ref().filter(|_| !several(st) || st.discord_shown.client == Some(c.key))
}

/// The client the panel is about when there is one: the chosen one, or else one in a call.
pub fn selected(st: &State) -> Option<&ClientView> {
    let all = &st.discord.clients;
    st.discord_shown.client.and_then(|k| all.iter().find(|c| c.key == k)).or_else(|| all.iter().find(|c| c.channel.is_some())).or_else(|| all.first())
}

/// The picture of the client's own program, or its initial.
pub fn mark(ui: &Ui, c: &ClientView, r: Rect) {
    if !ui.p.sees(r) {
        return;
    }
    match (!c.exe.is_empty()).then(|| ui.st.icon(&c.exe)).flatten() {
        Some(b) => ui.p.image_fit(&b, r, 1.0),
        None => letter(ui.p, &ui.c, program(ui.st, c), r),
    }
}

/// A picture from Discord, or the initials of its name until it is there.
pub fn picture(ui: &Ui, url: Option<&str>, name: &str, r: Rect, radius: f32) {
    if !ui.p.sees(r) {
        return;
    }
    match url.and_then(|u| ui.st.icon(u)) {
        Some(b) => ui.p.image(&b, r, radius, 1.0),
        None => {
            ui.p.fill(r, radius, ui.c.track);
            let initials: String = name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            ui.center(&initials, r, r.h * 0.38, 600, ui.c.dim);
        }
    }
}

/// Headphones with a line through them; the font has no such glyph.
pub fn deafened(p: &Painter, pal: &Palette, r: Rect, size: f32, col: Color) {
    p.icon(g::HEADPHONES, r, size, col);
    let q = r.center(size, size);
    for i in 0..=12 {
        let k = i as f32 / 12.0;
        let (x, y) = (q.x + q.w * k, q.y + q.h * k);
        p.circle(x + 1.2, y - 1.2, 1.0, pal.tint.0);
        p.circle(x, y, 0.9, col);
    }
}

/// How much room the list wants, and whether the panel has one at all.
fn list(st: &State, c: &ClientView) -> Option<f32> {
    if c.auth != Auth::SignedIn {
        return None;
    }
    if let Some(ch) = &c.channel {
        return Some(ch.people.len().max(1) as f32 * PERSON);
    }
    if c.mic == Mic::Failed {
        return None;
    }
    Some(match (server(st, c), &c.rooms) {
        (Some(server), Some((of, rooms))) if server == of => rooms.len().max(1) as f32 * ROOM,
        (Some(_), _) => ROOM,
        _ => c.servers.len().max(1) as f32 * SERVER,
    })
}

/// Whether there is somebody to choose between. A choice already made must stay undoable.
pub fn switching(st: &State) -> bool {
    st.discord.clients.iter().filter(|c| c.auth == Auth::SignedIn).count() > 1 || st.discord.choice != Choice::Off
}

/// Everything but the list.
fn frame(st: &State) -> f32 {
    let warning = if st.discord.unsafe_ { WARNING } else { 0.0 };
    let body = match selected(st) {
        None => LINE,
        Some(c) if c.auth == Auth::SignedOut && c.user.is_some() => SIGNED_OUT,
        Some(c) if list(st, c).is_none() => LINE,
        Some(c) if c.channel.is_some() => HEAD + 8.0 + GAP + CONTROLS,
        Some(_) => TITLE,
    };
    let foot = if switching(st) { GAP + SWITCHING } else { 0.0 };
    PAD * 2.0 + warning + body + foot
}

/// The height of what the card of an open client holds under its first line.
/// Nothing where the first line already says all there is.
fn inside(st: &State, c: &ClientView) -> f32 {
    if c.auth == Auth::SignedOut && c.user.is_some() {
        return SIGN_IN;
    }
    match list(st, c) {
        None => 0.0,
        Some(h) if c.channel.is_some() => HEAD + 6.0 + h + 6.0 + CONTROLS,
        Some(h) if server(st, c).is_some() => TITLE + h,
        Some(h) => h,
    }
}
/// Where the cards go in this width, and how tall all of them are.
fn cards(st: &State, w: f32) -> (Vec<Rect>, f32) {
    let n = if st.cfg.discord.side_by_side { (((w + GAP) / (COLUMN + GAP)) as usize).max(1) } else { 1 };
    let (mut out, mut y) = (vec![], 0.0);
    for row in st.discord.clients.chunks(n) {
        let cells = rect(0.0, y, w, 0.0).columns(n, GAP);
        let mut tall = 0.0f32;
        for (c, cell) in row.iter().zip(cells) {
            let more = if open(st, c) { inside(st, c) } else { 0.0 };
            let h = RIM * 2.0 + TOP + if more > 0.0 { 6.0 + more } else { 0.0 };
            out.push(rect(cell.x, y, cell.w, h));
            tall = tall.max(h);
        }
        y += tall + GAP;
    }
    (out, (y - GAP).max(0.0))
}
/// As many columns as the screen has room for.
fn width(st: &State, ctx: Ctx) -> f32 {
    let room = ((ctx.w - 40.0 - PAD * 2.0 + GAP) / (COLUMN + GAP)) as usize;
    match st.discord.clients.len().min(room) {
        n if n > 1 && st.cfg.discord.side_by_side => n as f32 * (COLUMN + GAP) - GAP + PAD * 2.0,
        _ => WIDTH,
    }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if several(st) {
        let w = width(st, ctx);
        let warning = if st.discord.unsafe_ { WARNING } else { 0.0 };
        let h = PAD * 2.0 + warning + cards(st, w - PAD * 2.0).1 + GAP + FOOT;
        return (w, h.min(ctx.h - 90.0).min(760.0));
    }
    let list = selected(st).and_then(|c| list(st, c)).unwrap_or(0.0);
    (WIDTH, (frame(st) + list).min(ctx.h - 90.0).min(640.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    if st.discord.unsafe_ {
        ui.text(tr("Not every client could be set as asked"), a.cut_top(WARNING), 12.5, 600, c.bad);
    }
    if several(st) {
        let r = a.cut_bottom(FOOT);
        a.cut_bottom(GAP);
        foot(ui, r);
        ui.out.body = Some((a, cards(st, a.w).1));
        return;
    }
    let Some(client) = selected(st) else {
        ui.center(tr("No Discord client is running"), a.cut_top(LINE), 13.0, 400, c.dim);
        return;
    };
    if switching(st) {
        let foot = a.cut_bottom(SWITCHING);
        a.cut_bottom(GAP);
        who_hears(ui, foot);
    }
    if client.auth == Auth::SignedOut && client.user.is_some() {
        return signed_out(ui, client, a);
    }
    if list(st, client).is_none() {
        let line = match client.auth {
            Auth::SigningIn => tr("Signing in…"),
            Auth::SignedIn => tr("Could not confirm the mode"),
            Auth::SignedOut => tr("Connecting…"),
        };
        ui.center(line, a.cut_top(LINE), 13.0, 400, c.dim);
        return;
    }
    if client.channel.is_some() {
        head(ui, client, a.cut_top(HEAD));
        a.cut_top(8.0);
        controls(ui, client, a.cut_bottom(CONTROLS));
        a.cut_bottom(GAP);
    } else {
        title(ui, client, a.cut_top(TITLE));
    }
    if let Some(h) = list(st, client) {
        ui.out.body = Some((a, h));
    }
}

fn head(ui: &mut Ui, client: &ClientView, mut r: Rect) {
    let c = ui.c;
    let Some(ch) = &client.channel else { return };
    let title = channel_name(ch);
    let server = if ch.server.is_empty() { title } else { &ch.server };
    picture(ui, ch.server_icon.as_deref(), server, r.cut_left(44.0).center(44.0, 44.0), 14.0);
    r.cut_left(12.0);
    if let Some(ms) = client.ping {
        let text = tr("{} ms").replace("{}", &ms.to_string());
        let w = ui.p.measure(&text, 12.0, 400) + 2.0;
        let mut q = r.cut_right(w + 21.0);
        r.cut_right(8.0);
        ui.right(&text, q.cut_right(w), 12.0, 400, c.dim);
        let (bars, col) = match ms {
            0..=99 => (3, c.good),
            100..=199 => (2, c.warn),
            _ => (1, c.bad),
        };
        let base = q.cy() + 6.0;
        for i in 0..3 {
            let h = 4.0 + i as f32 * 4.0;
            ui.p.fill(rect(q.x + i as f32 * 5.0, base - h, 3.0, h), 1.0, if i < bars { col } else { c.track });
        }
    }
    if ch.server.is_empty() {
        ui.text(title, r, 15.0, 600, c.text);
    } else {
        ui.text(title, rect(r.x, r.y + 5.0, r.w, 20.0), 15.0, 600, c.text);
        ui.text(&ch.server, rect(r.x, r.y + 26.0, r.w, 17.0), 12.5, 400, c.dim);
    }
}

/// Above the list outside a call: that there is none, or the way back from a server.
fn title(ui: &mut Ui, client: &ClientView, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    r = rect(r.x, r.y, r.w, r.h - 4.0);
    let Some(server) = server(st, client) else {
        ui.text(tr("Not in a voice channel"), r, 12.5, 600, c.dim);
        return;
    };
    ui.icon_button(r.cut_left(28.0), g::BACK, tr("Back"), Act::Discord(DiscordAct::Server(client.key, None))).tip = Some(tr("Back").into());
    r.cut_left(8.0);
    let name = client.servers.iter().find(|s| s.id == *server).map_or("", |s| &s.name);
    ui.text(name, r, 13.5, 600, c.text);
}

fn signed_out(ui: &mut Ui, client: &ClientView, mut a: Rect) {
    let c = ui.c;
    mark(ui, client, a.cut_top(40.0).center(40.0, 40.0));
    a.cut_top(10.0);
    ui.center(tr("Not signed in"), a.cut_top(20.0), 13.0, 400, c.dim);
    a.cut_top(14.0);
    let w = ui.p.measure(tr("Sign in"), 13.0, 600) + 40.0;
    let b = a.cut_top(34.0).center(w, 34.0);
    ui.button(b, None, tr("Sign in"), Kind::Primary, Act::Discord(DiscordAct::SignIn(client.key))).detail = program(ui.st, client).into();
}

fn controls(ui: &mut Ui, client: &ClientView, r: Rect) {
    let c = ui.c;
    let key = client.key;
    let muted = client.muted || client.deafened;
    let mut row = r.center(44.0 * 3.0 + 14.0 * 2.0, 44.0);
    let cells = [row.cut_left(44.0), rect(row.x + 14.0, row.y, 44.0, 44.0), rect(row.x + 72.0, row.y, 44.0, 44.0)];
    let off = |on: bool| if on { (c.bad.alpha(0.24), c.bad) } else { (c.track, c.text) };
    let labels = [if muted { tr("Unmute") } else { tr("Mute") }, if client.deafened { tr("Undeafen") } else { tr("Deafen") }, tr("Leave call")];
    let (back, ink) = off(muted);
    ui.p.fill(cells[0], 22.0, back);
    ui.p.icon(if muted { g::MIC_OFF } else { g::MIC }, cells[0], 17.0, ink);
    let (back, ink) = off(client.deafened);
    ui.p.fill(cells[1], 22.0, back);
    if client.deafened {
        deafened(ui.p, &c, cells[1], 17.0, ink);
    } else {
        ui.p.icon(g::HEADPHONES, cells[1], 17.0, ink);
    }
    ui.p.fill(cells[2], 22.0, c.bad);
    ui.p.icon(g::HANG_UP, cells[2], 18.0, Color::WHITE);
    let asks = [Ask::Mute(!muted), Ask::Deafen(!client.deafened), Ask::Leave];
    let states = [Role::Toggle(muted), Role::Toggle(client.deafened), Role::Button];
    for (((cell, label), ask), role) in cells.into_iter().zip(labels).zip(asks).zip(states) {
        let s = ui.spot(cell, label, 22.0, Act::Discord(DiscordAct::Ask(key, ask)));
        s.role = role;
        s.tip = Some(label.into());
    }
}

/// One client is on voice activity and the others on push to talk, so nobody sees you muted.
fn who_hears(ui: &mut Ui, mut r: Rect) {
    let st = ui.st;
    ui.text(tr("Who hears you"), r.cut_top(22.0), 12.5, 600, ui.c.dim);
    let choice = |c: Choice| Act::Discord(DiscordAct::Choose(c));
    let mut items = vec![];
    for c in st.discord.clients.iter().filter(|c| c.auth == Auth::SignedIn) {
        items.push((program(st, c).to_string(), c.chosen, choice(Choice::Live(c.name.clone()))));
    }
    items.push((tr("Nobody").to_string(), st.discord.choice == Choice::Silent, choice(Choice::Silent)));
    items.push((tr("Off").to_string(), st.discord.choice == Choice::Off, choice(Choice::Off)));
    ui.segments(r, &items);
}

pub fn body(ui: &mut Ui) {
    let st = ui.st;
    if several(st) {
        for (client, r) in st.discord.clients.iter().zip(cards(st, ui.p.area().w).0) {
            card(ui, client, r);
        }
    } else if let Some(client) = selected(st) {
        rows(ui, client, ui.p.area());
    }
}

/// One of several clients: its name, whether it is the one that hears you, and its call.
fn card(ui: &mut Ui, client: &ClientView, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let name = program(st, client);
    ui.p.fill(r, 14.0, c.card);
    let mut a = r.inset(RIM, RIM);
    let mut top = a.cut_top(TOP);
    let line = top;
    let talk = (client.auth == Auth::SignedIn).then(|| top.cut_right(30.0).center(30.0, 30.0));
    top.cut_right(8.0);
    let state = match client.auth {
        Auth::SigningIn => tr("Signing in…"),
        Auth::SignedOut if client.user.is_some() => tr("Not signed in"),
        Auth::SignedOut => tr("Connecting…"),
        Auth::SignedIn if client.mic == Mic::Failed => tr("Could not confirm the mode"),
        Auth::SignedIn if client.channel.is_none() => tr("Not in a voice channel"),
        Auth::SignedIn => "",
    };
    // A call always shows. Everything else opens and closes.
    if client.channel.is_none() && inside(st, client) > 0.0 {
        let on = open(st, client);
        ui.p.icon(if on { g::UP } else { g::DOWN }, top.cut_right(18.0), 11.0, c.faint);
        top.cut_right(6.0);
        let s = ui.spot(line, name, 10.0, Act::Discord(DiscordAct::Tab(client.key)));
        s.role = Role::Toggle(on);
        s.detail = state.into();
    }
    mark(ui, client, top.cut_left(24.0).center(24.0, 24.0));
    top.cut_left(10.0);
    if state.is_empty() {
        ui.text(name, top, 13.0, 600, c.text);
    } else {
        ui.text(name, rect(top.x, top.y, top.w, 18.0), 13.0, 600, c.text);
        ui.text(state, rect(top.x, top.y + 17.0, top.w, 16.0), 12.0, 400, if failed(client) { c.bad } else { c.dim });
    }
    if let Some(r) = talk {
        let live = client.chosen;
        ui.p.fill(r, 15.0, if live { c.accent } else { c.track });
        ui.p.icon(g::MIC, r, 14.0, if live { c.on_accent } else { c.dim });
        // Pressed again, nobody hears you.
        let to = if live { Choice::Silent } else { Choice::Live(client.name.clone()) };
        let label = format!("{}: {name}", tr("Talk here"));
        let s = ui.spot(r, &label, 15.0, Act::Discord(DiscordAct::Choose(to)));
        s.role = Role::Radio(live);
        s.tip = Some(label);
    }
    if !open(st, client) || inside(st, client) == 0.0 {
        return;
    }
    a.cut_top(6.0);
    if client.auth == Auth::SignedOut {
        let w = ui.p.measure(tr("Sign in"), 13.0, 600) + 40.0;
        ui.button(a.center(w, SIGN_IN), None, tr("Sign in"), Kind::Primary, Act::Discord(DiscordAct::SignIn(client.key))).detail = name.into();
        return;
    }
    if client.channel.is_some() {
        head(ui, client, a.cut_top(HEAD));
        a.cut_top(6.0);
        controls(ui, client, a.cut_bottom(CONTROLS));
        a.cut_bottom(6.0);
    } else if server(st, client).is_some() {
        title(ui, client, a.cut_top(TITLE));
    }
    rows(ui, client, a);
}

/// Under the cards: whether anybody hears you at all, and how the cards are laid out.
fn foot(ui: &mut Ui, mut r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let side = st.cfg.discord.side_by_side;
    let b = r.cut_right(FOOT);
    r.cut_right(8.0);
    ui.p.fill(b, 12.0, c.well);
    // The layout it changes to: columns, or one over the other.
    let q = b.center(16.0, 14.0);
    let halves = if side { [rect(q.x, q.y, 16.0, 6.0), rect(q.x, q.y + 8.0, 16.0, 6.0)] } else { [rect(q.x, q.y, 7.0, 14.0), rect(q.x + 9.0, q.y, 7.0, 14.0)] };
    for h in halves {
        ui.p.stroke(h, 2.0, 1.4, c.text);
    }
    let label = if side { tr("Stack the calls") } else { tr("Show the calls side by side") };
    ui.spot(b, label, 12.0, Act::Set(Rc::new(move |c| c.discord.side_by_side = !side))).tip = Some(label.into());
    if !switching(st) {
        return;
    }
    let text = tr("Who hears you");
    let w = ui.p.measure(text, 12.5, 600).ceil() + 2.0;
    ui.text(text, r.cut_left(w), 12.5, 600, c.dim);
    r.cut_left(10.0);
    let choice = |on: Choice, name: &str| (name.to_string(), st.discord.choice == on, Act::Discord(DiscordAct::Choose(on)));
    let r = r.cut_right(r.w.min(220.0));
    ui.segments(r, &[choice(Choice::Silent, tr("Nobody")), choice(Choice::Off, tr("Off"))]);
}

/// The people of a call, or what leads into one.
fn rows(ui: &mut Ui, client: &ClientView, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let key = client.key;
    if let Some(ch) = &client.channel {
        let own = client.user.as_ref().map(|u| u.id.as_str());
        for p in &ch.people {
            person(ui, key, p, own == Some(&p.user.id), a.cut_top(PERSON));
        }
        return;
    }
    if let Some(server) = server(st, client) {
        let rooms = client.rooms.as_ref().filter(|r| r.0 == *server).map(|r| &r.1);
        if rooms.is_none_or(|r| r.is_empty()) {
            let line = if rooms.is_none() { tr("Loading…") } else { tr("No voice channels") };
            ui.text(line, a.cut_top(ROOM).inset(8.0, 0.0), 13.0, 400, c.faint);
        }
        for room in rooms.into_iter().flatten() {
            let r = a.cut_top(ROOM).inset(0.0, 2.0);
            let mut q = r.inset(10.0, 0.0);
            ui.p.icon(g::VOLUME[3], q.cut_left(18.0), 14.0, c.dim);
            q.cut_left(10.0);
            ui.text(&room.name, q, 13.0, 400, c.text);
            ui.spot(r, &format!("{}: {}", tr("Join"), room.name), 10.0, Act::Discord(DiscordAct::Ask(key, Ask::Join(room.id.clone()))));
        }
        return;
    }
    if client.servers.is_empty() {
        let w = ui.p.measure(tr("Show servers"), 13.0, 600) + 32.0;
        let b = a.cut_top(SERVER).center(w, 32.0);
        ui.button(b, None, tr("Show servers"), Kind::Normal, Act::Discord(DiscordAct::Ask(key, Ask::Browse(None))));
    }
    for s in &client.servers {
        let r = a.cut_top(SERVER).inset(0.0, 2.0);
        let mut q = r.inset(8.0, 0.0);
        picture(ui, s.icon.as_deref(), &s.name, q.cut_left(32.0).center(32.0, 32.0), 11.0);
        q.cut_left(12.0);
        ui.p.icon(g::RIGHT, q.cut_right(16.0), 11.0, c.faint);
        q.cut_right(6.0);
        ui.text(&s.name, q, 13.5, 400, c.text);
        ui.spot(r, &s.name, 12.0, Act::Discord(DiscordAct::Server(key, Some(s.id.clone()))));
    }
}

fn person(ui: &mut Ui, key: Key, p: &Person, own: bool, row: Rect) {
    let (st, c) = (ui.st, ui.c);
    let id = &p.user.id;
    let open = !own && [&st.discord_shown.person, &st.discord_shown.pointed].iter().any(|x| x.as_ref().is_some_and(|x| x.0 == key && x.1 == *id));
    let state: Vec<&str> = [(p.speaking, tr("Speaking")), (p.muted, tr("Muted")), (p.deafened, tr("Deafened"))].into_iter().filter_map(|(on, t)| on.then_some(t)).collect();
    let spot = ui.spot(row, &p.name, 12.0, if own { Act::None } else { Act::Discord(DiscordAct::Person(key, id.clone())) });
    spot.detail = state.join(", ");
    if own {
        spot.glow = None;
    } else {
        spot.role = Role::Toggle(open);
    }
    let mut a = row.inset(6.0, 0.0);
    let face = a.cut_left(32.0).center(28.0, 28.0);
    picture(ui, Some(&p.user.picture()), &p.name, face, 14.0);
    if p.speaking {
        ui.p.stroke(face.inset(-3.0, -3.0), 17.0, 2.0, c.good);
    }
    a.cut_left(10.0);
    if open {
        let mute = a.cut_right(30.0).center(30.0, 30.0);
        let label = if p.local_mute { tr("Unmute") } else { tr("Mute") };
        ui.p.icon(if p.local_mute { g::MUTE } else { g::VOLUME[3] }, mute, 15.0, if p.local_mute { c.bad } else { c.text });
        let s = ui.spot(mute, &format!("{label}: {}", p.name), 15.0, Act::Discord(DiscordAct::Ask(key, Ask::MutePerson(id.clone(), !p.local_mute))));
        s.role = Role::Toggle(p.local_mute);
        s.tip = Some(label.into());
        a.cut_right(6.0);
        let line = a.cut_right(110.0).center(110.0, 18.0);
        let v = (p.volume / 200.0).clamp(0.0, 1.0);
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.p.fill(b, 3.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
        ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
        let s = ui.spot(line, &format!("{}: {}", tr("Volume"), p.name), 0.0, Act::Slide(Slide::Person(key, id.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
        s.detail = smooth_core::i18n::percent(p.volume.round() as u32);
        a.cut_right(8.0);
    } else {
        if p.deafened {
            deafened(ui.p, &c, a.cut_right(20.0), 13.0, c.bad);
        }
        if p.muted || p.deafened {
            ui.p.icon(g::MIC_OFF, a.cut_right(20.0), 13.0, c.bad);
        }
        if p.local_mute {
            ui.p.icon(g::MUTE, a.cut_right(20.0), 13.0, c.bad);
        }
    }
    let ink = if p.speaking { c.text } else { c.dim };
    if own {
        let you = tr("you");
        let w = ui.p.measure(you, 12.0, 400) + 2.0;
        let name = (ui.p.measure(&p.name, 13.5, 600) + 2.0).min(a.w - w - 8.0);
        ui.text(&p.name, rect(a.x, a.y, name, a.h), 13.5, 600, ink);
        ui.text(you, rect(a.x + name + 8.0, a.y, w, a.h), 12.0, 400, c.faint);
    } else {
        ui.text(&p.name, a, 13.5, if p.speaking { 600 } else { 400 }, ink);
    }
}
