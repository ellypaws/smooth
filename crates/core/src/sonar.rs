//! SteelSeries Sonar's local web interface: where it is, what it says, and the paths that set it. In stream mode Sonar
//! does its own mixing and ignores the Windows volume. Only the monitoring mix is changed here, never the
//! streaming mix.
use serde_json::Value;
use std::net::SocketAddr;

/// Accepts loopback addresses only, because self-signed certificates are trusted there.
fn loopback(s: &str) -> Option<SocketAddr> {
    s.parse().ok().filter(|a: &SocketAddr| a.ip().is_loopback())
}
fn json(s: &str) -> Option<Value> {
    serde_json::from_str(s).ok()
}

/// From `coreProps.json`: where SteelSeries GG answers, over HTTPS with a certificate of its own.
pub fn gg(core_props: &str) -> Option<SocketAddr> {
    loopback(json(core_props)?["ggEncryptedAddress"].as_str()?)
}
/// From GG's `/subApps`: where Sonar answers, over plain HTTP, while it runs.
pub fn web(sub_apps: &str) -> Option<SocketAddr> {
    let v = json(sub_apps)?;
    let sonar = &v["subApps"]["sonar"];
    if !sonar["isRunning"].as_bool()? {
        return None;
    }
    loopback(sonar["metadata"]["webServerAddress"].as_str()?.strip_prefix("http://")?.trim_end_matches('/'))
}

/// Whether an output is one of Sonar's own, by the name Windows shows for it.
pub fn plays_through(output: &str) -> bool {
    output.contains("SteelSeries Sonar")
}

/// The playback channels that have a monitoring volume of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Game,
    Chat,
    Media,
    Aux,
}
impl Channel {
    pub const ALL: [Channel; 4] = [Channel::Game, Channel::Chat, Channel::Media, Channel::Aux];
    /// What Sonar calls it in paths and answers.
    pub fn role(self) -> &'static str {
        match self {
            Channel::Game => "game",
            Channel::Chat => "chatRender",
            Channel::Media => "media",
            Channel::Aux => "aux",
        }
    }
    /// The name SteelSeries shows. A product name, so it is not translated.
    pub fn name(self) -> &'static str {
        match self {
            Channel::Game => "Game",
            Channel::Chat => "Chat",
            Channel::Media => "Media",
            Channel::Aux => "Aux",
        }
    }
}
/// Volume and mute of each channel's monitoring mix, in the order of `Channel::ALL`.
pub type Levels = [Option<(f32, bool)>; 4];

/// Sonar's own playback endpoints by Windows id. `None`: one that is not a channel, and must be left alone.
pub type Endpoints = Vec<(String, Option<Channel>)>;

pub const DEVICES: &str = "/audioDevices";
pub fn devices(answer: &str) -> Option<Endpoints> {
    let list = json(answer)?;
    let ours = list.as_array()?.iter().filter(|d| d["isVad"] == true && d["dataFlow"] == "render");
    Some(ours.filter_map(|d| Some((d["id"].as_str()?.to_string(), Channel::ALL.into_iter().find(|c| d["role"] == c.role())))).collect())
}
/// `None`: not one of Sonar's. `Some(None)`: one of Sonar's that is no channel.
pub fn endpoint(sonar: &[(String, Option<Channel>)], id: &str) -> Option<Option<Channel>> {
    sonar.iter().find(|e| e.0.eq_ignore_ascii_case(id)).map(|e| e.1)
}

/// The output a program counts as being on, out of those it has sessions on, each with whether it plays there now.
/// Playing beats not playing, then the output picked last time, so that the channel does not jump. A silent program
/// was most likely sent to an output that is not the usual one.
pub fn home_endpoint<'a>(on: &[(&'a str, bool)], last: Option<&str>, usual: &str, sonar: &[(String, Option<Channel>)]) -> Option<&'a str> {
    let allowed = on.iter().filter(|o| endpoint(sonar, o.0) != Some(None));
    allowed.min_by_key(|&&(id, playing)| (!playing, last != Some(id), if playing { id != usual } else { id == usual }, id)).map(|o| o.0)
}

pub const MODE: &str = "/mode/";
/// The answer to `MODE`: `"stream"` or `"classic"`.
pub fn stream_mode(answer: &str) -> Option<bool> {
    match json(answer)?.as_str()? {
        "stream" => Some(true),
        "classic" => Some(false),
        _ => None,
    }
}

pub const SETTINGS: &str = "/volumeSettings/streamer";
/// Volume and mute of the monitoring master, from the answer to `SETTINGS`.
pub fn monitoring(answer: &str) -> Option<(f32, bool)> {
    let v = json(answer)?;
    let m = &v["masters"]["stream"]["monitoring"];
    Some(((m["volume"].as_f64()? as f32).clamp(0.0, 1.0), m["muted"].as_bool()?))
}
/// Monitoring volume and mute of the channels, from the same answer.
pub fn channels(answer: &str) -> Levels {
    let v = json(answer).unwrap_or_default();
    Channel::ALL.map(|c| {
        let m = &v["devices"][c.role()]["stream"]["monitoring"];
        Some(((m["volume"].as_f64()? as f32).clamp(0.0, 1.0), m["muted"].as_bool()?))
    })
}
pub fn channel_volume_path(channel: Channel, volume: f32) -> String {
    format!("{SETTINGS}/monitoring/{}/volume/{}", channel.role(), volume.clamp(0.0, 1.0))
}
pub fn channel_mute_path(channel: Channel, muted: bool) -> String {
    format!("{SETTINGS}/monitoring/{}/isMuted/{muted}", channel.role())
}
pub fn volume_path(volume: f32) -> String {
    format!("{SETTINGS}/monitoring/master/volume/{}", volume.clamp(0.0, 1.0))
}
pub fn mute_path(muted: bool) -> String {
    format!("{SETTINGS}/monitoring/master/isMuted/{muted}")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sub_apps(running: bool, address: &str) -> String {
        format!(r#"{{"subApps":{{"sonar":{{"isRunning":{running},"metadata":{{"webServerAddress":"{address}"}}}}}}}}"#)
    }
    #[test]
    fn only_this_machine_is_asked() {
        let props = |a: &str| format!(r#"{{"address":"127.0.0.1:1","ggEncryptedAddress":"{a}"}}"#);
        assert_eq!(gg(&props("127.0.0.1:6327")), Some(([127, 0, 0, 1], 6327).into()));
        assert!(gg(&props("[::1]:6327")).is_some());
        for bad in ["192.168.1.2:6327", "0.0.0.0:6327", "example.com:443", "localhost:6327", "127.0.0.1", "127.0.0.1:1@example.com:2", ""] {
            assert_eq!(gg(&props(bad)), None, "{bad}");
        }
        assert_eq!(gg("not json"), None);
        assert_eq!(web(&sub_apps(true, "http://127.0.0.1:52294")), Some(([127, 0, 0, 1], 52294).into()));
        for bad in ["http://10.0.0.1:52294", "http://127.0.0.1.example.com:80", "https://127.0.0.1:52294", "127.0.0.1:52294", ""] {
            assert_eq!(web(&sub_apps(true, bad)), None, "{bad}");
        }
        assert_eq!(web(&sub_apps(false, "http://127.0.0.1:52294")), None);
        assert_eq!(web("{}"), None);
    }
    #[test]
    fn the_monitoring_master_is_read_and_never_the_streaming_one() {
        let answer = r#"{"masters":{"stream":{"streaming":{"volume":0.69,"muted":true},"monitoring":{"volume":0.5,"muted":false}},"classic":{"volume":0.1,"muted":true}},"devices":{}}"#;
        assert_eq!(monitoring(answer), Some((0.5, false)));
        assert_eq!(monitoring(r#"{"masters":{}}"#), None);
        assert_eq!((stream_mode(r#""stream""#), stream_mode(r#""classic""#), stream_mode("{}")), (Some(true), Some(false), None));
    }
    #[test]
    fn other_outputs_keep_their_own_volume() {
        assert!(plays_through("SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)"));
        assert!(!plays_through("Speakers (USB Audio Device)") && !plays_through("Headphones (SteelSeries Arctis Nova Pro)"));
    }
    #[test]
    fn paths_set_the_monitoring_master() {
        assert_eq!(volume_path(0.42), "/volumeSettings/streamer/monitoring/master/volume/0.42");
        assert_eq!(volume_path(1.4), "/volumeSettings/streamer/monitoring/master/volume/1");
        assert_eq!(volume_path(-0.1), "/volumeSettings/streamer/monitoring/master/volume/0");
        assert_eq!(mute_path(true), "/volumeSettings/streamer/monitoring/master/isMuted/true");
    }
    #[test]
    fn every_role_is_found_and_the_other_endpoints_are_marked() {
        let d = |id: &str, role: &str, flow: &str, vad: bool| format!(r#"{{"id":"{id}","role":"{role}","dataFlow":"{flow}","isVad":{vad}}}"#);
        let list = [
            d("g", "game", "render", true),
            d("c", "chatRender", "render", true),
            d("m", "media", "render", true),
            d("a", "aux", "render", true),
            d("s", "stream", "render", true),
            d("v", "chatCapture", "render", true),
            d("mic", "chatCapture", "capture", true),
            d("real", "none", "render", false),
        ];
        let found = devices(&format!("[{}]", list.join(","))).unwrap();
        let ids: Vec<_> = found.iter().map(|e| (e.0.as_str(), e.1)).collect();
        assert_eq!(ids, [("g", Some(Channel::Game)), ("c", Some(Channel::Chat)), ("m", Some(Channel::Media)), ("a", Some(Channel::Aux)), ("s", None), ("v", None)]);
        assert_eq!((endpoint(&found, "M"), endpoint(&found, "s"), endpoint(&found, "real")), (Some(Some(Channel::Media)), Some(None), None));
        assert_eq!(devices("{}"), None);
    }
    #[test]
    fn channels_are_read_from_the_monitoring_mix_only() {
        let one = |v: f32| format!(r#"{{"stream":{{"streaming":{{"volume":0.9,"muted":true}},"monitoring":{{"volume":{v},"muted":false}}}},"classic":{{"volume":0.8,"muted":true}}}}"#);
        let answer = format!(r#"{{"devices":{{"game":{},"chatRender":{},"media":{},"aux":{}}}}}"#, one(0.1), one(0.2), one(0.3), one(1.5));
        assert_eq!(channels(&answer), [Some((0.1, false)), Some((0.2, false)), Some((0.3, false)), Some((1.0, false))]);
        assert_eq!(channels(r#"{"devices":{}}"#), [None; 4]);
    }
    #[test]
    fn channel_paths_only_reach_the_monitoring_mix() {
        for c in Channel::ALL {
            for path in [channel_volume_path(c, 0.5), channel_mute_path(c, true)] {
                assert!(path.starts_with("/volumeSettings/streamer/monitoring/"), "{path}");
            }
        }
        assert_eq!(channel_volume_path(Channel::Chat, 2.0), "/volumeSettings/streamer/monitoring/chatRender/volume/1");
        assert_eq!(channel_volume_path(Channel::Aux, -1.0), "/volumeSettings/streamer/monitoring/aux/volume/0");
        assert_eq!(channel_mute_path(Channel::Media, false), "/volumeSettings/streamer/monitoring/media/isMuted/false");
    }
    #[test]
    fn a_program_has_one_home_output() {
        let sonar = vec![("game".to_string(), Some(Channel::Game)), ("media".into(), Some(Channel::Media)), ("aux".into(), Some(Channel::Aux)), ("stream".into(), None)];
        let home = |on: &[(&'static str, bool)], last| home_endpoint(on, last, "game", &sonar);
        // Edge playing on Media while Gaming is the default, with old sessions elsewhere.
        assert_eq!(home(&[("game", false), ("media", true), ("aux", false)], Some("aux")), Some("media"));
        // Several at once: the one picked last, then the usual output, then by id.
        assert_eq!(home(&[("game", true), ("media", true)], Some("media")), Some("media"));
        assert_eq!(home(&[("media", true), ("game", true)], None), Some("game"));
        assert_eq!(home(&[("media", true), ("aux", true)], None), Some("aux"));
        // Silent: the last one, then away from the usual output.
        assert_eq!(home(&[("game", false), ("media", false)], Some("game")), Some("game"));
        assert_eq!(home(&[("game", false), ("media", false)], None), Some("media"));
        assert_eq!(home(&[("speakers", true)], None), Some("speakers"));
        // What Sonar streams from is left alone.
        assert_eq!(home(&[("stream", true), ("game", false)], Some("stream")), Some("game"));
        assert_eq!(home(&[("stream", true)], None), None);
    }
}
