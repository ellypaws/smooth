//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// The section of the bar an island belongs to.
    Align { Middle, Left, Right }
);
choice!(
    /// Where the tray icons that are not on the bar are.
    HiddenTray { Quick, Popup, Both }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(
    /// What clicking the wallpaper island does.
    WallpaperClick { Choose, Desktop }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
    ShowDesktop,
    Discord,
    Idle,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Tray,
        Island::ShowDesktop,
        Island::Discord,
        Island::Idle,
    ];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub discord: DiscordCfg,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiscordCfg {
    /// The user's own application in the developer portal. Public, not a secret.
    pub application_id: String,
    /// The calls of several clients next to each other instead of stacked.
    pub side_by_side: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions.
    pub updates: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// Shadow strength around the bar and panels, 0–1.
    pub shadow: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    /// New windows come out of the icon of their app.
    pub open_from_icon: bool,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    /// Islands in the left and right sections, ordered as in `order`.
    pub left: Vec<Island>,
    pub right: Vec<Island>,
    pub all_screens: bool,
    /// Overrides keyed by the display interface, so rearranging screens keeps their settings.
    pub screens: BTreeMap<String, ScreenBar>,
    /// Overrides for all screens except the main one.
    pub others: ScreenBar,
    /// Only with more than one bar.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Distance from the screen edge that shows a hidden bar, in device-independent pixels.
    pub reach: f32,
    /// Width at each end of the top edge that never calls a hidden bar, so the window below gets the pointer
    /// and the clicks. In device-independent pixels.
    pub corner_left: f32,
    pub corner_right: f32,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    pub wallpaper_click: WallpaperClick,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Apps moved to a Start category by hand, by app id.
    pub start_categories: BTreeMap<String, crate::categories::Category>,
    /// All apps in Start as one list instead of by category.
    pub start_grid: bool,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
    /// Where the other icons are. The popup opens from a button next to the pinned ones.
    pub hidden_tray: HiddenTray,
    /// Folders among the pins of Start. Last, as TOML wants lists of tables after plain values.
    pub start_folders: Vec<crate::start::StartFolder>,
}

/// The islands of a bar, their order, and which are in the left and right sections.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Islands {
    pub order: Vec<Island>,
    pub left: Vec<Island>,
    pub right: Vec<Island>,
}

impl Islands {
    pub fn align(&self, i: Island) -> Align {
        match i {
            _ if self.left.contains(&i) => Align::Left,
            _ if self.right.contains(&i) => Align::Right,
            _ => Align::Middle,
        }
    }
    pub fn set_align(&mut self, i: Island, to: Align) {
        self.left.retain(|x| *x != i);
        self.right.retain(|x| *x != i);
        match to {
            Align::Middle => {}
            Align::Left => self.left.push(i),
            Align::Right => self.right.push(i),
        }
    }
    /// Show an island there, or take it off the bar.
    pub fn place(&mut self, i: Island, to: Option<Align>) {
        match to {
            None => self.order.retain(|x| *x != i),
            Some(to) => {
                if !self.order.contains(&i) {
                    self.order.push(i);
                }
                self.set_align(i, to);
            }
        }
    }
    /// Whether both look the same. The sections remember islands that are off, and those do not count.
    fn same(&self, other: &Islands) -> bool {
        self.order == other.order && self.order.iter().all(|i| self.align(*i) == other.align(*i))
    }
    fn repair(&mut self, musts: &[(Island, usize)]) {
        let mut seen = std::collections::HashSet::new();
        self.order.retain(|i| seen.insert(*i));
        seen.clear();
        self.left.retain(|i| seen.insert(*i));
        self.right.retain(|i| seen.insert(*i));
        for (must, at) in musts {
            if !self.order.contains(must) {
                self.order.insert((*at).min(self.order.len()), *must);
            }
        }
    }
}

/// Which screens a setting applies to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// The shared settings, used where nothing overrides them.
    #[default]
    All,
    /// All screens except the main one.
    Others,
    /// One screen, by its key.
    Screen(String),
}

/// Missing values follow the shared settings, including subsequent changes. A screen that is not the main one
/// follows those of the others first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenBar {
    pub disabled: bool,
    pub edge: Option<Edge>,
    pub reach: Option<f32>,
    pub corner_left: Option<f32>,
    pub corner_right: Option<f32>,
    pub islands: Option<Islands>,
    pub hide: Option<Hide>,
    pub step_aside: Option<bool>,
    /// Apps pinned to this screen alone, on top of the shared pins.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<String>,
}

/// Where a dragged tray icon would go.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum TrayDrop {
    /// Letting go changes nothing.
    #[default]
    Keep,
    /// Pinned before that pin, or last.
    Before(Option<String>),
    /// Off the bar.
    Out,
}

impl Bar {
    fn of<T>(&self, key: &str, main: bool, get: impl Fn(&ScreenBar) -> Option<T>) -> Option<T> {
        self.screens.get(key).and_then(&get).or_else(|| if main { None } else { get(&self.others) })
    }
    pub fn screen_pins(&self, key: &str) -> &[String] {
        self.screens.get(key).map_or(&[], |s| &s.pins)
    }
    pub fn pin_on_screen(&mut self, key: &str, id: &str, on: bool) {
        let pins = &mut self.screens.entry(key.to_owned()).or_default().pins;
        pins.retain(|p| p != id);
        if on {
            pins.push(id.to_owned());
        }
        self.screens.retain(|_, s| *s != ScreenBar::default());
    }
    pub fn hide_on(&self, key: &str, main: bool) -> Hide {
        self.of(key, main, |s| s.hide).unwrap_or(self.hide)
    }
    pub fn edge_on(&self, key: &str, main: bool) -> Edge {
        self.of(key, main, |s| s.edge).unwrap_or(self.edge)
    }
    pub fn reach_on(&self, key: &str, main: bool) -> f32 {
        self.of(key, main, |s| s.reach).unwrap_or(self.reach)
    }
    /// The free widths of the left and right corner. A bottom bar has no window buttons under it.
    pub fn corners_on(&self, key: &str, main: bool) -> (f32, f32) {
        if self.edge_on(key, main) != Edge::Top {
            return (0.0, 0.0);
        }
        (self.corner_on(key, main, false), self.corner_on(key, main, true))
    }
    pub fn corner_on(&self, key: &str, main: bool, right: bool) -> f32 {
        if right {
            self.of(key, main, |s| s.corner_right).unwrap_or(self.corner_right)
        } else {
            self.of(key, main, |s| s.corner_left).unwrap_or(self.corner_left)
        }
    }
    pub fn set_corner(&mut self, right: bool, v: f32, scope: &Scope, main_key: &str) {
        if right {
            self.corner_right = self.put(v, self.corner_right, scope, main_key, |s| &mut s.corner_right);
        } else {
            self.corner_left = self.put(v, self.corner_left, scope, main_key, |s| &mut s.corner_left);
        }
    }
    fn shared(&self) -> Islands {
        Islands { order: self.order.clone(), left: self.left.clone(), right: self.right.clone() }
    }
    pub fn islands_on(&self, key: &str, main: bool) -> Islands {
        self.of(key, main, |s| s.islands.clone()).unwrap_or_else(|| self.shared())
    }
    /// Whether a choice for `scope` replaces what this screen had of its own.
    fn covers(scope: &Scope, key: &str, main_key: &str) -> bool {
        *scope == Scope::All || *scope == Scope::Others && key != main_key
    }
    /// Set one thing for a scope and forget what no longer differs. Returns the shared value.
    fn put<T: Copy + PartialEq>(&mut self, v: T, shared: T, scope: &Scope, main_key: &str, own: fn(&mut ScreenBar) -> &mut Option<T>) -> T {
        let shared = if *scope == Scope::All { v } else { shared };
        match scope {
            Scope::All => *own(&mut self.others) = None,
            Scope::Others => *own(&mut self.others) = Some(v).filter(|v| *v != shared),
            Scope::Screen(key) => *own(self.screens.entry(key.clone()).or_default()) = Some(v),
        }
        let rest = own(&mut self.others).unwrap_or(shared);
        for (key, s) in &mut self.screens {
            let base = if key == main_key { shared } else { rest };
            let o = own(s);
            *o = o.filter(|v| *v != base && !Self::covers(scope, key, main_key));
        }
        self.screens.retain(|_, s| *s != ScreenBar::default());
        shared
    }
    pub fn set_edge(&mut self, v: Edge, scope: &Scope, main_key: &str) {
        self.edge = self.put(v, self.edge, scope, main_key, |s| &mut s.edge);
    }
    pub fn set_hide(&mut self, v: Hide, scope: &Scope, main_key: &str) {
        self.hide = self.put(v, self.hide, scope, main_key, |s| &mut s.hide);
    }
    pub fn set_reach(&mut self, v: f32, scope: &Scope, main_key: &str) {
        self.reach = self.put(v, self.reach, scope, main_key, |s| &mut s.reach);
    }
    /// Show an island there, or take it off the bar.
    pub fn place_island(&mut self, i: Island, to: Option<Align>, scope: &Scope, main_key: &str) {
        match scope {
            Scope::All => {
                let mut x = self.shared();
                x.place(i, to);
                self.set_shared(x);
                self.others.islands.iter_mut().for_each(|x| x.place(i, to));
            }
            Scope::Others => {
                let mut x = self.islands_on("", false);
                x.place(i, to);
                self.others.islands = Some(x);
            }
            Scope::Screen(key) => {
                let mut x = self.islands_on(key, key == main_key);
                x.place(i, to);
                self.screens.entry(key.clone()).or_default().islands = Some(x);
            }
        }
        for (_, s) in self.screens.iter_mut().filter(|s| Self::covers(scope, s.0, main_key)) {
            s.islands.iter_mut().for_each(|x| x.place(i, to));
        }
        let shared = self.shared();
        self.others.islands = self.others.islands.take().filter(|x| !x.same(&shared));
        let rest = self.others.islands.clone().unwrap_or_else(|| shared.clone());
        for (key, s) in &mut self.screens {
            s.islands = s.islands.take().filter(|x| !x.same(if key == main_key { &shared } else { &rest }));
        }
        self.screens.retain(|_, s| *s != ScreenBar::default());
    }
    fn set_shared(&mut self, x: Islands) {
        (self.order, self.left, self.right) = (x.order, x.left, x.right);
    }
    /// Change the arrangement on the screens that share a list with this one.
    pub fn arrange(&mut self, key: &str, main: bool, f: impl FnOnce(&mut Islands)) {
        match self.screens.get_mut(key).and_then(|s| s.islands.as_mut()).or(self.others.islands.as_mut().filter(|_| !main)) {
            Some(own) => f(own),
            None => {
                let mut x = self.shared();
                f(&mut x);
                self.set_shared(x);
            }
        }
    }

    /// Screens are in desktop order, main screen first. If all enabled screens were
    /// unplugged, keep the main bar usable without overwriting the saved choices.
    pub fn visible_screens(&self, keys: &[&str]) -> Vec<usize> {
        let mut visible = Vec::new();
        if self.all_screens {
            for (i, key) in keys.iter().enumerate() {
                if !self.screens.get(*key).is_some_and(|s| s.disabled) {
                    visible.push(i);
                }
            }
        }
        if visible.is_empty() && !keys.is_empty() {
            visible.push(0);
        }
        visible
    }

    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.pin_tray_before(key, None);
        }
    }

    /// Pin `key`, or move its pin, so that it stands before the pin `before`, or last.
    pub fn pin_tray_before(&mut self, key: &str, before: Option<&str>) {
        if before == Some(key) {
            return;
        }
        self.tray_pins.retain(|k| k != key);
        let at = before.and_then(|b| self.tray_pins.iter().position(|k| k == b)).unwrap_or(self.tray_pins.len());
        self.tray_pins.insert(at, key.to_owned());
        self.show_tray();
    }
    fn show_tray(&mut self) {
        if !self.order.contains(&Island::Tray) {
            // Lists of single screens were copied before there was a tray.
            let mut shared = self.shared();
            for own in self.screens.values_mut().chain([&mut self.others]).filter_map(|s| s.islands.as_mut()).chain([&mut shared]) {
                if !own.order.contains(&Island::Tray) {
                    let at = own.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                    own.order.insert(at, Island::Tray);
                    own.set_align(Island::Tray, own.align(Island::Status));
                }
            }
            self.set_shared(shared);
        }
    }
    pub fn hide_tray_in(&mut self, place: HiddenTray) {
        self.hidden_tray = place;
        if self.tray_popup() {
            self.show_tray();
        }
    }
    pub fn tray_popup(&self) -> bool {
        self.hidden_tray != HiddenTray::Quick
    }

    /// What letting go of a dragged tray icon does to the pins.
    pub fn drop_tray(&mut self, key: &str, to: &TrayDrop) {
        match to {
            TrayDrop::Keep => {}
            TrayDrop::Before(before) => self.pin_tray_before(key, before.as_deref()),
            TrayDrop::Out => self.tray_pins.retain(|k| k != key),
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
    pub const REACH_MIN: f32 = 2.0;
    /// The height of the bar.
    pub const REACH_MAX: f32 = 58.0;
    /// Minimize, maximize and close together.
    pub const CORNER_RIGHT: f32 = 138.0;
    pub const CORNER_MAX: f32 = 400.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            shadow: 1.0,
            accent: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            open_from_icon: true,
            marquee: true,
            album_colour: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Pill, Apps, Ai],
            left: vec![],
            right: vec![],
            all_screens: true,
            screens: BTreeMap::new(),
            others: ScreenBar::default(),
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reach: Bar::REACH_MIN,
            corner_left: 0.0,
            corner_right: Bar::CORNER_RIGHT,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            wallpaper_click: WallpaperClick::Choose,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            start_categories: BTreeMap::new(),
            start_grid: false,
            tray_pins: vec![],
            hidden_tray: HiddenTray::Quick,
            start_folders: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, claude: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    pub fn set_step_aside(&mut self, v: bool, scope: &Scope, main_key: &str) {
        self.games.step_aside = self.bar.put(v, self.games.step_aside, scope, main_key, |s| &mut s.step_aside);
    }
    pub fn step_aside_on(&self, key: &str, main: bool) -> bool {
        self.bar.of(key, main, |s| s.step_aside).unwrap_or(self.games.step_aside)
    }

    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            discord: section(&t, "discord"),
        };
        c.repair();
        c
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let middle = self.bar.order.len() / 2;
        let mut shared = self.bar.shared();
        shared.repair(&[(Island::Pill, middle), (Island::Status, 0), (Island::Apps, usize::MAX)]);
        self.bar.set_shared(shared);
        for s in self.bar.screens.values_mut().chain([&mut self.bar.others]) {
            // The pill and the clock are optional on individual screens.
            s.islands.iter_mut().for_each(|i| i.repair(&[(Island::Apps, usize::MAX)]));
            s.reach = s.reach.filter(|r| r.is_finite()).map(|r| r.clamp(Bar::REACH_MIN, Bar::REACH_MAX).round());
            for c in [&mut s.corner_left, &mut s.corner_right] {
                *c = c.filter(|c| c.is_finite()).map(|c| c.clamp(0.0, Bar::CORNER_MAX).round());
            }
        }
        if self.bar.tray_popup() {
            // Its button is on the tray island.
            self.bar.show_tray();
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.look.shadow = if self.look.shadow.is_finite() { self.look.shadow.clamp(0.0, 1.0) } else { 1.0 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        self.bar.reach = if self.bar.reach.is_finite() { self.bar.reach.clamp(Bar::REACH_MIN, Bar::REACH_MAX).round() } else { Bar::REACH_MIN };
        for (c, unset) in [(&mut self.bar.corner_left, 0.0), (&mut self.bar.corner_right, Bar::CORNER_RIGHT)] {
            *c = if c.is_finite() { c.clamp(0.0, Bar::CORNER_MAX).round() } else { unset };
        }
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        crate::start::repair(&mut self.bar.start_pins, &mut self.bar.start_folders);
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screen_choices_follow_the_display_and_survive_a_restart() {
        let mut c = Config::parse("[bar]\nhide = 'covered'\n[games]\nstep_aside = false");
        assert_eq!(c.bar.hide_on("desk", true), Hide::Covered);
        assert!(!c.step_aside_on("desk", true));
        c.bar.screens.insert("desk".into(), ScreenBar { hide: Some(Hide::Never), step_aside: Some(true), ..Default::default() });
        c.bar.screens.entry("tv".into()).or_default().disabled = true;
        let mut c = Config::parse(&toml::to_string_pretty(&c).unwrap());
        c.bar.hide = Hide::Always;
        assert_eq!(c.bar.hide_on("desk", true), Hide::Never);
        assert_eq!(c.bar.hide_on("tv", true), Hide::Always);
        assert!(c.step_aside_on("desk", true));
        assert!(!c.step_aside_on("tv", true));
        assert_eq!(c.bar.visible_screens(&["tv", "desk"]), [1]);
        assert_eq!(c.bar.visible_screens(&["desk", "tv", "new"]), [0, 2]);
        c.bar.screens.remove("desk");
        assert_eq!(c.bar.hide_on("desk", true), Hide::Always);
        assert!(!c.step_aside_on("desk", true));
    }

    #[test]
    fn unplugging_the_last_enabled_screen_keeps_one_bar() {
        let mut b = Bar::default();
        b.screens.entry("main".into()).or_default().disabled = true;
        assert_eq!(b.visible_screens(&["main", "second"]), [1]);
        assert_eq!(b.visible_screens(&["main"]), [0]);
        assert_eq!(b.visible_screens(&["main", "second"]), [1]);
        b.all_screens = false;
        assert_eq!(b.visible_screens(&["main", "second"]), [0]);
        assert!(b.visible_screens(&[]).is_empty());
    }

    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn an_island_is_in_one_section_only() {
        let mut c = Config::parse("[bar]\nleft = ['disk', 'disk', 'tray']\nright = ['tray', 'status']");
        assert_eq!((c.bar.left.clone(), c.bar.right.clone()), (vec![Island::Disk, Island::Tray], vec![Island::Status]));
        c.bar.arrange("", true, |i| {
            i.set_align(Island::Tray, Align::Right);
            assert_eq!((i.align(Island::Tray), i.align(Island::Pill)), (Align::Right, Align::Middle));
            i.place(Island::Github, Some(Align::Left));
            i.place(Island::Disk, None);
            assert!(i.order.contains(&Island::Github) && !i.order.contains(&Island::Disk));
            assert_eq!(i.align(Island::Disk), Align::Left, "its section is remembered");
        });
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(saved, c);
    }

    #[test]
    fn a_screen_asks_its_own_settings_then_those_of_the_others() {
        let mut c = Config::parse("[bar]\nedge = 'bottom'\nreach = 20\n[bar.others]\nedge = 'bottom'\nhide = 'always'\n[bar.screens.desk]\nedge = 'top'\nreach = 900");
        assert_eq!((c.bar.edge_on("desk", true), c.bar.edge_on("tv", false)), (Edge::Top, Edge::Bottom));
        assert_eq!((c.bar.hide_on("desk", true), c.bar.hide_on("tv", false)), (Hide::Never, Hide::Always));
        assert_eq!((c.bar.reach_on("desk", true), c.bar.reach_on("tv", false)), (Bar::REACH_MAX, 20.0));
        c.bar.others.islands = Some(Islands { order: vec![Island::Status], ..Default::default() });
        c.bar.arrange("desk", true, |i| i.place(Island::Github, Some(Align::Left)));
        c.repair();
        assert_eq!(c.bar.islands_on("tv", false).order, [Island::Status, Island::Apps], "apps are always kept");
        assert!(c.bar.islands_on("desk", true).order.contains(&Island::Github));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn the_idle_island_is_off_until_placed_and_can_be_hidden_again() {
        let mut c = Config::default();
        let shows = |c: &Config| [("desk", true), ("tv", false)].map(|(k, main)| c.bar.islands_on(k, main).order.contains(&Island::Idle));
        assert_eq!(shows(&c), [false; 2]);
        c.bar.place_island(Island::Idle, Some(Align::Right), &Scope::All, "desk");
        assert_eq!(shows(&c), [true; 2]);
        let text = toml::to_string_pretty(&c).unwrap();
        assert!(text.contains("\"idle\""));
        assert_eq!(Config::parse(&text), c);
        // What a right click on it offers.
        c.bar.place_island(Island::Idle, None, &Scope::Screen("tv".into()), "desk");
        assert_eq!(shows(&c), [true, false]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn the_first_tray_pin_shows_on_screens_with_their_own_islands() {
        let mut b = Bar::default();
        b.place_island(Island::Cpu, None, &Scope::Screen("tv".into()), "desk");
        b.toggle_tray_pin("app:chat:1");
        let shows = |b: &Bar| [("desk", true), ("tv", false)].map(|(k, main)| b.islands_on(k, main).order.contains(&Island::Tray));
        assert_eq!(shows(&b), [true; 2]);
        // Hidden there later, it stays hidden.
        b.place_island(Island::Tray, None, &Scope::Screen("tv".into()), "desk");
        b.toggle_tray_pin("app:mail:1");
        assert_eq!(shows(&b), [true, false]);
    }

    #[test]
    fn a_choice_reaches_exactly_the_screens_it_was_made_for() {
        let edges = |b: &Bar| ["desk", "tv", "new"].map(|k| b.edge_on(k, k == "desk") == Edge::Top);
        let cpu = |b: &Bar| ["desk", "tv", "new"].map(|k| b.islands_on(k, k == "desk").order.contains(&Island::Cpu));
        let (tv, desk) = (Scope::Screen("tv".into()), Scope::Screen("desk".into()));
        let mut b = Bar::default();
        for (scope, want) in [(&tv, [false, true, false]), (&desk, [true, true, false]), (&Scope::Others, [true; 3])] {
            b.set_edge(Edge::Top, scope, "desk");
            b.place_island(Island::Cpu, None, scope, "desk");
            assert_eq!((edges(&b), cpu(&b)), (want, want.map(|x| !x)), "{scope:?}");
        }
        b.place_island(Island::Cpu, Some(Align::Right), &tv, "desk");
        b.set_edge(Edge::Bottom, &tv, "desk");
        assert_eq!((edges(&b), cpu(&b)), ([true, false, true], [false, true, false]));
        // For all screens means all of them, and nothing is left that differs.
        b.set_edge(Edge::Bottom, &Scope::All, "desk");
        b.place_island(Island::Cpu, None, &Scope::All, "desk");
        assert_eq!((edges(&b), cpu(&b)), ([false; 3], [false; 3]));
        assert!(b.screens.is_empty() && b.others == ScreenBar::default(), "{b:?}");
    }

    #[test]
    fn the_touch_zone_stays_within_the_bar() {
        assert_eq!(Config::parse("").bar.reach, Bar::REACH_MIN);
        for (text, reach) in [("0", 2.0), ("24.4", 24.0), ("900", 58.0), ("nan", 2.0)] {
            assert_eq!(Config::parse(&format!("[bar]\nreach = {text}")).bar.reach, reach, "{text}");
        }
    }
    #[test]
    fn shadow_defaults_to_full_and_is_clamped() {
        for (text, shadow) in [("", 1.0), ("shadow = 0.4", 0.4), ("shadow = -1", 0.0), ("shadow = 7", 1.0), ("shadow = nan", 1.0)] {
            assert_eq!(Config::parse(&format!("[look]\n{text}")).look.shadow, shadow, "{text}");
        }
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.bar.start_pins = Some(vec!["folder:f1".into(), "c".into()]);
        c.bar.start_folders = vec![crate::start::StartFolder { id: "f1".into(), name: "Tools".into(), apps: vec!["a".into(), "b".into()] }];
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn start_folders_partial_toml_is_tolerant() {
        let c = Config::parse("[bar]\nstart_pins = [\"folder:f1\", \"c\"]\n\n[[bar.start_folders]]\nid = \"f1\"\napps = [\"a\", \"b\"]\n");
        assert_eq!(c.bar.start_folders.len(), 1);
        assert_eq!(c.bar.start_folders[0].name, "");
        assert_eq!(c.bar.start_folders[0].apps, vec!["a", "b"]);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn dragged_tray_icons_land_where_they_are_dropped() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        let before = |k: &str| TrayDrop::Before(Some(k.into()));
        c.bar.drop_tray("a", &TrayDrop::Before(None));
        assert_eq!(c.bar.tray_pins, ["a"]);
        assert!(c.bar.order.contains(&Island::Tray), "the first pin adds the tray island");
        c.bar.drop_tray("b", &before("a"));
        c.bar.drop_tray("c", &before("a"));
        assert_eq!(c.bar.tray_pins, ["b", "c", "a"]);
        c.bar.drop_tray("a", &before("b"));
        assert_eq!(c.bar.tray_pins, ["a", "b", "c"], "an existing pin moves");
        c.bar.drop_tray("a", &TrayDrop::Before(None));
        assert_eq!(c.bar.tray_pins, ["b", "c", "a"]);
        let was = c.clone();
        c.bar.drop_tray("c", &TrayDrop::Keep);
        c.bar.drop_tray("c", &before("c"));
        c.bar.drop_tray("x", &TrayDrop::Out);
        assert_eq!(c, was);
        c.bar.drop_tray("c", &TrayDrop::Out);
        assert_eq!(c.bar.tray_pins, ["b", "a"]);
    }
    #[test]
    fn choosing_the_popup_adds_the_tray_island() {
        let mut c = Config::default();
        assert!(!c.bar.tray_popup() && !c.bar.order.contains(&Island::Tray));
        for place in [HiddenTray::Popup, HiddenTray::Both] {
            c.bar.hide_tray_in(place);
            assert!(c.bar.tray_popup() && c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
            assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        }
        assert!(Config::parse("[bar]\nhidden_tray = 'popup'").bar.order.contains(&Island::Tray), "also when written by hand");
    }
    #[test]
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}
