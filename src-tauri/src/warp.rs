use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::Mutex;

use crate::warpsetup::{self, Progress};
use crate::{diag, instance, paths, procs};
use crate::error::{Error, Result};
use crate::hostenv::HostEnv;

const TRACE_URL: &str = "https://www.cloudflare.com/cdn-cgi/trace";
const CONNECT_WAIT: Duration = Duration::from_secs(20);
const CLI_TIMEOUT: Duration = Duration::from_secs(20);

pub const NO_SERVICE: &str = "The Cloudflare WARP service isn't running. Restart your computer and try again, or turn off Hide my IP in Settings > Security";
pub const NOT_PROTECTED: &str = "Cloudflare WARP didn't connect, so the game wasn't started to keep your IP hidden. Try again in a moment, or turn off Hide my IP in Settings > Security to play without it";

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct WarpStatus {
    pub installed: bool,
    pub protected: bool,
    pub installing: bool,
    pub source: Option<warpsetup::Source>,
}

#[derive(Default)]
struct State {
    ours: bool,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
static USERS: AtomicU32 = AtomicU32::new(0);

fn marker() -> PathBuf {
    paths::root().join("warp-owned")
}

fn set_owned(st: &mut State, on: bool) {
    st.ours = on;
    if on {
        let _ = std::fs::create_dir_all(paths::root()).and_then(|_| std::fs::write(marker(), b""));
    } else {
        let _ = std::fs::remove_file(marker());
    }
}

pub async fn forget_ownership() {
    let mut st = STATE.lock().await;
    set_owned(&mut st, false);
}

pub fn protecting() -> bool {
    USERS.load(Ordering::SeqCst) > 0
}

#[derive(Debug)]
pub struct Shield;

fn candidates() -> Vec<PathBuf> {
    let name = if cfg!(windows) { "warp-cli.exe" } else { "warp-cli" };
    let mut out: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).map(|d| d.join(name)).collect()).unwrap_or_default();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramW6432"] {
            if let Some(dir) = std::env::var_os(var) {
                out.push(PathBuf::from(dir).join("Cloudflare").join("Cloudflare WARP").join(name));
            }
        }
    } else if cfg!(target_os = "macos") {
        out.push("/Applications/Cloudflare WARP.app/Contents/Resources/warp-cli".into());
        out.push("/usr/local/bin/warp-cli".into());
    } else {
        out.push("/usr/bin/warp-cli".into());
        out.push("/usr/local/bin/warp-cli".into());
    }
    out
}

pub(crate) fn find_cli() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.is_file())
}

pub(crate) struct Output {
    pub ok: bool,
    text: String,
}

fn command(path: &Path, args: &[&str]) -> std::process::Command {
    let mut cmd = std::process::Command::new(path);
    cmd.host_env().arg("--accept-tos").args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    cmd
}

fn cli_blocking(path: &Path, args: &[&str]) -> bool {
    let mut cmd = command(path, args);
    cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let Ok(mut child) = cmd.spawn() else { return false };
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                return false;
            }
        }
    }
}

pub(crate) async fn cli(path: &Path, args: &[&str]) -> Output {
    let mut cmd = tokio::process::Command::from(command(path, args));
    cmd.kill_on_drop(true);
    match tokio::time::timeout(CLI_TIMEOUT, cmd.output()).await {
        Ok(Ok(o)) => Output {
            ok: o.status.success(),
            text: format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
        },
        Ok(Err(e)) => Output { ok: false, text: e.to_string() },
        Err(_) => Output { ok: false, text: "timed out".into() },
    }
}

fn says_connected(status: &str) -> bool {
    status.lines().any(|l| {
        let l = l.trim();
        let value = l.strip_prefix("Status update:").unwrap_or(l).trim();
        value == "Connected" || value.starts_with("Connected ")
    })
}

fn no_daemon(text: &str) -> bool {
    text.to_ascii_lowercase().contains("daemon")
}

fn needs_registration(text: &str) -> bool {
    text.to_ascii_lowercase().contains("registration")
}

fn trace_says_warp(body: &str) -> bool {
    body.lines().any(|l| matches!(l.trim(), "warp=on" | "warp=plus"))
}

async fn probe() -> Option<bool> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("PiumaLauncher/", env!("CARGO_PKG_VERSION")))
        .pool_max_idle_per_host(0)
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(6))
        .build()
        .ok()?;
    let body = client.get(TRACE_URL).send().await.ok()?.error_for_status().ok()?.text().await.ok()?;
    Some(trace_says_warp(&body))
}

pub async fn status() -> WarpStatus {
    let installed = find_cli().is_some();
    let protected = probe().await == Some(true);
    let source = if installed { None } else { Some(warpsetup::source().await) };
    WarpStatus { installed, protected, installing: warpsetup::busy(), source }
}

async fn wait_for_tunnel() -> Option<bool> {
    let deadline = Instant::now() + CONNECT_WAIT;
    let mut seen = None;
    loop {
        match probe().await {
            Some(true) => return Some(true),
            Some(false) => seen = Some(false),
            None => {}
        }
        if Instant::now() >= deadline {
            return seen;
        }
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
}

fn one_line(text: &str) -> String {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | ")
}

pub(crate) async fn ensure_registered(path: &Path) {
    let shown = cli(path, &["registration", "show"]).await;
    if shown.ok || !needs_registration(&shown.text) {
        return;
    }
    diag::log("WARP: registering this device with Cloudflare");
    let made = cli(path, &["registration", "new"]).await;
    if !made.ok {
        let old = cli(path, &["register"]).await;
        if !old.ok {
            diag::log(format!("WARP: registration failed: {}", one_line(&made.text)));
        }
    }
}

fn mode_of(settings: &str) -> Option<String> {
    settings.lines().find_map(|l| l.split_once("Mode:").map(|(_, m)| m.trim().to_string()))
}

fn full_tunnel(mode: &str) -> bool {
    mode.starts_with("Warp") && !mode.contains("Proxy")
}

async fn connect(path: &Path) -> Result<()> {
    let status = cli(path, &["status"]).await;
    if !status.ok && no_daemon(&status.text) {
        diag::log("WARP: the service isn't running, starting it");
        warpsetup::start_service().await?;
    }
    ensure_registered(path).await;
    if let Some(mode) = mode_of(&cli(path, &["settings"]).await.text).filter(|m| !full_tunnel(m)) {
        diag::log(format!("WARP: switching from {mode} to the full WARP tunnel"));
        cli(path, &["mode", "warp"]).await;
    }
    let mut out = cli(path, &["connect"]).await;
    if !out.ok && needs_registration(&out.text) {
        ensure_registered(path).await;
        out = cli(path, &["connect"]).await;
    }
    if !out.ok && no_daemon(&out.text) {
        return Err(Error::msg(NO_SERVICE));
    }
    if !out.ok {
        diag::log(format!("WARP: connect failed: {}", out.text.trim()));
    }
    Ok(())
}

pub async fn shield(progress: Progress<'_>) -> Result<Shield> {
    let mut st = STATE.lock().await;
    if probe().await == Some(true) {
        USERS.fetch_add(1, Ordering::SeqCst);
        diag::log("WARP: traffic already goes through Cloudflare WARP");
        return Ok(Shield);
    }
    if find_cli().is_none() {
        warpsetup::install(progress, false).await?;
        progress("Connecting to Cloudflare WARP", 0, 0);
    }
    let path = find_cli().ok_or_else(|| Error::msg(NO_SERVICE))?;
    let was_connected = says_connected(&cli(&path, &["status"]).await.text);
    let owned = st.ours || !was_connected;
    if owned {
        set_owned(&mut st, true);
    }
    let result = match connect(&path).await {
        Err(e) => Err(e),
        Ok(()) => match wait_for_tunnel().await {
            Some(true) => {
                diag::log("WARP: connected, the game goes out through Cloudflare");
                Ok(())
            }
            None => {
                diag::log("WARP: no internet to verify the tunnel, starting anyway since nothing can reach a server");
                Ok(())
            }
            Some(false) => {
                diag::log(format!("WARP: still not protected: {}", one_line(&cli(&path, &["status"]).await.text)));
                Err(Error::msg(NOT_PROTECTED))
            }
        },
    };
    if let Err(e) = result {
        if owned && !protecting() {
            cli(&path, &["disconnect"]).await;
            set_owned(&mut st, false);
        }
        return Err(e);
    }
    USERS.fetch_add(1, Ordering::SeqCst);
    Ok(Shield)
}

pub async fn release(_shield: Shield) {
    let mut st = STATE.lock().await;
    let left = USERS.fetch_sub(1, Ordering::SeqCst).saturating_sub(1);
    if left > 0 || !st.ours {
        return;
    }
    set_owned(&mut st, false);
    if let Some(path) = find_cli() {
        let out = cli(&path, &["disconnect"]).await;
        diag::log(if out.ok { "WARP: disconnected after the game closed".to_string() } else { format!("WARP: disconnect failed: {}", out.text.trim()) });
    }
}

pub fn on_exit() {
    if protecting() || !marker().exists() {
        return;
    }
    if let Some(path) = find_cli() {
        cli_blocking(&path, &["disconnect"]);
    }
    let _ = std::fs::remove_file(marker());
}

pub async fn cleanup_after_crash() {
    if !marker().exists() {
        return;
    }
    let mut st = STATE.lock().await;
    if protecting() {
        return;
    }
    let game_open = tokio::task::spawn_blocking(|| instance::list().iter().any(|i| !procs::leftovers(&i.id).is_empty())).await.unwrap_or(true);
    if game_open {
        diag::log("WARP: left on by the last session and a game is still open, keeping it");
        return;
    }
    if let Some(path) = find_cli() {
        cli(&path, &["disconnect"]).await;
    }
    set_owned(&mut st, false);
    diag::log("WARP: turned off, it was left on by the last session");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_status_lines() {
        assert!(says_connected("Status update: Connected\nNetwork: healthy\n"));
        assert!(says_connected("Status update: Connected"));
        assert!(!says_connected("Status update: Disconnected\nReason: Manual Disconnection\n"));
        assert!(!says_connected("Status update: Connecting\nReason: Performing happy eyeballs\n"));
        assert!(!says_connected(""));
    }

    #[test]
    fn reads_the_trace() {
        assert!(trace_says_warp("fl=1\nip=104.28.0.1\nwarp=on\ngateway=off\n"));
        assert!(trace_says_warp("warp=plus\n"));
        assert!(!trace_says_warp("fl=1\nip=93.0.0.1\nwarp=off\ngateway=off\n"));
        assert!(!trace_says_warp("<html>blocked</html>"));
    }

    #[test]
    fn reads_the_mode() {
        let settings = "(derived)\tAlways On: false\n(default)\tMode: Warp\n(api defaults)\tExclude mode, with hosts/ips:\n";
        assert_eq!(mode_of(settings).as_deref(), Some("Warp"));
        assert!(full_tunnel("Warp"));
        assert!(full_tunnel("WarpWithDnsOverHttps"));
        assert!(!full_tunnel("WarpProxy on port 40000"));
        assert!(!full_tunnel("DnsOverHttps"));
    }

    #[test]
    fn spots_missing_registration_and_daemon() {
        assert!(needs_registration("Error: Missing registration. Try running: \"warp-cli registration new\""));
        assert!(no_daemon("Error communicating with daemon: Unable to connect to the CloudflareWARP daemon"));
        assert!(!no_daemon("Success"));
    }
}
