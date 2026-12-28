//! Start's automatic categories, close to those of Windows 11: a choice made by hand, then a table
//! of well known apps, then where the program lives and who made it.
use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// In the order they are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Productivity,
    Social,
    Creativity,
    Developer,
    Games,
    Entertainment,
    Utilities,
    Other,
}

impl Category {
    pub const ALL: [Category; 8] =
        [Category::Productivity, Category::Social, Category::Creativity, Category::Developer, Category::Games, Category::Entertainment, Category::Utilities, Category::Other];

    pub fn name(self) -> &'static str {
        match self {
            Category::Productivity => tr("Productivity"),
            Category::Social => tr("Social"),
            Category::Creativity => tr("Creativity"),
            Category::Developer => tr("Developer tools"),
            Category::Games => tr("Games"),
            Category::Entertainment => tr("Entertainment"),
            Category::Utilities => tr("Utilities and tools"),
            Category::Other => tr("Other"),
        }
    }
}

/// What is known about an installed app. Anything unknown is empty.
#[derive(Clone, Copy, Debug, Default)]
pub struct AppInfo<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// The program behind the shortcut.
    pub target: &'a str,
    /// The folder of a package or a game.
    pub place: &'a str,
    pub publisher: &'a str,
}

/// Windows shows a category from this many apps on.
pub const SMALLEST: usize = 3;

/// Apps of one kind. Matching ignores case.
struct Known {
    category: Category,
    /// Shortcut names. A trailing `*` also accepts further words, such as a year or an edition.
    names: &'static [&'static str],
    /// Program file names without `.exe`.
    exes: &'static [&'static str],
    /// Package names, the part of the id before the publisher hash.
    packages: &'static [&'static str],
}

const KNOWN: &[Known] = &[
    Known {
        category: Category::Developer,
        names: &[
            "visual studio*",
            "android studio*",
            "intellij idea*",
            "pycharm*",
            "webstorm*",
            "rider*",
            "clion*",
            "goland*",
            "rustrover*",
            "jetbrains toolbox",
            "sublime text*",
            "notepad++*",
            "cursor",
            "zed",
            "windsurf",
            "git",
            "git bash",
            "git gui",
            "git cmd",
            "github desktop",
            "gitkraken*",
            "sourcetree",
            "docker desktop",
            "podman desktop",
            "postman",
            "insomnia",
            "node.js*",
            "python*",
            "idle (python*",
            "unity",
            "unity hub",
            "unity 20*",
            "unreal editor*",
            "godot*",
            "windbg*",
            "x64dbg",
            "x32dbg",
            "ghidra*",
            "wireshark",
            "putty",
            "winscp",
            "windows powershell*",
            "powershell*",
            "developer command prompt*",
            "developer powershell*",
            "ubuntu*",
            "debian",
        ],
        exes: &[
            "code",
            "code - insiders",
            "devenv",
            "idea64",
            "pycharm64",
            "webstorm64",
            "rider64",
            "clion64",
            "studio64",
            "sublime_text",
            "notepad++",
            "cursor",
            "githubdesktop",
            "docker desktop",
            "unity hub",
            "wireshark",
            "putty",
            "winscp",
            "pwsh",
        ],
        packages: &["Microsoft.WindowsTerminal", "Microsoft.WindowsTerminalPreview", "Microsoft.PowerShell", "Microsoft.WinDbg", "CanonicalGroupLimited.Ubuntu"],
    },
    Known {
        category: Category::Social,
        names: &[
            "discord*",
            "vesktop",
            "vencord*",
            "whispercord",
            "telegram*",
            "whatsapp*",
            "signal*",
            "slack",
            "microsoft teams*",
            "zoom",
            "zoom workplace",
            "skype*",
            "element",
            "messenger",
            "instagram",
            "reddit",
            "teamspeak*",
            "mumble",
            "guilded",
        ],
        exes: &["discord", "discordptb", "discordcanary", "vesktop", "telegram", "whatsapp", "signal", "slack", "ms-teams", "zoom", "element", "mumble", "ts3client_win64"],
        packages: &["MSTeams", "MicrosoftTeams", "5319275A.WhatsAppDesktop", "TelegramMessengerLLP.TelegramDesktop", "Facebook.InstagramBeta", "Microsoft.SkypeApp"],
    },
    Known {
        category: Category::Creativity,
        names: &[
            "adobe photoshop*",
            "adobe illustrator*",
            "adobe premiere*",
            "adobe after effects*",
            "adobe lightroom*",
            "adobe indesign*",
            "adobe audition*",
            "adobe animate*",
            "blender*",
            "gimp*",
            "krita*",
            "inkscape*",
            "paint",
            "paint.net",
            "paint tool sai*",
            "clip studio paint*",
            "figma",
            "affinity*",
            "davinci resolve*",
            "audacity",
            "reaper*",
            "fl studio*",
            "ableton live*",
            "obs studio*",
            "streamlabs*",
            "kdenlive",
            "shotcut",
            "capcut",
            "substance 3d*",
            "aseprite",
            "clipchamp",
            "microsoft clipchamp",
            "handbrake",
            "musescore*",
            "vroid studio",
            "live2d cubism*",
        ],
        exes: &[
            "photoshop",
            "illustrator",
            "blender",
            "krita",
            "inkscape",
            "paintdotnet",
            "clipstudiopaint",
            "figma",
            "resolve",
            "audacity",
            "reaper",
            "fl64",
            "obs64",
            "obs32",
            "aseprite",
            "handbrake",
            "mspaint",
        ],
        packages: &["Microsoft.Paint", "Clipchamp.Clipchamp", "Microsoft.Windows.Photos", "Microsoft.WindowsCamera"],
    },
    Known {
        category: Category::Productivity,
        names: &[
            "word",
            "excel",
            "powerpoint",
            "outlook*",
            "onenote*",
            "access",
            "publisher",
            "onedrive",
            "microsoft 365*",
            "office",
            "libreoffice*",
            "notion",
            "obsidian",
            "logseq",
            "evernote",
            "todoist",
            "thunderbird",
            "mozilla thunderbird",
            "adobe acrobat*",
            "acrobat reader*",
            "foxit*",
            "sumatrapdf",
            "notepad",
            "wordpad",
            "sticky notes",
            "microsoft to do",
            "mail",
            "calendar",
            "google chrome*",
            "microsoft edge*",
            "mozilla firefox*",
            "firefox*",
            "brave*",
            "opera*",
            "vivaldi",
            "zen browser",
            "arc",
            "google drive",
            "google docs",
            "google sheets",
            "google slides",
            "gmail",
            "dropbox",
        ],
        exes: &[
            "winword",
            "excel",
            "powerpnt",
            "outlook",
            "onenote",
            "msaccess",
            "obsidian",
            "notion",
            "thunderbird",
            "acrobat",
            "acrord32",
            "sumatrapdf",
            "chrome",
            "msedge",
            "firefox",
            "brave",
            "opera",
            "vivaldi",
            "notepad",
        ],
        packages: &[
            "Microsoft.WindowsNotepad",
            "Microsoft.MicrosoftOfficeHub",
            "Microsoft.OutlookForWindows",
            "microsoft.windowscommunicationsapps",
            "Microsoft.Todos",
            "Microsoft.MicrosoftStickyNotes",
            "Microsoft.Office.OneNote",
            "Microsoft.MicrosoftEdge.Stable",
            "Mozilla.Firefox",
        ],
    },
    Known {
        category: Category::Games,
        names: &[
            "steam",
            "steamvr",
            "epic games launcher",
            "gog galaxy",
            "battle.net",
            "ea",
            "ea app",
            "ubisoft connect",
            "rockstar games launcher",
            "riot client",
            "xbox",
            "minecraft*",
            "roblox*",
            "vrchat",
            "osu!*",
            "league of legends",
            "valorant",
            "playnite*",
            "prism launcher",
        ],
        exes: &[
            "steam",
            "epicgameslauncher",
            "galaxyclient",
            "battle.net",
            "eadesktop",
            "ubisoftconnect",
            "riotclientservices",
            "minecraftlauncher",
            "robloxplayerbeta",
            "playnite.desktopapp",
            "prismlauncher",
            "osu!",
        ],
        packages: &["Microsoft.GamingApp", "Microsoft.XboxApp", "Microsoft.XboxGamingOverlay", "Microsoft.MicrosoftSolitaireCollection", "Microsoft.4297127D64EC6", "Microsoft.MinecraftUWP"],
    },
    Known {
        category: Category::Entertainment,
        names: &[
            "spotify",
            "vlc*",
            "mpv",
            "mpc-hc*",
            "mpc-be*",
            "foobar2000*",
            "aimp",
            "musicbee",
            "itunes",
            "apple music",
            "apple tv",
            "tidal",
            "deezer",
            "netflix",
            "youtube",
            "youtube music",
            "twitch",
            "prime video*",
            "disney+",
            "plex*",
            "jellyfin*",
            "kodi",
            "stremio",
            "media player",
            "windows media player*",
            "movies & tv",
        ],
        exes: &["spotify", "vlc", "mpv", "mpc-hc64", "mpc-be64", "foobar2000", "aimp", "musicbee", "itunes", "plex", "kodi", "stremio", "wmplayer"],
        packages: &["SpotifyAB.SpotifyMusic", "Microsoft.ZuneMusic", "Microsoft.ZuneVideo", "4DF9E0F8.Netflix", "AmazonVideo.PrimeVideo", "AppleInc.AppleMusicWin", "AppleInc.AppleTVWin"],
    },
    Known {
        category: Category::Utilities,
        names: &[
            "7-zip*",
            "winrar*",
            "peazip",
            "nanazip",
            "powertoys*",
            "everything",
            "task manager",
            "file explorer",
            "control panel",
            "settings",
            "calculator",
            "clock",
            "snipping tool",
            "command prompt",
            "registry editor",
            "run",
            "sharex",
            "greenshot",
            "treesize*",
            "wiztree",
            "windirstat",
            "cpu-z",
            "gpu-z",
            "hwinfo*",
            "hwmonitor",
            "crystaldisk*",
            "rufus",
            "ventoy*",
            "autohotkey*",
            "bitwarden",
            "1password",
            "keepass*",
            "qbittorrent",
            "tailscale",
            "parsec",
            "anydesk",
            "teamviewer*",
            "nvidia*",
            "amd software*",
            "msi afterburner",
            "logi*",
            "razer synapse*",
            "steelseries gg*",
            "voicemeeter*",
            "windows security",
            "microsoft store",
            "phone link",
            "smooth",
        ],
        exes: &[
            "7zfm",
            "winrar",
            "everything",
            "taskmgr",
            "regedit",
            "cmd",
            "control",
            "sharex",
            "greenshot",
            "wiztree64",
            "cpuz",
            "gpu-z",
            "hwinfo64",
            "rufus",
            "autohotkeyux",
            "bitwarden",
            "1password",
            "keepassxc",
            "qbittorrent",
            "parsecd",
            "anydesk",
            "teamviewer",
            "msiafterburner",
        ],
        packages: &[
            "Microsoft.WindowsCalculator",
            "Microsoft.ScreenSketch",
            "Microsoft.WindowsStore",
            "Microsoft.WindowsAlarms",
            "Microsoft.WindowsSoundRecorder",
            "Microsoft.YourPhone",
            "Microsoft.GetHelp",
            "Microsoft.SecHealthUI",
            "windows.immersivecontrolpanel",
            "Microsoft.DesktopAppInstaller",
            "Microsoft.PowerToys",
            "NVIDIACorp.NVIDIAControlPanel",
            "40174MouriNaruto.NanaZip",
        ],
    },
];

/// Folders that game stores install into.
const GAME_FOLDERS: &[&str] = &[r"\steamapps\common\", r"\epic games\", r"\gog games\", r"\gog galaxy\games\", r"\xboxgames\", r"\riot games\"];

/// Beginnings of publisher names, for makers that mostly do one kind of thing.
const MAKERS: &[(&str, Category)] = &[
    ("jetbrains", Category::Developer),
    ("adobe", Category::Creativity),
    ("valve", Category::Games),
    ("riot games", Category::Games),
    ("electronic arts", Category::Games),
    ("ubisoft", Category::Games),
    ("blizzard", Category::Games),
    ("mojang", Category::Games),
    ("rockstar games", Category::Games),
    ("nvidia", Category::Utilities),
    ("advanced micro devices", Category::Utilities),
    ("intel", Category::Utilities),
    ("realtek", Category::Utilities),
    ("logitech", Category::Utilities),
    ("razer", Category::Utilities),
];

fn named(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        // `python*` takes "Python 3.13" and "Python (64-bit)", not "Pythonista".
        Some(start) => name.strip_prefix(start).is_some_and(|rest| !start.ends_with(char::is_alphanumeric) || !rest.starts_with(char::is_alphabetic)),
        None => name == pattern,
    }
}

fn known(app: &AppInfo) -> Option<Category> {
    let name = app.name.trim().to_lowercase();
    let file = app.target.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    let exe = file.strip_suffix(".exe");
    let package = app.id.split_once('!').and_then(|(family, _)| family.rsplit_once('_')).map(|(name, _)| name);
    // The name is the most telling: many shortcuts start a launcher shared with other apps.
    let found = |test: &dyn Fn(&Known) -> bool| KNOWN.iter().find(|k| test(k)).map(|k| k.category);
    found(&|k| k.names.iter().any(|n| named(n, &name)))
        .or_else(|| found(&|k| package.is_some_and(|p| k.packages.iter().any(|q| q.eq_ignore_ascii_case(p)))))
        .or_else(|| found(&|k| exe.is_some_and(|e| k.exes.contains(&e))))
}

/// What the rules make of an app, `None` when they know nothing about it.
pub fn guess(app: &AppInfo) -> Option<Category> {
    if let Some(c) = known(app) {
        return Some(c);
    }
    let paths = [app.target, app.place].map(|p| p.replace('/', "\\").to_lowercase());
    if app.id.starts_with("steam:") || paths.iter().any(|p| GAME_FOLDERS.iter().any(|f| p.contains(f))) {
        return Some(Category::Games);
    }
    let maker = app.publisher.trim().to_lowercase();
    if let Some(&(_, c)) = MAKERS.iter().find(|(m, _)| maker.strip_prefix(m).is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))) {
        return Some(c);
    }
    // Programs that are part of Windows.
    paths[0].get(1..).is_some_and(|p| p.starts_with(r":\windows\")).then_some(Category::Utilities)
}

/// The choice made by hand, else the rules, else `Other`.
pub fn category(app: &AppInfo, chosen: &BTreeMap<String, Category>) -> Category {
    chosen.get(app.id).copied().or_else(|| guess(app)).unwrap_or(Category::Other)
}

/// The categories to show, each with its apps as positions in `apps`, in their order there.
/// A category with fewer than [`SMALLEST`] apps goes into `Other`, unless one of them was put there
/// by hand.
pub fn group(apps: &[AppInfo], chosen: &BTreeMap<String, Category>) -> Vec<(Category, Vec<usize>)> {
    let mut groups: BTreeMap<Category, Vec<usize>> = BTreeMap::new();
    for (i, a) in apps.iter().enumerate() {
        groups.entry(category(a, chosen)).or_default().push(i);
    }
    let mut other = groups.remove(&Category::Other).unwrap_or_default();
    groups.retain(|_, v| {
        let keep = v.len() >= SMALLEST || v.iter().any(|&i| chosen.contains_key(apps[i].id));
        if !keep {
            other.append(v);
        }
        keep
    });
    if !other.is_empty() {
        other.sort_unstable();
        groups.insert(Category::Other, other);
    }
    groups.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app<'a>(name: &'a str, target: &'a str) -> AppInfo<'a> {
        AppInfo { id: name, name, target, ..Default::default() }
    }

    #[test]
    fn well_known_apps_are_found_by_name_program_or_package() {
        use Category::*;
        for (name, target, want) in [
            ("Visual Studio Code", r"C:\Apps\Code\Code.exe", Developer),
            ("Python 3.13 (64-bit)", "", Developer),
            ("Discord", r"C:\Users\a\AppData\Local\Discord\Update.exe", Social),
            ("Adobe Photoshop 2026", "", Creativity),
            ("Renamed recorder", r"C:\Program Files\obs-studio\bin\64bit\obs64.exe", Creativity),
            ("Word", "", Productivity),
            ("Steam", r"C:\Steam\steam.exe", Games),
            ("Spotify", "", Entertainment),
            ("7-Zip File Manager", "", Utilities),
        ] {
            assert_eq!(guess(&app(name, target)), Some(want), "{name}");
        }
        let calc = AppInfo { id: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", name: "Kalkulator", ..Default::default() };
        assert_eq!(guess(&calc), Some(Utilities));
    }

    #[test]
    fn places_and_publishers_speak_for_apps_not_in_the_table() {
        use Category::*;
        assert_eq!(guess(&AppInfo { id: "steam://rungameid/1", name: "Moss Lantern", ..Default::default() }), Some(Games));
        assert_eq!(guess(&app("Moss Lantern", r"D:\SteamLibrary\steamapps\common\Moss\moss.exe")), Some(Games));
        assert_eq!(guess(&AppInfo { publisher: "JetBrains s.r.o.", ..app("Fleetwing", "") }), Some(Developer));
        assert_eq!(guess(&app("Some Windows Tool", r"C:\WINDOWS\system32\sometool.exe")), Some(Utilities));
        assert_eq!(guess(&AppInfo { publisher: "Intellicorp", ..app("Quibble", "") }), None);
        assert_eq!(guess(&app("Pythonista", r"C:\Apps\pythonista.exe")), None);
        assert_eq!(guess(&app("Wordle Helper", "")), None);
    }

    #[test]
    fn a_choice_by_hand_wins_and_unknown_apps_are_other() {
        let mut chosen = BTreeMap::new();
        assert_eq!(category(&app("Quibble", ""), &chosen), Category::Other);
        chosen.insert("Spotify".to_owned(), Category::Productivity);
        assert_eq!(category(&app("Spotify", ""), &chosen), Category::Productivity);
    }

    #[test]
    fn a_small_category_joins_other() {
        use Category::*;
        let apps = ["Quibble", "Discord", "Slack", "Word", "Excel", "PowerPoint"].map(|n| app(n, ""));
        let mut chosen = BTreeMap::new();
        assert_eq!(group(&apps, &chosen), [(Productivity, vec![3, 4, 5]), (Other, vec![0, 1, 2])]);
        chosen.insert("Discord".to_owned(), Social);
        assert_eq!(group(&apps, &chosen), [(Productivity, vec![3, 4, 5]), (Social, vec![1, 2]), (Other, vec![0])]);
    }
}
