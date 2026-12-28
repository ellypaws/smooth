//! The island and the panel of Idle, the user's own power dashboard. The mouse wheel changes nothing here: it would
//! switch real hardware, so only clicks and keys do.
use super::bar::utc;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::date::minutes;
use smooth_core::i18n::{decimal_comma, tr};
use smooth_core::idle::{Ac, AcMode, Cmd, More, Spent, View, SET_C};
use smooth_core::{rect, Rect};

const WIDTH: f32 = 340.0;
const PAD: f32 = 18.0;
const HEAD: f32 = 30.0;
const CHIP: f32 = 30.0;
const GAP: f32 = 6.0;
const FOOT: f32 = 34.0;
/// How long a click keeps the idle profile away, seconds.
const PAUSE: u32 = 3600;
/// The choices of the off timer, in minutes.
const TIMER: [u32; 5] = [0, 30, 60, 120, 240];

/// The draw of everything, W.
pub fn total(v: &View) -> f32 {
    v.pc_w + v.ac_w.unwrap_or(0.0)
}

pub fn watts(w: f32) -> String {
    format!("{} W", w.round() as i64)
}

/// An amount the way Idle's dashboard writes it, such as `₱1,234.50`.
pub fn money(v: f64, currency: &str) -> String {
    let (sign, digits) = match currency {
        "PHP" => ("₱", 2),
        "USD" => ("$", 2),
        "JPY" => ("¥", 0),
        other => return format!("{other} {}", number(v, 2)),
    };
    format!("{sign}{}", number(v, digits))
}

fn number(v: f64, digits: usize) -> String {
    let s = format!("{:.*}", digits, v.abs());
    let (whole, rest) = s.split_once('.').unwrap_or((&s, ""));
    let (thousands, point) = if decimal_comma() { ('.', ',') } else { (',', '.') };
    let mut out = String::from(if v < 0.0 && s.bytes().any(|b| (b'1'..=b'9').contains(&b)) { "-" } else { "" });
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(thousands);
        }
        out.push(c);
    }
    if !rest.is_empty() {
        out.push(point);
        out.push_str(rest);
    }
    out
}

fn kwh(v: f64) -> String {
    format!("{} kWh", number(v, 1))
}

fn per_hour(v: &View) -> String {
    tr("{} per hour").replace("{}", &money(v.hour_cost, &v.currency))
}

fn profile(v: &View) -> &str {
    if v.profile.is_empty() {
        tr("Mixed limits")
    } else {
        &v.profile
    }
}

/// What the island says in words, also when pointed at.
pub fn summary(v: &View) -> String {
    if !v.online {
        return tr("Idle is not running").into();
    }
    let mut s = format!("{}, {}, {}", watts(total(v)), profile(v), per_hour(v));
    if v.resting {
        s = format!("{s}, {}", tr("The idle profile is on while nobody is at the PC"));
    }
    s
}

/// A moment from Idle as a time of day here.
fn time(st: &State, t: i64) -> String {
    st.clock(minutes(smooth_platform::util::to_local(t)))
}

/// Goes down the panel. Without `ui` it only measures, so that the height and the drawing cannot drift apart.
struct Down<'u, 'a, 'p> {
    ui: Option<&'u mut Ui<'a, 'p>>,
    sh: &'u Shared,
    x: f32,
    y: f32,
    w: f32,
}

impl<'a, 'p> Down<'_, 'a, 'p> {
    fn cut(&mut self, h: f32) -> Rect {
        let r = rect(self.x, self.y, self.w, h);
        self.y += h;
        r
    }
    fn gap(&mut self, h: f32) {
        self.y += h;
    }
    fn draw(&mut self, f: impl FnOnce(&mut Ui<'a, 'p>)) {
        if let Some(ui) = &mut self.ui {
            f(ui);
        }
    }
    /// Text that may take several lines.
    fn para(&mut self, s: &str, bad: bool) {
        let h = self.sh.measure(s, 12.5, 400, Some(self.w)).1.ceil() + 1.0;
        let r = self.cut(h);
        self.draw(|ui| {
            let col = if bad { ui.c.bad } else { ui.c.dim };
            ui.para(s, r, 12.5, col);
        });
    }
    fn heading(&mut self, s: &str, right: &str) {
        let r = self.cut(24.0);
        self.gap(4.0);
        self.draw(|ui| {
            ui.right(right, r, 12.0, 400, ui.c.dim);
            ui.text(s, r, 12.5, 600, ui.c.dim);
        });
    }
    /// A group of which one is chosen: label, chosen, name for screen readers, action. In as many of `columns`, tried
    /// in turn, as no label is cut in.
    fn chips(&mut self, columns: &[usize], items: Vec<(String, bool, String, Act)>) {
        let widest = items.iter().map(|i| self.sh.measure(&i.0, 13.0, 600, None).0).fold(0.0, f32::max);
        let fits = |n: &usize| widest <= (self.w - GAP * (*n as f32 - 1.0)) / *n as f32 - 16.0;
        let columns = columns.iter().copied().find(fits).unwrap_or(1);
        for (n, row) in items.chunks(columns).enumerate() {
            self.gap(if n > 0 { GAP } else { 0.0 });
            let r = self.cut(CHIP);
            self.draw(|ui| {
                for ((label, on, detail, act), cell) in row.iter().zip(r.columns(columns, GAP)) {
                    let kind = if *on { Kind::Primary } else { Kind::Normal };
                    let s = ui.button(cell, None, label, kind, act.clone());
                    s.role = Role::Radio(*on);
                    s.detail = detail.clone();
                }
            });
        }
    }
    fn button(&mut self, label: &str, detail: String, cmd: Cmd) {
        let r = self.cut(CHIP);
        self.draw(|ui| ui.button(r, None, label, Kind::Normal, Act::Idle(cmd)).detail = detail);
    }
}

fn power(d: &mut Down, v: &View) {
    let more = v.more.as_ref();
    let r = d.cut(if more.is_some() { 90.0 } else { 72.0 });
    d.draw(|ui| {
        let c = ui.c;
        ui.card(r);
        let mut q = r.inset(14.0, 10.0);
        ui.text(&watts(total(v)), q.cut_top(34.0), 26.0, 600, c.text);
        let mut parts = format!("PC {}", watts(v.pc_w));
        if let Some(ac) = v.ac_w {
            parts = format!("{parts} · {} {}", tr("Air conditioner"), watts(ac));
        }
        ui.text(&parts, q.cut_top(18.0), 12.5, 400, c.dim);
        if let Some(m) = more {
            let mut chips = format!("CPU {}", watts(m.cpu_w));
            if let Some(gpu) = m.gpu_w {
                chips = format!("{chips} · GPU {}", watts(gpu));
            }
            ui.text(&chips, q.cut_top(18.0), 12.5, 400, c.dim);
        }
    });
    let Some(m) = more.filter(|m| m.recent.len() > 1) else { return };
    d.gap(8.0);
    let r = d.cut(74.0);
    d.draw(|ui| {
        let c = ui.c;
        ui.card(r);
        let mut q = r.inset(12.0, 8.0);
        let head = q.cut_top(14.0);
        let recent = &m.recent[m.recent.len().saturating_sub(60)..];
        let peak = recent.iter().copied().fold(1.0, f32::max);
        ui.text(tr("PC, last hour"), head, 10.5, 400, c.faint);
        ui.right(&watts(peak), head, 10.5, 400, c.faint);
        q.cut_top(4.0);
        let h: Vec<f32> = recent.iter().map(|w| w / (peak * 1.05)).collect();
        // A shorter history stands at the right end: there is nothing to say about the rest of the hour.
        let from = q.w * (60 - h.len()) as f32 / 59.0;
        ui.p.chart(rect(q.x + from, q.y, q.w - from, q.h), &h, 2.0, c.accent, true);
    });
}

fn costs(d: &mut Down, v: &View, m: &More) {
    let rows: [(&str, Spent); 3] = [(tr("Today"), m.today), (tr("This period"), m.month), (tr("Heading for"), m.month_expected)];
    let r = d.cut(rows.len() as f32 * 24.0 + 16.0);
    d.draw(|ui| {
        let c = ui.c;
        ui.card(r);
        let mut q = r.inset(14.0, 8.0);
        for (name, spent) in rows {
            let mut l = q.cut_top(24.0);
            ui.right(&money(spent.cost, &v.currency), l.cut_right(96.0), 13.0, 600, c.text);
            ui.right(&kwh(spent.kwh), l.cut_right(78.0), 12.0, 400, c.dim);
            ui.text(name, l, 12.5, 400, c.dim);
        }
    });
}

fn profiles(d: &mut Down, st: &State, v: &View) {
    d.heading(tr("Profile"), "");
    let items = v.profiles.iter().map(|p| (p.clone(), *p == v.profile && !v.refused, tr("Profile").to_string(), Act::Idle(Cmd::Profile(p.clone())))).collect();
    d.chips(&[3, 2], items);
    if !v.holders.is_empty() {
        d.gap(GAP);
        d.para(&tr("Programs replace the chosen limits: {}").replace("{}", &v.holders.join(", ")), false);
    }
    if v.resting {
        d.gap(GAP);
        d.para(tr("The idle profile is on while nobody is at the PC"), false);
    }
    if v.refused {
        d.gap(GAP);
        d.para(tr("The hardware refused these limits"), true);
    }
    let Some(m) = &v.more else { return };
    d.gap(GAP);
    match m.paused_until.filter(|t| *t > utc(st)) {
        Some(t) => {
            let until = tr("Idle profile paused until {}").replace("{}", &time(st, t));
            d.para(&until, false);
            d.gap(GAP);
            d.button(tr("End pause"), until, Cmd::Pause(None));
        }
        None => d.button(tr("Pause the idle profile for an hour"), String::new(), Cmd::Pause(Some(PAUSE))),
    }
}

fn mode_name(m: AcMode) -> &'static str {
    match m {
        AcMode::Auto => tr("Auto"),
        AcMode::Cool => tr("Cool"),
        AcMode::Dry => tr("Dry"),
        AcMode::Fan => tr("Fan"),
        AcMode::Heat => tr("Heat"),
    }
}

fn timer_name(minutes: u32) -> String {
    match minutes {
        0 => tr("Off").into(),
        m if m < 60 => tr("{} min").replace("{}", &m.to_string()),
        m => tr("{} h").replace("{}", &(m / 60).to_string()),
    }
}

fn aircon(d: &mut Down, st: &State, ac: &Ac) {
    let r = d.cut(HEAD);
    d.draw(|ui| {
        let c = ui.c;
        let mut q = r;
        ui.toggle(r, 0.0, 10.0, ac.on, tr("Air conditioner"), Act::Idle(Cmd::AcOn(!ac.on)));
        q.cut_right(50.0);
        if ac.waiting {
            ui.right(tr("Sending…"), q, 12.0, 400, c.faint);
        }
        ui.text(tr("Air conditioner"), q, 12.5, 600, c.dim);
    });
    if let Some(e) = &ac.error {
        d.para(e, true);
    }
    d.gap(GAP);
    let modes = [AcMode::Auto, AcMode::Cool, AcMode::Dry, AcMode::Fan, AcMode::Heat];
    d.chips(&[3, 2], modes.map(|m| (mode_name(m).to_string(), m == ac.mode, tr("Mode").to_string(), Act::Idle(Cmd::AcMode(m)))).into());
    d.gap(GAP);
    let r = d.cut(34.0);
    d.draw(|ui| {
        let c = ui.c;
        let now = format!("{} °C", ac.set_c);
        let mut q = r;
        for (glyph, label, to) in [(g::ADD, tr("Raise temperature"), ac.set_c + 1), (g::REMOVE, tr("Lower temperature"), ac.set_c - 1)] {
            let b = q.cut_right(34.0);
            // At the end of the range the button stays, so the keyboard does not lose its place.
            let can = SET_C.contains(&to);
            ui.p.fill(b, 14.0, c.track);
            ui.p.icon(glyph, b, 14.0, if can { c.text } else { c.faint });
            ui.spot(b, label, 14.0, if can { Act::Idle(Cmd::AcSet(to)) } else { Act::None }).detail = now.clone();
            if glyph == g::ADD {
                ui.center(&now, q.cut_right(72.0), 15.0, 600, c.text);
            }
        }
        ui.text(tr("Temperature"), q, 13.0, 400, c.text);
    });
    d.gap(10.0);
    let ends = ac.off_at.filter(|t| *t > utc(st)).map(|t| tr("Turns off at {}").replace("{}", &time(st, t)));
    d.heading(tr("Off timer"), ends.as_deref().unwrap_or_default());
    // Idle says when the timer ends, not which of these set it, so only "Off" can show as chosen.
    let items = TIMER.map(|m| {
        let what = ends.clone().unwrap_or_else(|| tr("Off timer").into());
        (timer_name(m), m == 0 && ends.is_none(), what, Act::Idle(Cmd::AcOffIn(m)))
    });
    d.chips(&[TIMER.len(), 3, 2], items.into());
}

/// Everything that scrolls.
fn content(d: &mut Down, st: &State) {
    let v = &st.idle;
    power(d, v);
    d.gap(8.0);
    match &v.more {
        Some(m) => costs(d, v, m),
        None => d.para(tr("Reading from Idle…"), false),
    }
    d.gap(12.0);
    profiles(d, st, v);
    if let Some(ac) = v.more.as_ref().and_then(|m| m.ac.as_ref()) {
        d.gap(12.0);
        aircon(d, st, ac);
    }
}

fn measure(st: &State, sh: &Shared, w: f32, f: impl FnOnce(&mut Down, &State)) -> f32 {
    let mut d = Down { ui: None, sh, x: 0.0, y: 0.0, w };
    f(&mut d, st);
    d.y.ceil()
}

fn offline(d: &mut Down, _: &State) {
    d.para(tr("Idle is not running, so there is nothing to show or change."), false);
}

/// What stays at the bottom: why the last command failed, and the way to Idle itself.
fn foot(d: &mut Down, st: &State) {
    if let Some(e) = &st.idle.error {
        d.para(e, true);
        d.gap(8.0);
    }
    let r = d.cut(FOOT);
    d.draw(|ui| {
        ui.button(r, None, tr("Open Idle"), Kind::Normal, Act::Idle(Cmd::Show));
    });
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx) -> (f32, f32) {
    let w = WIDTH - PAD * 2.0;
    let inside = if st.idle.online { measure(st, sh, w, content) + 10.0 + measure(st, sh, w, foot) } else { measure(st, sh, w, offline) };
    (WIDTH, (PAD * 2.0 + HEAD + inside).min(ctx.h - 90.0).min(680.0))
}

/// The part that stands still. `a`: the panel without its margins.
pub fn draw(ui: &mut Ui, mut a: Rect) {
    let (st, sh) = (ui.st, ui.p.shared());
    let v = &st.idle;
    let mut head = a.cut_top(24.0);
    a.cut_top(6.0);
    if v.online {
        let right = per_hour(v);
        let w = ui.p.measure(&right, 12.5, 400) + 4.0;
        ui.right(&right, head.cut_right(w), 12.5, 400, ui.c.dim);
    }
    ui.text("Idle", head, 15.0, 600, ui.c.text);
    if !v.online {
        return offline(&mut Down { ui: Some(ui), sh, x: a.x, y: a.y, w: a.w }, st);
    }
    let h = measure(st, sh, a.w, foot);
    let bottom = a.cut_bottom(h);
    a.cut_bottom(10.0);
    foot(&mut Down { ui: Some(ui), sh, x: bottom.x, y: bottom.y, w: bottom.w }, st);
    ui.out.body = Some((a, measure(st, sh, a.w, content)));
}

pub fn body(ui: &mut Ui) {
    let (st, sh, a) = (ui.st, ui.p.shared(), ui.p.area());
    content(&mut Down { ui: Some(ui), sh, x: a.x, y: a.y, w: a.w }, st);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{self, bar};
    use smooth_compose::Gfx;
    use smooth_core::config::Island;

    fn state(view: View) -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.idle = view;
        st
    }
    /// Something to draw with. The compositor wants a queue on its thread.
    fn gfx() -> (windows::System::DispatcherQueueController, std::rc::Rc<Gfx>) {
        use windows::Win32::System::WinRT::*;
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let queue = unsafe { CreateDispatcherQueueController(options) }.unwrap();
        (queue, Gfx::new().unwrap())
    }
    fn screen(h: f32) -> Ctx {
        Ctx { edge: Default::default(), apps: 0, monitor: 0, w: 1280.0, h }
    }
    fn full() -> View {
        View {
            online: true,
            pc_w: 312.4,
            ac_w: Some(940.0),
            hour_cost: 15.5,
            currency: "PHP".into(),
            profile: "Balanced".into(),
            profiles: ["Stock", "Balanced", "Eco", "Quiet", "Custom"].map(String::from).into(),
            holders: vec!["A renderer".into()],
            resting: true,
            refused: true,
            error: Some("The air conditioner did not take it.".into()),
            more: Some(More {
                cpu_w: 80.0,
                gpu_w: Some(150.0),
                paused_until: Some(smooth_platform::util::now() + 1800),
                recent: (0..60).map(|i| 200.0 + i as f32).collect(),
                ac: Some(Ac { on: true, mode: AcMode::Cool, set_c: 24, waiting: true, off_at: Some(smooth_platform::util::now() + 600), error: Some("Fault".into()) }),
                ..Default::default()
            }),
        }
    }
    /// What can be clicked in the panel, the scrolled part included.
    fn spots(st: &State) -> Vec<Spot> {
        let (_queue, gfx) = gfx();
        let ctx = screen(720.0);
        let what = What::Widget(Island::Idle);
        let (w, h) = views::size(st, &Gfx::fonts().unwrap(), ctx, &what);
        let mut all = vec![];
        gfx.offscreen(w as u32, 2000, 1.0, |p| {
            p.inner(rect(0.0, 0.0, w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::draw(&mut ui, &what);
                all = ui.out.spots.clone();
                if let Some((r, tall)) = ui.out.body {
                    p.inner(rect(r.x, r.y, r.w, tall), |p| {
                        let mut ui = Ui::new(p, st, ctx);
                        views::body(&mut ui, &what);
                        for s in &ui.out.spots {
                            assert!(s.r.bottom() <= tall + 0.5 && s.r.right() <= r.w + 0.5, "{} at {:?}", s.label, s.r);
                        }
                        all.extend(ui.out.spots);
                    });
                }
            })
        })
        .unwrap();
        all
    }
    fn cmds(st: &State) -> Vec<(String, Cmd)> {
        spots(st)
            .into_iter()
            .filter_map(|s| match s.act {
                Act::Idle(c) => Some((s.label, c)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn amounts_are_written_like_the_dashboard() {
        assert_eq!(money(1234.5, "PHP"), "₱1,234.50");
        assert_eq!(money(0.0, "USD"), "$0.00");
        assert_eq!(money(1234.6, "JPY"), "¥1,235");
        assert_eq!(money(1_000_000.0, "PHP"), "₱1,000,000.00");
        assert_eq!(watts(4321.4), "4321 W");
    }

    #[test]
    fn the_island_says_what_it_knows() {
        let mut v = View { online: true, pc_w: 100.0, currency: "PHP".into(), profile: "Eco".into(), hour_cost: 1.2, ..Default::default() };
        assert_eq!(total(&v), 100.0, "no air conditioner");
        assert_eq!(summary(&v), "100 W, Eco, ₱1.20 per hour");
        v.ac_w = Some(2500.0);
        v.profile.clear();
        assert_eq!(summary(&v), "2600 W, Mixed limits, ₱1.20 per hour");
        v.resting = true;
        assert!(summary(&v).ends_with("while nobody is at the PC"));
        v.online = false;
        assert_eq!(summary(&v), "Idle is not running", "no old numbers");
    }

    #[test]
    fn the_island_keeps_its_width() {
        let sh = Gfx::fonts().unwrap();
        let width = |v: View| bar::size(&state(v), &sh, screen(720.0), Island::Idle).0;
        let at = |w: f32| View { online: true, pc_w: w, ..Default::default() };
        let w = width(at(100.0));
        assert!(w > 0.0);
        for other in [at(7.0), at(111.0), at(988.0), at(8888.0), View { resting: true, ..at(100.0) }, View::default()] {
            assert_eq!(width(other.clone()), w, "{other:?}");
        }
    }

    #[test]
    fn the_island_is_one_button_with_a_name_and_a_tip() {
        let st = state(full());
        let sh = Gfx::fonts().unwrap();
        let (_queue, gfx) = gfx();
        let ctx = screen(720.0);
        let (w, h) = bar::size(&st, &sh, ctx, Island::Idle);
        let mut all = vec![];
        gfx.offscreen(w as u32, h as u32, 1.0, |p| {
            let mut ui = Ui::new(p, &st, ctx);
            bar::draw(&mut ui, Island::Idle);
            all = ui.out.spots;
        })
        .unwrap();
        assert_eq!(all.len(), 1);
        assert!(matches!(&all[0].act, Act::Toggle(What::Widget(Island::Idle))));
        assert_eq!(all[0].label, "Idle");
        assert!(matches!(all[0].alt, Act::Open(What::Menu(Menu::Bar))), "right click offers to hide it");
        assert_eq!(all[0].tip.as_deref(), Some(summary(&st.idle).as_str()));
    }

    #[test]
    fn every_button_asks_for_one_thing() {
        let mut v = full();
        v.more.as_mut().unwrap().paused_until = None;
        let got = cmds(&state(v.clone()));
        let want = |label: &str, c: Cmd| assert!(got.contains(&(label.to_string(), c.clone())), "{label} {c:?} in {got:?}");
        for p in &v.profiles {
            want(p, Cmd::Profile(p.clone()));
        }
        want("Pause the idle profile for an hour", Cmd::Pause(Some(3600)));
        want("Air conditioner", Cmd::AcOn(false));
        for (label, m) in [("Auto", AcMode::Auto), ("Cool", AcMode::Cool), ("Dry", AcMode::Dry), ("Fan", AcMode::Fan), ("Heat", AcMode::Heat)] {
            want(label, Cmd::AcMode(m));
        }
        want("Raise temperature", Cmd::AcSet(25));
        want("Lower temperature", Cmd::AcSet(23));
        for (label, m) in [("Off", 0), ("30 min", 30), ("1 h", 60), ("2 h", 120), ("4 h", 240)] {
            want(label, Cmd::AcOffIn(m));
        }
        want("Open Idle", Cmd::Show);
        assert_eq!(got.len(), v.profiles.len() + 1 + 1 + 5 + 2 + 5 + 1);
        assert!(cmds(&state(full())).contains(&("End pause".to_string(), Cmd::Pause(None))));
    }

    #[test]
    fn temperature_stays_in_its_range() {
        for (set, label) in [(*SET_C.start(), "Lower temperature"), (*SET_C.end(), "Raise temperature")] {
            let mut v = full();
            v.more.as_mut().unwrap().ac.as_mut().unwrap().set_c = set;
            let all = spots(&state(v));
            assert!(matches!(all.iter().find(|s| s.label == label).unwrap().act, Act::None));
        }
    }

    #[test]
    fn what_is_missing_is_left_out() {
        let mut v = full();
        v.more.as_mut().unwrap().ac = None;
        v.ac_w = None;
        assert!(cmds(&state(v)).iter().all(|(_, c)| !matches!(c, Cmd::AcOn(_) | Cmd::AcSet(_) | Cmd::AcMode(_) | Cmd::AcOffIn(_))));
        // The panel has just opened: profiles are known, the rest is on its way.
        let waiting = View { more: None, ..full() };
        assert!(cmds(&state(waiting)).iter().all(|(_, c)| matches!(c, Cmd::Profile(_) | Cmd::Show)));
        let gone = View { online: false, ..full() };
        assert!(spots(&state(gone)).is_empty());
    }

    #[test]
    fn the_panel_fits_the_screen() {
        let sh = Gfx::fonts().unwrap();
        let what = What::Widget(Island::Idle);
        // 1080 px at 150 %.
        for h in [720.0, 600.0] {
            let (_, tall) = views::size(&state(full()), &sh, screen(h), &what);
            assert!(tall <= h - 90.0, "{tall} on {h}");
        }
        let off = views::size(&state(View::default()), &sh, screen(720.0), &what).1;
        assert!(off < 160.0, "{off}");
        let mut small = full();
        (small.more, small.error, small.holders, small.resting, small.refused) = (None, None, vec![], false, false);
        assert!(views::size(&state(small), &sh, screen(720.0), &what).1 < 400.0);
    }
}
