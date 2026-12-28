//! Asks SteelSeries Sonar for its monitoring volume and sets it. Every call blocks, so it belongs to the sound thread.
use crate::web::local;
use smooth_core::sonar::{self, Channel, Endpoints, Levels};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// How long to skip Sonar after it fails to answer, so that only one volume change is delayed.
const REST: Duration = Duration::from_secs(5);
/// Reads normally take milliseconds. After this, fall back to Windows.
const READ: Duration = Duration::from_millis(700);
/// Writes are slower and can take most of a second.
const WRITE: Duration = Duration::from_secs(3);

/// What Sonar says about its monitoring mix.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mix {
    /// Not running, or not answering.
    #[default]
    Silent,
    /// No mix of its own; the Windows volume counts.
    Classic,
    /// Volume and mute of the monitoring master and of each channel.
    Stream((f32, bool), Levels),
}

#[derive(Default)]
pub struct Sonar {
    /// Where it answered last. The port changes every time it starts.
    web: Option<SocketAddr>,
    failed: Option<Instant>,
    /// Whether the last answer was in stream mode; nothing is written otherwise.
    stream: bool,
    /// Its playback endpoints, kept while the address stays.
    endpoints: Endpoints,
}
impl Sonar {
    fn resting(&self) -> bool {
        self.failed.is_some_and(|t| t.elapsed() < REST)
    }
    pub fn mix(&mut self) -> Mix {
        self.stream = false;
        if self.resting() {
            return Mix::Silent;
        }
        let known = self.web.and_then(read);
        let answer = known.or_else(|| {
            let web = discover();
            if web != self.web {
                self.endpoints.clear();
            }
            self.web = web;
            self.web.and_then(read)
        });
        self.failed = answer.is_none().then(Instant::now);
        let mix = answer.unwrap_or_default();
        self.stream = matches!(mix, Mix::Stream(..));
        mix
    }
    /// Sonar's endpoints, asked again if one of `seen`, which are named like Sonar's, is not among them.
    pub fn endpoints(&mut self, seen: &[&str]) -> &[(String, Option<Channel>)] {
        if !self.resting() && seen.iter().any(|id| sonar::endpoint(&self.endpoints, id).is_none()) {
            if let Some(found) = self.web.and_then(|web| sonar::devices(&local("GET", web, false, sonar::DEVICES, READ).ok()?)) {
                self.endpoints = found;
            }
        }
        &self.endpoints
    }
    /// Send only the values of the master that differ. `false` if Sonar did not accept them.
    pub fn set(&mut self, from: (f32, bool), to: (f32, bool)) -> bool {
        self.write((from.0 != to.0).then(|| sonar::volume_path(to.0)), (from.1 != to.1).then(|| sonar::mute_path(to.1)))
    }
    /// The same for one channel.
    pub fn set_channel(&mut self, channel: Channel, from: (f32, bool), to: (f32, bool)) -> bool {
        self.write((from.0 != to.0).then(|| sonar::channel_volume_path(channel, to.0)), (from.1 != to.1).then(|| sonar::channel_mute_path(channel, to.1)))
    }
    fn write(&mut self, volume: Option<String>, mute: Option<String>) -> bool {
        let Some(web) = self.web.filter(|_| self.stream) else { return false };
        let done = [volume, mute].into_iter().flatten().all(|path| local("PUT", web, false, &path, WRITE).is_ok());
        if !done {
            self.failed = Some(Instant::now());
        }
        done
    }
}

/// `None`: no answer.
fn read(web: SocketAddr) -> Option<Mix> {
    let get = |path| local("GET", web, false, path, READ).ok();
    if !sonar::stream_mode(&get(sonar::MODE)?)? {
        return Some(Mix::Classic);
    }
    let settings = get(sonar::SETTINGS)?;
    Some(Mix::Stream(sonar::monitoring(&settings)?, sonar::channels(&settings)))
}

fn discover() -> Option<SocketAddr> {
    // A test must never find the real Sonar, or a failing fake could send a write to it.
    if cfg!(test) {
        return None;
    }
    let props = std::path::PathBuf::from(std::env::var_os("ProgramData")?).join(r"SteelSeries\SteelSeries Engine 3\coreProps.json");
    let gg = sonar::gg(&std::fs::read_to_string(props).ok()?)?;
    sonar::web(&local("GET", gg, true, "/subApps", READ).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    /// Plays Sonar on this machine: answers by `reply` and notes each request line.
    fn fake(reply: fn(&str) -> Option<String>) -> (Sonar, Arc<Mutex<Vec<String>>>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let web = Some(server.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        std::thread::spawn(move || {
            for mut c in server.incoming().flatten() {
                let mut head = vec![];
                let mut part = [0; 1024];
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut part) {
                        Ok(n) if n > 0 => head.extend_from_slice(&part[..n]),
                        _ => break,
                    }
                }
                let head = String::from_utf8_lossy(&head);
                let Some(line) = head.lines().next().and_then(|l| l.strip_suffix(" HTTP/1.1")) else { continue };
                log.lock().unwrap().push(line.to_string());
                if let Some(body) = reply(line) {
                    let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                }
            }
        });
        (Sonar { web, ..Default::default() }, asked)
    }
    fn settings() -> String {
        let both = r#"{"streaming":{"volume":0.9,"muted":true},"monitoring":{"volume":0.5,"muted":false}}"#;
        format!(r#"{{"masters":{{"stream":{both}}},"devices":{{"media":{{"stream":{both}}}}}}}"#)
    }

    #[test]
    fn stream_mode_writes_only_to_the_monitoring_mix() {
        let (mut s, asked) = fake(|line| {
            Some(match line {
                "GET /mode/" => r#""stream""#.into(),
                "GET /volumeSettings/streamer" => settings(),
                "GET /audioDevices" => r#"[{"id":"m","role":"media","dataFlow":"render","isVad":true}]"#.into(),
                _ => "{}".into(),
            })
        });
        assert_eq!(s.mix(), Mix::Stream((0.5, false), [None, None, Some((0.5, false)), None]));
        assert_eq!(s.endpoints(&["m"]), [("m".to_string(), Some(Channel::Media))]);
        // Known ones are not asked about again.
        s.endpoints(&["m"]);
        assert!(s.set_channel(Channel::Media, (0.5, false), (0.4, false)));
        assert!(s.set_channel(Channel::Media, (0.4, false), (0.4, true)));
        assert!(s.set((0.5, false), (0.0, true)));
        let asked = asked.lock().unwrap();
        assert_eq!(asked.iter().filter(|a| *a == "GET /audioDevices").count(), 1);
        let put: Vec<_> = asked.iter().filter(|a| !a.starts_with("GET ")).collect();
        assert_eq!(
            put,
            [
                "PUT /volumeSettings/streamer/monitoring/media/volume/0.4",
                "PUT /volumeSettings/streamer/monitoring/media/isMuted/true",
                "PUT /volumeSettings/streamer/monitoring/master/volume/0",
                "PUT /volumeSettings/streamer/monitoring/master/isMuted/true",
            ]
        );
    }
    #[test]
    fn nothing_is_written_in_classic_mode_or_after_a_bad_answer() {
        let classic: fn(&str) -> Option<String> = |_| Some(r#""classic""#.into());
        let garbage: fn(&str) -> Option<String> = |_| Some("what".into());
        let silent: fn(&str) -> Option<String> = |_| None;
        for (reply, mix) in [(classic, Mix::Classic), (garbage, Mix::Silent), (silent, Mix::Silent)] {
            let (mut s, asked) = fake(reply);
            assert_eq!(s.mix(), mix);
            assert!(!s.set_channel(Channel::Game, (0.5, false), (0.4, false)) && !s.set((0.5, false), (0.4, false)));
            assert!(asked.lock().unwrap().iter().all(|a| a.starts_with("GET ")));
        }
    }
}
