use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::{diag, net, paths, warp};

pub type Progress<'a> = &'a (dyn Fn(&str, u64, u64) + Sync);

pub const UNSUPPORTED: &str = "Piuma can't install Cloudflare WARP on this system by itself. Download it from the Cloudflare website";
pub const CANCELLED: &str = "Cloudflare WARP wasn't installed because the permission request was closed";
pub const BUSY_MSG: &str = "Cloudflare WARP is already being installed";
pub const GAME_OPEN: &str = "Close the game before uninstalling Cloudflare WARP";
pub const UNINSTALL_CANCELLED: &str = "Cloudflare WARP wasn't uninstalled because the permission request was closed";
pub const THIRD_PARTY: &str = "Cloudflare doesn't publish WARP for this system. There is a package by an independent maintainer: open Settings > Security to review it before installing";
const INSTALL_FAILED: &str = "Couldn't install Cloudflare WARP: ";
const UNINSTALL_FAILED: &str = "Couldn't uninstall Cloudflare WARP: ";
const DOWNLOADING: &str = "Downloading Cloudflare WARP";
const INSTALLING: &str = "Installing Cloudflare WARP";
const STARTING: &str = "Starting Cloudflare WARP";

static BUSY: AtomicBool = AtomicBool::new(false);

struct Busy;

impl Busy {
    fn take() -> Result<Busy> {
        if BUSY.swap(true, Ordering::SeqCst) {
            Err(Error::msg(BUSY_MSG))
        } else {
            Ok(Busy)
        }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, serde::Serialize, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Source {
    Official,
    Distro { repo: String },
    ThirdParty,
    Unsupported,
}

pub async fn source() -> Source {
    imp::source().await
}

pub async fn start_service() -> Result<()> {
    imp::start_service().await
}

fn failed(detail: impl std::fmt::Display) -> Error {
    Error::msg(format!("{INSTALL_FAILED}{detail}"))
}

fn as_uninstall_error(e: Error) -> Error {
    let text = e.to_string();
    if text == CANCELLED {
        return Error::msg(UNINSTALL_CANCELLED);
    }
    match text.strip_prefix(INSTALL_FAILED) {
        Some(detail) => Error::msg(format!("{UNINSTALL_FAILED}{detail}")),
        None => e,
    }
}

async fn remove() -> Result<()> {
    if let Some(path) = warp::find_cli() {
        warp::cli(&path, &["disconnect"]).await;
        warp::cli(&path, &["registration", "delete"]).await;
    }
    imp::uninstall().await.map_err(as_uninstall_error)?;
    for _ in 0..20 {
        if warp::find_cli().is_none() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(Error::msg(format!("{UNINSTALL_FAILED}warp-cli is still there")))
}

pub async fn uninstall() -> Result<()> {
    if warp::protecting() {
        return Err(Error::msg(GAME_OPEN));
    }
    let _busy = Busy::take()?;
    let result = remove().await;
    warp::forget_ownership().await;
    match &result {
        Ok(()) => diag::log("WARP: uninstalled"),
        Err(e) => diag::log(format!("WARP: uninstall failed: {e}")),
    }
    result
}

fn work_dir() -> PathBuf {
    paths::root().join("warp-setup")
}

pub fn busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

pub async fn install(progress: Progress<'_>, third_party: bool) -> Result<()> {
    let _busy = Busy::take()?;
    let result = run(progress, third_party).await;
    let _ = tokio::fs::remove_dir_all(work_dir()).await;
    match &result {
        Ok(()) => diag::log("WARP: installed"),
        Err(e) => diag::log(format!("WARP: install failed: {e}")),
    }
    result
}

async fn run(progress: Progress<'_>, third_party: bool) -> Result<()> {
    if !service_ready().await {
        if warp::find_cli().is_none() {
            let dir = work_dir();
            let _ = tokio::fs::remove_dir_all(&dir).await;
            tokio::fs::create_dir_all(&dir).await.map_err(Error::at(&dir))?;
            diag::log("WARP: installing Cloudflare WARP");
            imp::install(&dir, progress, third_party).await?;
        }
        progress(STARTING, 0, 0);
        if !wait_ready(Duration::from_secs(60)).await {
            return Err(match warp::find_cli() {
                Some(_) => Error::msg(warp::NO_SERVICE),
                None => failed("warp-cli is missing after the install"),
            });
        }
    }
    if let Some(path) = warp::find_cli() {
        warp::ensure_registered(&path).await;
    }
    Ok(())
}

async fn wait_ready(limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    loop {
        if service_ready().await {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn service_ready() -> bool {
    match warp::find_cli() {
        Some(path) => warp::cli(&path, &["status"]).await.ok,
        None => false,
    }
}

async fn fetch(url: &str, path: &Path, progress: Progress<'_>) -> Result<()> {
    progress(DOWNLOADING, 0, 0);
    let job = net::Job { url: url.to_string(), path: path.to_path_buf(), check: net::Check::None, size: None };
    let report = |done: u64, total: Option<u64>| progress(DOWNLOADING, done, total.unwrap_or(0));
    net::download_with_progress(&net::client(), &job, Some(&report)).await
}

#[cfg_attr(windows, allow(dead_code))]
struct Ran {
    code: Option<i32>,
    out: String,
}

async fn output(mut cmd: tokio::process::Command) -> Result<Ran> {
    cmd.stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let o = cmd.output().await.map_err(failed)?;
    let out = format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    Ok(Ran { code: o.status.code(), out })
}

#[cfg_attr(windows, allow(dead_code))]
fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join(" | ")
}

#[cfg(windows)]
mod imp {
    use super::*;

    const MSI_URL: &str = "https://downloads.cloudflareclient.com/v1/download/windows/ga";
    const SCRIPT: &str = r#"$ErrorActionPreference = 'Stop'
$f = $env:PIUMA_WARP_MSI
$s = Get-AuthenticodeSignature -LiteralPath $f
if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'Cloudflare') { exit 90 }
try { $p = Start-Process -FilePath msiexec.exe -ArgumentList @('/i', ('"' + $f + '"'), '/qn', '/norestart') -Verb RunAs -Wait -PassThru } catch { exit 91 }
exit $p.ExitCode"#;

    fn arm() -> bool {
        ["PROCESSOR_ARCHITEW6432", "PROCESSOR_ARCHITECTURE"].iter().any(|v| std::env::var(v).is_ok_and(|a| a.eq_ignore_ascii_case("ARM64")))
    }

    pub async fn source() -> Source {
        if arm() { Source::Unsupported } else { Source::Official }
    }

    pub async fn start_service() -> Result<()> {
        Err(Error::msg(warp::NO_SERVICE))
    }

    const REMOVE_SCRIPT: &str = r#"$keys = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall'
$k = Get-ChildItem $keys -ErrorAction SilentlyContinue | Get-ItemProperty | Where-Object { $_.DisplayName -like 'Cloudflare WARP*' -and $_.PSChildName -match '^\{.+\}$' } | Select-Object -First 1
if (-not $k) { exit 92 }
try { $p = Start-Process -FilePath msiexec.exe -ArgumentList @('/x', $k.PSChildName, '/qn', '/norestart') -Verb RunAs -Wait -PassThru } catch { exit 91 }
exit $p.ExitCode"#;

    async fn elevated(script: &str, msi: Option<&Path>) -> Result<()> {
        let mut cmd = tokio::process::Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
        if let Some(msi) = msi {
            cmd.env("PIUMA_WARP_MSI", msi);
        }
        match output(cmd).await?.code {
            Some(0 | 3010 | 1641) => Ok(()),
            Some(90) => Err(failed("the download isn't signed by Cloudflare")),
            Some(91 | 1602) => Err(Error::msg(CANCELLED)),
            Some(92) => Err(failed("it isn't in the list of installed programs")),
            other => Err(failed(format!("installer code {}", other.map_or("?".into(), |c| c.to_string())))),
        }
    }

    pub async fn uninstall() -> Result<()> {
        elevated(REMOVE_SCRIPT, None).await
    }

    pub async fn install(dir: &Path, progress: Progress<'_>, _third_party: bool) -> Result<()> {
        if arm() {
            return Err(Error::msg(UNSUPPORTED));
        }
        let msi = dir.join("Cloudflare_WARP.msi");
        fetch(MSI_URL, &msi, progress).await?;
        progress(INSTALLING, 0, 0);
        elevated(SCRIPT, Some(&msi)).await
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    const PKG_URL: &str = "https://downloads.cloudflareclient.com/v1/download/macos/ga";
    const SCRIPT: &str = r#"do shell script "/usr/sbin/installer -pkg " & quoted form of (system attribute "PIUMA_WARP_PKG") & " -target /" with administrator privileges"#;
    const REMOVE_SCRIPT: &str = r#"do shell script "yes | '/Applications/Cloudflare WARP.app/Contents/Resources/uninstall.sh'" with administrator privileges"#;

    async fn as_admin(script: &str, pkg: Option<&Path>) -> Result<()> {
        let mut cmd = tokio::process::Command::new("/usr/bin/osascript");
        cmd.arg("-e").arg(script);
        if let Some(pkg) = pkg {
            cmd.env("PIUMA_WARP_PKG", pkg);
        }
        let ran = output(cmd).await?;
        match ran.code {
            Some(0) => Ok(()),
            _ if ran.out.contains("-128") => Err(Error::msg(CANCELLED)),
            _ => Err(failed(last_lines(&ran.out, 2))),
        }
    }

    pub async fn source() -> Source {
        Source::Official
    }

    pub async fn start_service() -> Result<()> {
        Err(Error::msg(warp::NO_SERVICE))
    }

    pub async fn uninstall() -> Result<()> {
        as_admin(REMOVE_SCRIPT, None).await
    }

    pub async fn install(dir: &Path, progress: Progress<'_>, _third_party: bool) -> Result<()> {
        let pkg = dir.join("Cloudflare_WARP.pkg");
        fetch(PKG_URL, &pkg, progress).await?;
        progress(INSTALLING, 0, 0);
        let mut check = tokio::process::Command::new("/usr/sbin/pkgutil");
        check.arg("--check-signature").arg(&pkg);
        let sig = output(check).await?;
        if sig.code != Some(0) || !sig.out.contains("Cloudflare") || !sig.out.contains("issued by Apple") {
            return Err(failed("the download isn't signed by Cloudflare"));
        }
        as_admin(SCRIPT, Some(&pkg)).await
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::*;
    use crate::hostenv::HostEnv;
    use std::collections::HashMap;

    const REPO: &str = "https://pkg.cloudflareclient.com/";
    const KEY_URL: &str = "https://pkg.cloudflareclient.com/pubkey.gpg";
    const RPM_REPO_URL: &str = "https://pkg.cloudflareclient.com/cloudflare-warp-ascii.repo";
    pub(super) const AUR_URL: &str = "https://aur.archlinux.org/cgit/aur.git/snapshot/cloudflare-warp-bin.tar.gz";

    const APT: &str = r#"set -e
install -m 0644 "$1" /usr/share/keyrings/cloudflare-warp-archive-keyring.asc
echo "deb [signed-by=/usr/share/keyrings/cloudflare-warp-archive-keyring.asc] https://pkg.cloudflareclient.com/ $2 main" > /etc/apt/sources.list.d/cloudflare-client.list
apt-get update -o Dir::Etc::sourcelist=sources.list.d/cloudflare-client.list -o Dir::Etc::sourceparts=- -o APT::Get::List-Cleanup=0
DEBIAN_FRONTEND=noninteractive apt-get install -y cloudflare-warp
systemctl enable --now warp-svc.service || true"#;

    const DNF: &str = r#"set -e
install -m 0644 "$1" /etc/yum.repos.d/cloudflare-warp.repo
dnf install -y cloudflare-warp
systemctl enable --now warp-svc.service || true"#;

    const PACMAN_REPO: &str = r#"set -e
pacman -S --needed --noconfirm cloudflare-warp-bin
systemctl enable --now warp-svc.service"#;

    const REMOVE_PACMAN: &str = r#"systemctl disable --now warp-svc.service || true
pacman -Rns --noconfirm cloudflare-warp-bin"#;

    const REMOVE_APT: &str = r#"set -e
DEBIAN_FRONTEND=noninteractive apt-get remove -y cloudflare-warp
rm -f /etc/apt/sources.list.d/cloudflare-client.list /usr/share/keyrings/cloudflare-warp-archive-keyring.asc"#;

    const REMOVE_DNF: &str = r#"set -e
dnf remove -y cloudflare-warp
rm -f /etc/yum.repos.d/cloudflare-warp.repo"#;

    const PACMAN: &str = r#"set -e
pacman -S --needed --noconfirm --asdeps chrpath fakeroot binutils debugedit
runuser -u "$2" -- env PKGDEST="$1" SRCDEST="$1" BUILDDIR="$1/build" sh -c 'cd "$1" && makepkg -d -f --noconfirm' sh "$1"
pacman -U --needed --noconfirm "$1"/cloudflare-warp-bin-[0-9]*.pkg.tar.*
systemctl enable --now warp-svc.service"#;

    #[derive(Debug, PartialEq)]
    pub(super) enum Family {
        Apt(String),
        Dnf,
        Pacman,
    }

    fn has(cmd: &str) -> bool {
        ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].iter().any(|d| Path::new(d).join(cmd).is_file())
    }

    pub(super) fn parse_os_release(text: &str) -> HashMap<String, String> {
        text.lines()
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches(|c| c == '"' || c == '\'').to_string()))
            .collect()
    }

    pub(super) fn family(os: &HashMap<String, String>, has: impl Fn(&str) -> bool, arch: &str, ostree: bool) -> Option<Family> {
        let id = os.get("ID").map(String::as_str).unwrap_or("");
        let like = os.get("ID_LIKE").map(String::as_str).unwrap_or("");
        let words: Vec<&str> = std::iter::once(id).chain(like.split_whitespace()).collect();
        let is = |w: &str| words.contains(&w);
        if ostree || id == "steamos" {
            return None;
        }
        if is("arch") && arch == "x86_64" && has("pacman") {
            return Some(Family::Pacman);
        }
        if (is("debian") || is("ubuntu")) && has("apt-get") {
            let codename = os.get("UBUNTU_CODENAME").filter(|c| !c.is_empty()).or_else(|| os.get("VERSION_CODENAME"))?;
            if codename.is_empty() || !codename.chars().all(|c| c.is_ascii_lowercase()) {
                return None;
            }
            return Some(Family::Apt(codename.clone()));
        }
        if is("fedora") && !is("rhel") && !is("centos") && has("dnf") {
            return Some(Family::Dnf);
        }
        None
    }

    pub(super) fn only_cloudflare_sources(pkgbuild: &str) -> bool {
        let lines: Vec<&str> = pkgbuild.lines().map(str::trim).filter(|l| l.starts_with("source")).collect();
        !lines.is_empty() && lines.iter().all(|l| l.matches("://").count() > 0 && l.matches("://").count() == l.matches("https://pkg.cloudflareclient.com/").count())
    }

    pub(super) fn repo_of(info: &str) -> Option<String> {
        let first = info.lines().find(|l| l.contains(':'))?;
        let repo = first.split_once(':')?.1.trim();
        (!repo.is_empty() && repo != "aur").then(|| repo.to_string())
    }

    async fn pacman_repo() -> Option<String> {
        let mut cmd = tokio::process::Command::new("pacman");
        cmd.host_env().env("LC_ALL", "C").args(["-Si", "cloudflare-warp-bin"]);
        let ran = output(cmd).await.ok()?;
        if ran.code != Some(0) {
            return None;
        }
        repo_of(&ran.out)
    }

    async fn user_name() -> Result<String> {
        let mut cmd = tokio::process::Command::new("id");
        cmd.arg("-un");
        let ran = output(cmd).await?;
        let name = ran.out.trim().to_string();
        if name.is_empty() || name == "root" || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
            return Err(failed("unknown user"));
        }
        Ok(name)
    }

    async fn as_root(script: &str, args: &[&std::ffi::OsStr]) -> Result<()> {
        let mut cmd = tokio::process::Command::new("pkexec");
        cmd.host_env().arg("/bin/sh").arg("-c").arg(script).arg("piuma-warp").args(args);
        let ran = output(cmd).await?;
        match ran.code {
            Some(0) => Ok(()),
            Some(126) => Err(Error::msg(CANCELLED)),
            Some(127) if ran.out.to_ascii_lowercase().contains("not authorized") => Err(Error::msg(CANCELLED)),
            _ => {
                diag::log(format!("WARP: system step output: {}", last_lines(&ran.out, 15)));
                Err(failed(last_lines(&ran.out, 2)))
            }
        }
    }

    pub(super) async fn unpack(archive: &Path, dir: &Path) -> Result<()> {
        let target = dir.to_path_buf();
        let src = archive.to_path_buf();
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            let file = std::fs::File::open(&src)?;
            let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
            for entry in tar.entries()? {
                let mut entry = entry?;
                let path = entry.path()?.into_owned();
                if path.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                    continue;
                }
                entry.unpack(target.join(path))?;
            }
            Ok(())
        })
        .await
        .map_err(failed)?
        .map_err(failed)
    }

    fn detect() -> Option<Family> {
        let os = parse_os_release(&std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default());
        if !has("pkexec") {
            return None;
        }
        family(&os, has, std::env::consts::ARCH, Path::new("/run/ostree-booted").exists())
    }

    async fn quiet_ok(program: &str, args: &[&str]) -> bool {
        let mut cmd = tokio::process::Command::new(program);
        cmd.host_env().args(args);
        output(cmd).await.is_ok_and(|r| r.code == Some(0))
    }

    pub async fn uninstall() -> Result<()> {
        if !has("pkexec") {
            return Err(failed("pkexec is missing"));
        }
        let script = if has("pacman") && quiet_ok("pacman", &["-Qq", "cloudflare-warp-bin"]).await {
            REMOVE_PACMAN
        } else if has("dpkg-query") && quiet_ok("dpkg-query", &["-W", "cloudflare-warp"]).await {
            REMOVE_APT
        } else if has("rpm") && quiet_ok("rpm", &["-q", "cloudflare-warp"]).await {
            REMOVE_DNF
        } else {
            return Err(failed("it wasn't installed through the package manager, remove it the way it was installed"));
        };
        as_root(script, &[]).await
    }

    pub async fn start_service() -> Result<()> {
        if !has("pkexec") || !has("systemctl") {
            return Err(Error::msg(warp::NO_SERVICE));
        }
        as_root("systemctl enable --now warp-svc.service", &[]).await.map_err(|_| Error::msg(warp::NO_SERVICE))?;
        if wait_ready(Duration::from_secs(10)).await { Ok(()) } else { Err(Error::msg(warp::NO_SERVICE)) }
    }

    pub async fn source() -> Source {
        match detect() {
            Some(Family::Apt(_) | Family::Dnf) => Source::Official,
            Some(Family::Pacman) => match pacman_repo().await {
                Some(repo) => Source::Distro { repo },
                None if has("makepkg") && has("runuser") => Source::ThirdParty,
                None => Source::Unsupported,
            },
            None => Source::Unsupported,
        }
    }

    pub async fn install(dir: &Path, progress: Progress<'_>, third_party: bool) -> Result<()> {
        let fam = detect().ok_or_else(|| Error::msg(UNSUPPORTED))?;
        let client = net::client();
        match fam {
            Family::Apt(codename) => {
                let release = format!("{REPO}dists/{codename}/InRelease");
                let listed = client.head(&release).send().await.is_ok_and(|r| r.status().is_success());
                if !listed {
                    return Err(Error::msg(UNSUPPORTED));
                }
                let key = dir.join("cloudflare-warp.asc");
                fetch(KEY_URL, &key, progress).await?;
                if !std::fs::read_to_string(&key).unwrap_or_default().starts_with("-----BEGIN PGP PUBLIC KEY BLOCK-----") {
                    return Err(failed("unexpected signing key"));
                }
                progress(INSTALLING, 0, 0);
                as_root(APT, &[key.as_os_str(), codename.as_ref()]).await
            }
            Family::Dnf => {
                let repo = dir.join("cloudflare-warp.repo");
                fetch(RPM_REPO_URL, &repo, progress).await?;
                let text = std::fs::read_to_string(&repo).unwrap_or_default();
                if !text.contains("baseurl=https://pkg.cloudflareclient.com/") || !text.contains("gpgcheck=1") {
                    return Err(failed("unexpected repository file"));
                }
                progress(INSTALLING, 0, 0);
                as_root(DNF, &[repo.as_os_str()]).await
            }
            Family::Pacman => {
                if let Some(repo) = pacman_repo().await {
                    diag::log(format!("WARP: installing cloudflare-warp-bin from the {repo} repository"));
                    progress(INSTALLING, 0, 0);
                    return as_root(PACMAN_REPO, &[]).await;
                }
                if !third_party {
                    return Err(Error::msg(THIRD_PARTY));
                }
                if !has("makepkg") || !has("runuser") {
                    return Err(Error::msg(UNSUPPORTED));
                }
                diag::log("WARP: building cloudflare-warp-bin from the AUR, accepted by the user");
                let archive = dir.join("cloudflare-warp-bin.tar.gz");
                fetch(AUR_URL, &archive, progress).await?;
                unpack(&archive, dir).await?;
                let build = dir.join("cloudflare-warp-bin");
                let pkgbuild = std::fs::read_to_string(build.join("PKGBUILD")).unwrap_or_default();
                if !only_cloudflare_sources(&pkgbuild) {
                    return Err(failed("the AUR package doesn't download from Cloudflare"));
                }
                let user = user_name().await?;
                progress(INSTALLING, 0, 0);
                as_root(PACMAN, &[build.as_os_str(), user.as_ref()]).await
            }
        }
    }
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::imp::*;

    fn os(text: &str) -> std::collections::HashMap<String, String> {
        parse_os_release(text)
    }

    #[test]
    fn picks_the_package_manager() {
        let all = |_: &str| true;
        assert_eq!(family(&os("ID=cachyos\nID_LIKE=arch\n"), all, "x86_64", false), Some(Family::Pacman));
        assert_eq!(family(&os("ID=cachyos\nID_LIKE=arch\n"), all, "aarch64", false), None);
        assert_eq!(family(&os("ID=steamos\nID_LIKE=arch\n"), all, "x86_64", false), None);
        assert_eq!(family(&os("ID=ubuntu\nVERSION_CODENAME=noble\nUBUNTU_CODENAME=noble\n"), all, "x86_64", false), Some(Family::Apt("noble".into())));
        assert_eq!(family(&os("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\nVERSION_CODENAME=xia\nUBUNTU_CODENAME=noble\n"), all, "x86_64", false), Some(Family::Apt("noble".into())));
        assert_eq!(family(&os("ID=debian\nVERSION_CODENAME=trixie\n"), all, "x86_64", false), Some(Family::Apt("trixie".into())));
        assert_eq!(family(&os("ID=fedora\n"), all, "x86_64", false), Some(Family::Dnf));
        assert_eq!(family(&os("ID=fedora\n"), all, "x86_64", true), None);
        assert_eq!(family(&os("ID=rhel\nID_LIKE=\"centos fedora\"\n"), all, "x86_64", false), None);
        assert_eq!(family(&os("ID=opensuse-tumbleweed\nID_LIKE=\"opensuse suse\"\n"), all, "x86_64", false), None);
        assert_eq!(family(&os("ID=cachyos\nID_LIKE=arch\n"), |c| c != "pacman", "x86_64", false), None);
    }

    #[test]
    fn reads_the_pacman_repository() {
        assert_eq!(repo_of("Repository      : cachyos\nName            : cloudflare-warp-bin\n").as_deref(), Some("cachyos"));
        assert_eq!(repo_of("Repository      : chaotic-aur\nName            : cloudflare-warp-bin\n").as_deref(), Some("chaotic-aur"));
        assert_eq!(repo_of(""), None);
    }

    #[tokio::test]
    #[ignore]
    async fn the_aur_package_downloads_from_cloudflare() {
        let dir = std::env::temp_dir().join(format!("piuma-warp-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("pkg.tar.gz");
        let job = crate::net::Job { url: AUR_URL.into(), path: archive.clone(), check: crate::net::Check::None, size: None };
        crate::net::download(&crate::net::client(), &job).await.unwrap();
        unpack(&archive, &dir).await.unwrap();
        let pkgbuild = std::fs::read_to_string(dir.join("cloudflare-warp-bin").join("PKGBUILD")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(only_cloudflare_sources(&pkgbuild), "{pkgbuild}");
    }

    #[test]
    fn trusts_only_cloudflare_downloads() {
        assert!(only_cloudflare_sources("source=(\"x.deb::https://pkg.cloudflareclient.com/pool/resolute/main/c/cloudflare-warp/x.deb\")\n"));
        assert!(!only_cloudflare_sources("source=(\"x.deb::https://evil.example/x.deb\")\n"));
        assert!(!only_cloudflare_sources("source=(\"a::https://pkg.cloudflareclient.com/a\" \"b::https://evil.example/b\")\n"));
        assert!(!only_cloudflare_sources("pkgname=x\n"));
    }
}
