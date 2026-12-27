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
}
