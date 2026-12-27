//! Asks SteelSeries Sonar for its monitoring volume and sets it. Every call blocks, so it belongs to the sound thread.
use crate::web::local;
use smooth_core::sonar;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

/// How long to skip Sonar after it fails to answer, so that only one volume change is delayed.
const REST: Duration = Duration::from_secs(5);
/// Reads normally take milliseconds. After this, fall back to Windows.
const READ: Duration = Duration::from_millis(700);
/// Writes are slower and can take most of a second.
const WRITE: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Sonar {
    /// Where it answered last. The port changes every time it starts.
    web: Option<SocketAddr>,
    failed: Option<Instant>,
}
impl Sonar {
    /// Volume and mute of the monitoring master. `None` outside stream mode or without Sonar.
    pub fn master(&mut self) -> Option<(f32, bool)> {
        if self.failed.is_some_and(|t| t.elapsed() < REST) {
            return None;
        }
        let known = self.web.and_then(read);
        let answer = known.or_else(|| {
            self.web = discover();
            self.web.and_then(read)
        });
        self.failed = answer.is_none().then(Instant::now);
        answer?
    }
    /// Send only the values that differ. `false` if Sonar did not accept them.
    pub fn set(&mut self, from: (f32, bool), to: (f32, bool)) -> bool {
        let Some(web) = self.web else { return false };
        let put = |path: String| local("PUT", web, false, &path, WRITE).is_ok();
        let done = (from.0 == to.0 || put(sonar::volume_path(to.0))) && (from.1 == to.1 || put(sonar::mute_path(to.1)));
        if !done {
            self.failed = Some(Instant::now());
        }
        done
    }
}

/// `None`: no answer. `Some(None)`: it answered, and is not in stream mode.
fn read(web: SocketAddr) -> Option<Option<(f32, bool)>> {
    let get = |path| local("GET", web, false, path, READ).ok();
    if !sonar::stream_mode(&get(sonar::MODE)?)? {
        return Some(None);
    }
    sonar::monitoring(&get(sonar::SETTINGS)?).map(Some)
}

fn discover() -> Option<SocketAddr> {
    let props = std::path::PathBuf::from(std::env::var_os("ProgramData")?).join(r"SteelSeries\SteelSeries Engine 3\coreProps.json");
    let gg = sonar::gg(&std::fs::read_to_string(props).ok()?)?;
    sonar::web(&local("GET", gg, true, "/subApps", READ).ok()?)
}
