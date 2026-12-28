//! What Idle, the user's own power dashboard, says about this PC and the air conditioner. Nothing here opens a socket.
use serde::Deserialize;
use std::collections::BTreeMap;

/// What the island and its panel show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// Idle answers. Everything else is the last known while it does not.
    pub online: bool,
    /// Estimated draw of the PC at the wall, W.
    pub pc_w: f32,
    /// Estimated draw of the air conditioner, W. None without one, or while it does not answer.
    pub ac_w: Option<f32>,
    /// The cost of an hour at the current draw, in `currency`.
    pub hour_cost: f64,
    /// `PHP`, `USD` or `JPY`.
    pub currency: String,
    /// The profile whose limits are in force. Empty when programs mix several.
    pub profile: String,
    /// In Idle's order.
    pub profiles: Vec<String>,
    /// Programs that replace the chosen profile's limits.
    pub holders: Vec<String>,
    /// The idle profile is on because nobody is at the PC.
    pub resting: bool,
    /// The hardware refused the limits.
    pub refused: bool,
    /// Only while the panel is open.
    pub more: Option<More>,
    /// The last command failed, in Idle's own words. Cleared by the next one that works.
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct More {
    pub cpu_w: f32,
    pub gpu_w: Option<f32>,
    /// PC and air conditioner together, kWh and cost.
    pub today: Spent,
    /// The current bill period, or the calendar month before the first bill.
    pub month: Spent,
    /// What the period is heading for.
    pub month_expected: Spent,
    /// Seconds since 1970, UTC, while the idle profile is paused.
    pub paused_until: Option<i64>,
    /// Watts at the wall, a value a minute, oldest first, at most the last hour.
    pub recent: Vec<f32>,
    pub ac: Option<Ac>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent {
    pub kwh: f64,
    pub cost: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ac {
    pub on: bool,
    pub mode: AcMode,
    /// °C, as set.
    pub set_c: i32,
    /// A change is on its way. `on`, `mode` and `set_c` already show what was asked for.
    pub waiting: bool,
    /// Seconds since 1970, UTC, when the off timer ends.
    pub off_at: Option<i64>,
    /// The unit does not answer, or reports a fault.
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcMode {
    Auto,
    Cool,
    Dry,
    Fan,
    Heat,
}

/// What the user can ask for. Each comes from a click.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Profile(String),
    /// Keep the idle profile away for so many seconds. None ends the pause.
    Pause(Option<u32>),
    AcOn(bool),
    AcMode(AcMode),
    AcSet(i32),
    /// Turn the air conditioner off after so many minutes. 0 ends the timer.
    AcOffIn(u32),
    /// Bring up Idle's own window.
    Show,
}

/// The lowest and highest temperature that can be set, °C.
pub const SET_C: std::ops::RangeInclusive<i32> = 16..=30;

// What Idle answers, and what it is asked.

/// The loopback port Idle serves on.
pub const PORT: u16 = 32118;

/// The longest pause and the longest off timer Idle takes, in seconds and minutes.
const PAUSE_MAX: u32 = 4 * 3600;
const OFF_IN_MAX: u32 = 24 * 60;

fn watts(w: f64) -> f32 {
    w.max(0.0).round() as f32
}
fn rounded(v: f64, to: f64) -> f64 {
    (v * to).round() / to
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Status {
    wall_w: f64,
    #[serde(rename = "ACW")]
    acw: Option<f64>,
    #[serde(default)]
    hour_cost: f64,
    #[serde(default)]
    currency: String,
    #[serde(default)]
    profile: String,
    // Go writes an empty list as null.
    holders: Option<Vec<String>>,
    #[serde(default)]
    failed: bool,
    profiles: Option<Vec<String>>,
    #[serde(default)]
    resting: bool,
}

/// Take `GET /api/status` into the view, which is then online. False, with the view untouched, for anything else.
pub fn status(json: &str, view: &mut View) -> bool {
    let Ok(s) = serde_json::from_str::<Status>(json) else { return false };
    view.online = true;
    view.pc_w = watts(s.wall_w);
    view.ac_w = s.acw.map(watts);
    // Priced again from the whole watts, so that noise in them does not change it.
    let drawn = s.wall_w + s.acw.unwrap_or(0.0);
    let whole = f64::from(view.pc_w + view.ac_w.unwrap_or(0.0));
    view.hour_cost = if drawn > 0.0 { rounded(s.hour_cost / drawn * whole, 10_000.0) } else { 0.0 };
    view.currency = s.currency;
    view.profile = s.profile;
    view.profiles = s.profiles.unwrap_or_default();
    view.holders = s.holders.unwrap_or_default();
    view.resting = s.resting;
    view.refused = s.failed;
    true
}

/// Energy in kWh per load over a span.
type Period = Option<BTreeMap<String, f64>>;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    tariff: f64,
    tariff_currency: String,
    currency: String,
    #[serde(rename = "perUSD")]
    per_usd: Option<BTreeMap<String, f64>>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Summary {
    today: Period,
    month: Period,
    projected_month: Period,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    settings: Settings,
    summary: Summary,
    paused_until: Option<String>,
}

/// What `GET /api/state` adds to the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub today: Spent,
    pub month: Spent,
    pub month_expected: Spent,
    pub paused_until: Option<i64>,
}

/// Priced as Idle's dashboard does: every load together, at the tariff, converted through US dollars.
pub fn totals(json: &str) -> Option<Totals> {
    let s: Snapshot = serde_json::from_str(json).ok()?;
    let rates = s.settings.per_usd.unwrap_or_default();
    let rate = |c: &str| rates.get(c).copied().filter(|r| *r > 0.0);
    let price = match (rate(&s.settings.tariff_currency), rate(&s.settings.currency)) {
        (Some(from), Some(to)) => s.settings.tariff / from * to,
        _ => 0.0,
    };
    let spent = |p: Period| {
        let kwh: f64 = p.iter().flatten().filter(|(load, _)| matches!(load.as_str(), "pc" | "ac")).map(|(_, k)| k).sum();
        Spent { kwh: rounded(kwh, 100.0), cost: rounded(kwh * price, 100.0) }
    };
    Some(Totals { today: spent(s.summary.today), month: spent(s.summary.month), month_expected: spent(s.summary.projected_month), paused_until: s.paused_until.as_deref().and_then(moment) })
}

/// Seconds since 1970 for a time as Go writes it, such as `2026-12-28T15:04:05.5+08:00`. None for Go's zero time.
fn moment(s: &str) -> Option<i64> {
    let day = crate::date::Date::parse(s.get(..10)?)?;
    let number = |from: usize| s.get(from..from + 2)?.parse::<i64>().ok();
    if day.y <= 1 {
        return None;
    }
    let time = number(11)? * 3600 + number(14)? * 60 + number(17)?;
    let zone = s.get(19..)?.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone.as_bytes().first()? {
        b'Z' => 0,
        sign @ (b'+' | b'-') => {
            let part = |from: usize| zone.get(from..from + 2)?.parse::<i64>().ok();
            let seconds = part(1)? * 3600 + part(4)? * 60;
            if *sign == b'-' {
                -seconds
            } else {
                seconds
            }
        }
        _ => return None,
    };
    Some(day.days() * 86_400 + time - offset)
}

#[derive(Deserialize)]
struct History {
    recent: Option<Vec<Sample>>,
    minutes: Option<Vec<Minute>>,
}
#[derive(Deserialize)]
struct Minute {
    t: i64,
    #[serde(rename = "wallW")]
    wall_w: f64,
}
#[derive(Deserialize)]
struct Sample {
    t: i64,
    cpu: Option<Power>,
    gpu: Option<Power>,
    ac: Option<Reading>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Power {
    power_w: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reading {
    error: Option<String>,
    #[serde(default)]
    on: bool,
    #[serde(default)]
    mode: i64,
    #[serde(default)]
    set_c: i32,
    #[serde(default)]
    fault_code: i64,
    timer_off_at: Option<i64>,
    target: Option<Target>,
}
#[derive(Deserialize)]
struct Target {
    set: Option<BTreeMap<String, i64>>,
    #[serde(default)]
    at: i64,
    #[serde(default)]
    state: String,
    error: Option<String>,
}

/// What `GET /api/history` adds to the panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// When the newest sample was taken, in milliseconds since 1970. 0 before the first.
    pub at_ms: i64,
    pub cpu_w: f32,
    pub gpu_w: Option<f32>,
    pub recent: Vec<f32>,
    pub ac: Option<Ac>,
    /// A change the unit did not take: when it was asked for, in milliseconds, and Idle's words.
    pub ac_failed: Option<(i64, String)>,
}

fn mode_of(n: i64) -> AcMode {
    match n {
        1 => AcMode::Cool,
        2 => AcMode::Dry,
        3 => AcMode::Fan,
        4 => AcMode::Heat,
        _ => AcMode::Auto,
    }
}
fn mode_number(mode: AcMode) -> i64 {
    match mode {
        AcMode::Auto => 0,
        AcMode::Cool => 1,
        AcMode::Dry => 2,
        AcMode::Fan => 3,
        AcMode::Heat => 4,
    }
}

pub fn live(json: &str) -> Option<Live> {
    let h: History = serde_json::from_str(json).ok()?;
    let minutes = h.minutes.unwrap_or_default();
    let sample = h.recent.and_then(|mut r| r.pop());
    let now = sample.as_ref().map(|s| s.t).or_else(|| minutes.last().map(|m| m.t)).unwrap_or(0);
    let mut recent: Vec<f32> = minutes.iter().rev().take_while(|m| now - m.t <= 3_600_000).take(60).map(|m| watts(m.wall_w)).collect();
    recent.reverse();
    let mut live = Live { recent, ..Default::default() };
    let Some(s) = sample else { return Some(live) };
    live.at_ms = s.t;
    live.cpu_w = s.cpu.map_or(0.0, |c| watts(c.power_w));
    live.gpu_w = s.gpu.map(|g| watts(g.power_w));
    live.ac = s.ac.map(|r| {
        let fault = (r.fault_code != 0).then(|| format!("The unit reports fault {}", r.fault_code));
        let error = r.error.filter(|e| !e.is_empty()).or(fault);
        let mut ac = Ac { on: r.on, mode: mode_of(r.mode), set_c: r.set_c, waiting: false, off_at: r.timer_off_at.filter(|t| *t > 0).map(|t| t / 1000), error };
        match r.target {
            Some(t) if t.state == "failed" => live.ac_failed = t.error.map(|e| (t.at, e)),
            Some(t) => {
                let set = t.set.unwrap_or_default();
                ac.waiting = true;
                ac.on = set.get("Pow").map_or(ac.on, |v| *v != 0);
                ac.mode = set.get("Mod").map_or(ac.mode, |v| mode_of(*v));
                ac.set_c = set.get("SetTem").map_or(ac.set_c, |v| *v as i32);
            }
            None => {}
        }
        ac
    });
    Some(live)
}

/// Show what an air conditioner command asks for, before a reading carries it. `now` is when it was asked.
pub fn expect(ac: &mut Ac, cmd: &Cmd, now: i64) {
    match cmd {
        Cmd::AcOn(on) => {
            ac.on = *on;
            if !on {
                ac.off_at = None;
            }
        }
        Cmd::AcMode(mode) => ac.mode = *mode,
        Cmd::AcSet(c) => ac.set_c = (*c).clamp(*SET_C.start(), *SET_C.end()),
        Cmd::AcOffIn(minutes) => ac.off_at = (*minutes > 0).then(|| now + i64::from((*minutes).min(OFF_IN_MAX)) * 60),
        Cmd::Profile(_) | Cmd::Pause(_) | Cmd::Show => return,
    }
    ac.waiting = true;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    pub path: String,
    /// JSON.
    pub body: Option<String>,
}

/// Every byte that could mean something in a path is written as `%XX`.
fn segment(s: &str) -> String {
    let dots = s.bytes().all(|b| b == b'.');
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_~".contains(&b) || (b == b'.' && !dots) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn request(cmd: &Cmd) -> Request {
    let ask = |method, path: &str, body: Option<String>| Request { method, path: path.into(), body };
    let set = |column: &str, value: i64| ask("POST", "/api/ac/command", Some(format!("{{\"{column}\":{value}}}")));
    match cmd {
        Cmd::Profile(name) => ask("POST", &format!("/api/profiles/{}/apply", segment(name)), None),
        Cmd::Pause(Some(seconds)) => ask("PUT", "/api/pause", Some(format!("{{\"seconds\":{}}}", (*seconds).clamp(1, PAUSE_MAX)))),
        Cmd::Pause(None) => ask("DELETE", "/api/pause", None),
        Cmd::AcOn(on) => set("Pow", i64::from(*on)),
        Cmd::AcMode(mode) => set("Mod", mode_number(*mode)),
        Cmd::AcSet(c) => set("SetTem", i64::from((*c).clamp(*SET_C.start(), *SET_C.end()))),
        Cmd::AcOffIn(minutes) => ask("PUT", "/api/ac/timer", Some(format!("{{\"minutes\":{}}}", (*minutes).min(OFF_IN_MAX)))),
        Cmd::Show => ask("POST", "/api/app/show", None),
    }
}

/// Why Idle refused, in its own words. Its handlers answer `{"error": "..."}`, its guard plain text.
pub fn refusal(code: u32, body: &str) -> String {
    let said = serde_json::from_str::<serde_json::Value>(body).ok().and_then(|v| v["error"].as_str().map(String::from));
    let said = said.unwrap_or_else(|| body.trim().to_string());
    if said.is_empty() {
        format!("HTTP {code}")
    } else {
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = r#"{"WallW":212.6,"ACW":540.4,"HourCost":12.65,"Currency":"PHP","Profile":"Quiet","Over":"","Holders":null,"Failed":false,"Profiles":["Stock","Quiet"],"Resting":true}"#;

    #[test]
    fn a_status_fills_the_view_with_whole_watts() {
        let mut v = View::default();
        assert!(status(STATUS, &mut v));
        assert!(v.online && v.resting && !v.refused);
        assert_eq!((v.pc_w, v.ac_w, v.currency.as_str(), v.profile.as_str()), (213.0, Some(540.0), "PHP", "Quiet"));
        assert_eq!(v.profiles, ["Stock", "Quiet"]);
        assert!(v.holders.is_empty());
        // The same whole watts price the same.
        let mut noisy = View::default();
        let other = STATUS.replace("212.6", "213.4").replace("540.4", "539.6").replace("12.65", &(12.65 * 753.0 / 753.0).to_string());
        assert!(status(&other, &mut noisy));
        assert_eq!(noisy.hour_cost, v.hour_cost);
    }

    #[test]
    fn a_status_without_an_ac_or_with_holders() {
        let mut v = View::default();
        assert!(status(r#"{"WallW":80,"ACW":null,"HourCost":1.344,"Currency":"USD","Profile":"","Over":"Quiet","Holders":["render"],"Failed":true,"Profiles":null,"Resting":false}"#, &mut v));
        assert_eq!((v.ac_w, v.profile.as_str(), v.refused), (None, "", true));
        assert_eq!(v.holders, ["render"]);
        assert!(v.profiles.is_empty());
        assert!(status(r#"{"WallW":0}"#, &mut v));
        assert_eq!((v.pc_w, v.hour_cost), (0.0, 0.0));
    }

    #[test]
    fn a_bad_status_changes_nothing() {
        let mut v = View::default();
        for bad in ["", "unknown host", "{}", "[1]", r#"{"error":"no"}"#] {
            assert!(!status(bad, &mut v), "{bad}");
        }
        assert_eq!(v, View::default());
    }

    fn state_json(currency: &str, paused: &str) -> String {
        format!(
            r#"{{"settings":{{"tariff":16.0,"tariffCurrency":"PHP","currency":"{currency}","perUSD":{{"PHP":58,"USD":1,"JPY":150}}}},
            "summary":{{"today":{{"pc":2.0,"ac":3.8}},"month":{{"pc":29}},"projectedMonth":{{}},"year":{{"pc":900}}}}{paused}}}"#
        )
    }

    #[test]
    fn totals_add_the_loads_and_convert_the_cost() {
        let t = totals(&state_json("PHP", "")).unwrap();
        assert_eq!(t.today, Spent { kwh: 5.8, cost: 92.8 });
        assert_eq!(t.month, Spent { kwh: 29.0, cost: 464.0 });
        assert_eq!(t.month_expected, Spent::default());
        assert_eq!(t.paused_until, None);
        assert_eq!(totals(&state_json("USD", "")).unwrap().month.cost, 8.0);
        assert_eq!(totals(&state_json("JPY", "")).unwrap().month.cost, 1200.0);
        // No rate, no price.
        assert_eq!(totals(&state_json("EUR", "")).unwrap().month, Spent { kwh: 29.0, cost: 0.0 });
    }

    #[test]
    fn totals_cope_with_what_is_missing() {
        let t = totals(r#"{"settings":{"perUSD":null},"summary":{"today":null},"ac":null,"gpu":null,"holds":null}"#).unwrap();
        assert_eq!(t, Totals::default());
        assert!(totals("{}").is_none());
    }

    #[test]
    fn go_times() {
        assert_eq!(moment("1970-01-02T00:00:00Z"), Some(86_400));
        assert_eq!(moment("2026-12-28T15:04:05.123456+08:00"), moment("2026-12-28T07:04:05Z"));
        assert_eq!(moment("2026-12-28T03:04:05-04:00"), moment("2026-12-28T07:04:05Z"));
        for no in ["0001-01-01T00:00:00Z", "", "soon", "2026-12-28", "2026-12-28T15:04:05"] {
            assert_eq!(moment(no), None, "{no}");
        }
        let t = totals(&state_json("PHP", r#","pausedUntil":"1970-01-01T01:00:00Z""#)).unwrap();
        assert_eq!(t.paused_until, Some(3600));
        assert_eq!(totals(&state_json("PHP", r#","pausedUntil":"0001-01-01T00:00:00Z""#)).unwrap().paused_until, None);
    }

    fn history_json(ac: &str, gpu: &str) -> String {
        format!(
            r#"{{"recent":[{{"t":7190000,"wallW":1,"cpu":{{"powerW":1}}}},{{"t":7200000,"wallW":200,"cpu":{{"powerW":45.6,"util":3,"clockMHz":4000}}{gpu}{ac},"profile":"Quiet"}}],
            "minutes":[{{"t":1000,"wallW":999}},{{"t":7080000,"wallW":100.4,"cpuW":1,"gpuW":1}},{{"t":7140000,"wallW":101.6,"cpuW":1,"gpuW":1}}]}}"#
        )
    }

    #[test]
    fn the_newest_sample_and_the_last_hour() {
        let l = live(&history_json("", r#","gpu":{"powerW":31.5,"limitW":300}"#)).unwrap();
        assert_eq!((l.at_ms, l.cpu_w, l.gpu_w), (7_200_000, 46.0, Some(32.0)));
        assert_eq!(l.recent, [100.0, 102.0]);
        assert_eq!(l.ac, None);
        assert_eq!(live(&history_json("", "")).unwrap().gpu_w, None);
        assert_eq!(live(r#"{"recent":null,"minutes":null}"#), Some(Live::default()));
        assert!(live("no").is_none());
    }

    #[test]
    fn at_most_sixty_minutes() {
        let minutes: Vec<String> = (0..90).map(|i| format!(r#"{{"t":{},"wallW":{i}}}"#, i * 1000)).collect();
        let l = live(&format!(r#"{{"minutes":[{}]}}"#, minutes.join(","))).unwrap();
        assert_eq!((l.recent.len(), l.recent[0], l.recent[59]), (60, 30.0, 89.0));
    }

    #[test]
    fn an_air_conditioner_reading() {
        let ac = |json: &str| live(&history_json(json, "")).unwrap();
        let plain = ac(r#","ac":{"at":1,"on":true,"mode":1,"setC":24,"fan":0,"timerOffAt":9000000}"#).ac.unwrap();
        assert_eq!(plain, Ac { on: true, mode: AcMode::Cool, set_c: 24, waiting: false, off_at: Some(9000), error: None });
        let asked = ac(r#","ac":{"at":1,"on":false,"mode":1,"setC":24,"target":{"set":{"Pow":1,"Mod":4,"SetTem":27},"at":5,"state":"waiting"}}"#).ac.unwrap();
        assert_eq!((asked.on, asked.mode, asked.set_c, asked.waiting), (true, AcMode::Heat, 27, true));
        let failed = ac(r#","ac":{"at":1,"on":false,"mode":2,"setC":20,"target":{"set":{"Pow":1},"at":5,"state":"failed","error":"The unit didn't take power"}}"#);
        assert_eq!(failed.ac_failed, Some((5, "The unit didn't take power".into())));
        let failed = failed.ac.unwrap();
        assert_eq!((failed.on, failed.waiting, failed.mode), (false, false, AcMode::Dry));
        assert_eq!(ac(r#","ac":{"at":1,"error":"no answer","on":false,"mode":0,"setC":0}"#).ac.unwrap().error.as_deref(), Some("no answer"));
        assert_eq!(ac(r#","ac":{"at":1,"on":true,"mode":3,"setC":24,"faultCode":7}"#).ac.unwrap().error.as_deref(), Some("The unit reports fault 7"));
    }

    #[test]
    fn what_was_asked_shows_at_once() {
        let mut ac = Ac { on: true, mode: AcMode::Cool, set_c: 24, waiting: false, off_at: Some(5), error: None };
        expect(&mut ac, &Cmd::Show, 100);
        assert!(!ac.waiting);
        expect(&mut ac, &Cmd::AcSet(99), 100);
        expect(&mut ac, &Cmd::AcMode(AcMode::Fan), 100);
        expect(&mut ac, &Cmd::AcOffIn(2), 100);
        assert_eq!((ac.set_c, ac.mode, ac.off_at, ac.waiting), (30, AcMode::Fan, Some(220), true));
        expect(&mut ac, &Cmd::AcOn(false), 100);
        assert_eq!((ac.on, ac.off_at), (false, None));
    }

    #[test]
    fn every_command() {
        let check = |cmd: Cmd, method: &str, path: &str, body: Option<&str>| {
            let r = request(&cmd);
            assert_eq!((r.method, r.path.as_str(), r.body.as_deref()), (method, path, body), "{cmd:?}");
        };
        check(Cmd::Profile("Quiet".into()), "POST", "/api/profiles/Quiet/apply", None);
        check(Cmd::Profile("My game/1?#%".into()), "POST", "/api/profiles/My%20game%2F1%3F%23%25/apply", None);
        check(Cmd::Profile("静か".into()), "POST", "/api/profiles/%E9%9D%99%E3%81%8B/apply", None);
        check(Cmd::Profile("..".into()), "POST", "/api/profiles/%2E%2E/apply", None);
        check(Cmd::Pause(Some(3600)), "PUT", "/api/pause", Some(r#"{"seconds":3600}"#));
        check(Cmd::Pause(Some(999_999)), "PUT", "/api/pause", Some(r#"{"seconds":14400}"#));
        check(Cmd::Pause(None), "DELETE", "/api/pause", None);
        check(Cmd::AcOn(true), "POST", "/api/ac/command", Some(r#"{"Pow":1}"#));
        check(Cmd::AcOn(false), "POST", "/api/ac/command", Some(r#"{"Pow":0}"#));
        for (mode, n) in [(AcMode::Auto, 0), (AcMode::Cool, 1), (AcMode::Dry, 2), (AcMode::Fan, 3), (AcMode::Heat, 4)] {
            check(Cmd::AcMode(mode), "POST", "/api/ac/command", Some(&format!(r#"{{"Mod":{n}}}"#)));
        }
        check(Cmd::AcSet(24), "POST", "/api/ac/command", Some(r#"{"SetTem":24}"#));
        check(Cmd::AcSet(3), "POST", "/api/ac/command", Some(r#"{"SetTem":16}"#));
        check(Cmd::AcSet(45), "POST", "/api/ac/command", Some(r#"{"SetTem":30}"#));
        check(Cmd::AcOffIn(90), "PUT", "/api/ac/timer", Some(r#"{"minutes":90}"#));
        check(Cmd::AcOffIn(0), "PUT", "/api/ac/timer", Some(r#"{"minutes":0}"#));
        check(Cmd::AcOffIn(5000), "PUT", "/api/ac/timer", Some(r#"{"minutes":1440}"#));
        check(Cmd::Show, "POST", "/api/app/show", None);
    }

    #[test]
    fn a_refusal_in_idles_words() {
        assert_eq!(refusal(502, r#"{"error":"no profile is named X"}"#), "no profile is named X");
        assert_eq!(refusal(421, "unknown host\n"), "unknown host");
        assert_eq!(refusal(500, ""), "HTTP 500");
    }
}
