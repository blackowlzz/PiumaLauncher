
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::java::{self, JavaInstall};
use crate::net::{self, Check, Job};
use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Graal,
    Temurin,
}

impl Flavor {
    fn parse(slug: &str) -> Option<Flavor> {
        match slug {
            "graalvm" => Some(Flavor::Graal),
            "temurin" => Some(Flavor::Temurin),
            _ => None,
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Flavor::Graal => "graalvm",
            Flavor::Temurin => "temurin",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Flavor::Graal => "GraalVM",
            Flavor::Temurin => "Temurin",
        }
    }
}

fn plan(required: u32) -> Option<(Flavor, u32)> {
    match required {
        0..=8 => Some((Flavor::Temurin, 8)),
        9..=21 => Some((Flavor::Graal, 21)),
        22..=25 => Some((Flavor::Graal, 25)),
        _ => None,
    }
}

fn target() -> Option<(&'static str, &'static str)> {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        return None;
    };
    Some((os, arch))
}

fn home_dir(flavor: Flavor, major: u32) -> PathBuf {
    paths::runtimes().join(format!("{}-{major}", flavor.slug()))
}

const STAMP: &str = ".piuma-sha256";

struct Download {
    url: String,
    sha256: String,
    size: Option<u64>,
    version: Option<String>,
    zip: bool,
}

const GDS: &str = "https://gds.oracle.com/api/20220101/artifacts";
const GDS_GRAALVM: &str = "D53FAE8052773FFAE0530F15000AA6C6";

#[derive(Deserialize)]
struct GdsList {
    items: Vec<GdsArtifact>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GdsArtifact {
    id: String,
    checksum: String,
    is_license_implicitly_accepted: bool,
    metadata: Vec<GdsMeta>,
}
#[derive(Deserialize)]
struct GdsMeta {
    key: String,
    value: String,
}

#[derive(Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
    version: AdoptiumVersion,
}
#[derive(Deserialize)]
struct AdoptiumVersion {
    openjdk_version: String,
}
#[derive(Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}
#[derive(Deserialize)]
struct AdoptiumPackage {
    link: String,
    checksum: String,
    size: Option<u64>,
}

fn graal_url(major: u32, channel: &str, release: &str) -> Result<String> {
    let (os, arch) = target().ok_or_else(|| Error::msg("this system isn't supported for automatic Java download"))?;
    if os == "windows" && arch != "x64" {
        return Err(Error::msg("GraalVM for Windows is only available for x64"));
    }
    let ext = if os == "windows" { "zip" } else { "tar.gz" };
    Ok(format!("https://download.oracle.com/graalvm/{major}/{channel}/graalvm-jdk-{release}_{os}-{arch}_bin.{ext}"))
}

async fn graal_sum(client: &reqwest::Client, url: &str) -> Result<String> {
    let sum = net::get_text(client, &format!("{url}.sha256")).await?;
    let sha256 = sum.split_whitespace().next().unwrap_or_default().to_lowercase();
    if !is_sha256(&sha256) {
        return Err(Error::msg("invalid GraalVM checksum"));
    }
    Ok(sha256)
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn gds_pick(list: GdsList, major: u32) -> Option<(String, String, String)> {
    let stream = format!("{major}.0.");
    list.items
        .into_iter()
        .filter(|a| a.is_license_implicitly_accepted && is_sha256(&a.checksum) && !a.id.is_empty() && a.id.chars().all(|c| c.is_ascii_alphanumeric()))
        .filter_map(|a| {
            let version = a.metadata.into_iter().find(|m| m.key == "version")?.value;
            version.starts_with(&stream).then(|| (a.id, a.checksum.to_lowercase(), version))
        })
        .max_by(|a, b| version_key(&a.2).cmp(&version_key(&b.2)))
}

async fn graal_gds(client: &reqwest::Client, major: u32, os: &str, arch: &str) -> Result<Option<Download>> {
    let arch = if arch == "x64" { "amd64" } else { arch };
    let api = format!(
        "{GDS}?productId={GDS_GRAALVM}&metadata=java:jdk{major}&metadata=os:{os}&metadata=arch:{arch}&metadata=edition:ee&metadata=isBase:True&status=PUBLISHED&sortBy=timeCreated&sortOrder=DESC&limit=50"
    );
    let list: GdsList = serde_json::from_str(&net::get_text(client, &api).await?)?;
    Ok(gds_pick(list, major).map(|(id, sha256, version)| Download {
        url: format!("{GDS}/{id}/content"),
        sha256,
        size: None,
        version: Some(version),
        zip: os == "windows",
    }))
}

async fn resolve(client: &reqwest::Client, flavor: Flavor, major: u32) -> Result<Download> {
    let (os, arch) = target().ok_or_else(|| Error::msg("this system isn't supported for automatic Java download"))?;
    match flavor {
        Flavor::Graal => {
            if let Ok(Some(dl)) = graal_gds(client, major, os, arch).await {
                return Ok(dl);
            }
            let url = graal_url(major, "latest", &major.to_string())?;
            let sha256 = graal_sum(client, &url).await?;
            Ok(Download { zip: url.ends_with(".zip"), url, sha256, size: None, version: None })
        }
        Flavor::Temurin => {
            let api = format!(
                "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type=jre&os={os}"
            );
            let assets: Vec<AdoptiumAsset> = serde_json::from_str(&net::get_text(client, &api).await?)?;
            let asset = assets
                .into_iter()
                .next()
                .ok_or_else(|| Error::msg(format!("Temurin {major} isn't available for this system")))?;
            let pkg = asset.binary.package;
            Ok(Download {
                zip: pkg.link.ends_with(".zip"),
                url: pkg.link,
                sha256: pkg.checksum.to_lowercase(),
                size: pkg.size,
                version: Some(asset.version.openjdk_version),
            })
        }
    }
}

fn java_bin(home: &Path) -> PathBuf {
    home.join("bin").join(if cfg!(windows) { "java.exe" } else { "java" })
}

pub async fn ensure(
    client: &reqwest::Client,
    required: u32,
    progress: &(dyn Fn(&str, u32, u32) + Sync),
) -> Result<Option<JavaInstall>> {
    let Some((flavor, major)) = plan(required) else { return Ok(None) };
    if target().is_none() {
        return Ok(None);
    }
    let flavor = if supported(flavor) { flavor } else { Flavor::Temurin };
    install(client, flavor, major, false, progress).await.map(Some)
}

pub async fn ensure_temurin(
    client: &reqwest::Client,
    major: u32,
    progress: &(dyn Fn(&str, u32, u32) + Sync),
) -> Result<JavaInstall> {
    if target().is_none() {
        return Err(Error::msg("this system isn't supported for automatic Java download"));
    }
    install(client, Flavor::Temurin, major, false, progress).await
}

async fn install(
    client: &reqwest::Client,
    flavor: Flavor,
    major: u32,
    force: bool,
    progress: &(dyn Fn(&str, u32, u32) + Sync),
) -> Result<JavaInstall> {
    static LOCKS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Default::default);
    let lock = LOCKS.lock().unwrap().entry(runtime_id(flavor, major)).or_default().clone();
    let _held = lock.lock().await;
    let home = home_dir(flavor, major);
    if !force && java_bin(&home).is_file() {
        if let Some(found) = java::probe(&java_bin(&home)).await {
            return Ok(found);
        }
    }

    let stage = format!("Downloading {} {major}", flavor.label());
    progress(&stage, 0, 100);
    let dl = resolve(client, flavor, major).await?;
    let ext = if dl.zip { "zip" } else { "tar.gz" };
    let archive = paths::runtimes().join(".download").join(format!("{}-{major}.{ext}", flavor.slug()));
    let job = Job { url: dl.url, path: archive.clone(), check: Check::Sha256(dl.sha256.clone()), size: dl.size };
    let _ = tokio::fs::remove_file(&archive).await;
    let shown = AtomicU32::new(u32::MAX);
    net::download_with_progress(client, &job, Some(&|got, total| {
        if let Some(t) = total.filter(|t| *t > 0) {
            let percent = (got * 100 / t) as u32;
            if shown.swap(percent, Ordering::Relaxed) != percent {
                progress(&stage, percent, 100);
            }
        }
    }))
    .await?;
    if let Err(e) = net::check_cancelled() {
        let _ = tokio::fs::remove_file(&archive).await;
        return Err(e);
    }

    progress(&format!("Installing {} {major}", flavor.label()), 0, 0);
    let staging = paths::runtimes().join(format!(".{}-{major}.tmp", flavor.slug()));
    let (src, dst, final_home, stamp) = (archive.clone(), staging.clone(), home.clone(), dl.sha256);
    tokio::task::spawn_blocking(move || -> Result<()> {
        let _ = crate::fsx::retry(|| std::fs::remove_dir_all(&dst));
        std::fs::create_dir_all(&dst).map_err(Error::at(&dst))?;
        if src.extension().is_some_and(|e| e == "zip") {
            unzip_stripped(&src, &dst)?;
        } else {
            untar_stripped(&src, &dst)?;
        }
        if final_home.exists() {
            crate::fsx::retry(|| std::fs::remove_dir_all(&final_home)).map_err(Error::at(&final_home))?;
        }
        crate::fsx::retry(|| std::fs::rename(&dst, &final_home)).map_err(Error::at(&final_home))?;
        let _ = std::fs::write(final_home.join(STAMP), stamp);
        let _ = std::fs::remove_file(&src);
        Ok(())
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))??;

    java::probe(&java_bin(&home))
        .await
        .ok_or_else(|| Error::msg("The downloaded Java doesn't start"))
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEntry {
    pub id: String,
    pub flavor: String,
    pub label: String,
    pub major: u32,
    pub installed: bool,
    pub version: Option<String>,
    pub path: Option<String>,
}

const CATALOG: &[(Flavor, u32)] = &[
    (Flavor::Temurin, 8),
    (Flavor::Temurin, 17),
    (Flavor::Temurin, 21),
    (Flavor::Temurin, 25),
    (Flavor::Graal, 17),
    (Flavor::Graal, 21),
    (Flavor::Graal, 25),
];

fn supported(flavor: Flavor) -> bool {
    match target() {
        None => false,
        Some((os, arch)) => !(flavor == Flavor::Graal && os == "windows" && arch != "x64"),
    }
}

pub fn runtime_id(flavor: Flavor, major: u32) -> String {
    format!("{}-{major}", flavor.slug())
}

pub fn is_known_id(id: &str) -> bool {
    CATALOG.iter().any(|(f, m)| runtime_id(*f, *m) == id)
}

pub fn home_of(id: &str) -> Option<PathBuf> {
    is_known_id(id).then(|| paths::runtimes().join(id))
}

pub async fn catalog() -> Vec<RuntimeEntry> {
    let probes = CATALOG.iter().filter(|(f, _)| supported(*f)).map(|(f, m)| async move {
        let bin = java_bin(&home_dir(*f, *m));
        let found = if bin.is_file() { java::probe(&bin).await } else { None };
        RuntimeEntry {
            id: runtime_id(*f, *m),
            flavor: f.slug().into(),
            label: f.label().into(),
            major: *m,
            installed: found.is_some(),
            version: found.as_ref().map(|j| j.version.clone()),
            path: found.map(|j| j.path),
        }
    });
    futures_util::future::join_all(probes).await
}

pub async fn install_by_id(
    client: &reqwest::Client,
    flavor: &str,
    major: u32,
    force: bool,
    progress: &(dyn Fn(&str, u32, u32) + Sync),
) -> Result<JavaInstall> {
    let flavor = Flavor::parse(flavor).ok_or_else(|| Error::msg("unknown Java distribution"))?;
    if !is_known_id(&runtime_id(flavor, major)) || !supported(flavor) {
        return Err(Error::msg("this Java isn't available for this system"));
    }
    static BUSY: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    struct Slot(String);
    impl Drop for Slot {
        fn drop(&mut self) {
            BUSY.lock().unwrap().retain(|id| *id != self.0);
        }
    }
    let id = runtime_id(flavor, major);
    {
        let mut busy = BUSY.lock().unwrap();
        if busy.contains(&id) {
            return Err(Error::msg("This Java is already being installed"));
        }
        busy.push(id.clone());
    }
    let _slot = Slot(id);
    install(client, flavor, major, force, progress).await
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeUpdate {
    pub id: String,
    pub flavor: String,
    pub label: String,
    pub major: u32,
    pub current: String,
    pub latest: Option<String>,
}

fn version_key(version: &str) -> Vec<u32> {
    version.split(['+', '-']).next().unwrap_or_default().split(['.', '_']).map_while(|p| p.parse().ok()).collect()
}

async fn outdated(client: &reqwest::Client, flavor: Flavor, major: u32) -> Option<RuntimeUpdate> {
    let home = home_dir(flavor, major);
    let bin = java_bin(&home);
    if !bin.is_file() {
        return None;
    }
    let current = java::probe(&bin).await?;
    let latest = resolve(client, flavor, major).await.ok()?;
    let stamp = std::fs::read_to_string(home.join(STAMP)).ok().map(|s| s.trim().to_lowercase());
    if stamp.as_deref() == Some(latest.sha256.as_str()) {
        return None;
    }
    let newer = match &latest.version {
        Some(v) => version_key(v) > version_key(&current.version),
        None => {
            let have = match stamp {
                Some(s) => s,
                None => {
                    let sum = graal_sum(client, &graal_url(major, "archive", &current.version).ok()?).await.ok()?;
                    if sum == latest.sha256 {
                        let _ = std::fs::write(home.join(STAMP), &sum);
                    }
                    sum
                }
            };
            have != latest.sha256
        }
    };
    newer.then(|| RuntimeUpdate {
        id: runtime_id(flavor, major),
        flavor: flavor.slug().into(),
        label: flavor.label().into(),
        major,
        current: current.version,
        latest: latest.version.map(|v| v.split(['+', '-']).next().unwrap_or_default().to_string()),
    })
}

pub async fn updates(client: &reqwest::Client) -> Vec<RuntimeUpdate> {
    let checks = CATALOG.iter().filter(|(f, _)| supported(*f)).map(|&(f, m)| outdated(client, f, m));
    futures_util::future::join_all(checks).await.into_iter().flatten().collect()
}

fn fits(major: u32, required: u32) -> bool {
    if required <= 8 { major == 8 } else { major >= required }
}

pub async fn preferred(id: &str, required: u32) -> Option<JavaInstall> {
    let home = home_of(id)?;
    let found = java::probe(&java_bin(&home)).await?;
    fits(found.major, required).then_some(found)
}

fn stripped(path: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    parts.next()?;
    let rest: PathBuf = parts.as_path().into();
    if rest.as_os_str().is_empty() || !rest.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(rest)
}

fn untar_stripped(archive: &Path, dest: &Path) -> Result<()> {
    let gz = flate2::read::GzDecoder::new(std::fs::File::open(archive)?);
    let mut tar = tar::Archive::new(gz);
    for entry in tar.entries()? {
        let mut entry = entry?;
        let Some(rel) = stripped(&entry.path()?) else { continue };
        let out = dest.join(rel);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        entry.unpack(out)?;
    }
    Ok(())
}

fn unzip_stripped(archive: &Path, dest: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name().and_then(|p| stripped(&p)) else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut entry, &mut std::fs::File::create(out)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_maps_mojang_versions() {
        assert_eq!(plan(8), Some((Flavor::Temurin, 8)));
        assert_eq!(plan(16), Some((Flavor::Graal, 21)));
        assert_eq!(plan(17), Some((Flavor::Graal, 21)));
        assert_eq!(plan(21), Some((Flavor::Graal, 21)));
        assert_eq!(plan(25), Some((Flavor::Graal, 25)));
        assert_eq!(plan(30), None);
    }

    #[test]
    fn default_java_keeps_old_versions_on_java_8() {
        assert!(fits(8, 8));
        assert!(!fits(25, 8));
        assert!(fits(25, 21));
        assert!(!fits(21, 25));
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_key("21.0.13.1+2-LTS") > version_key("21.0.13"));
        assert!(version_key("21.0.13") > version_key("21.0.9"));
        assert!(version_key("1.8.0_514-b01") > version_key("1.8.0_502"));
        assert_eq!(version_key("25.0.5.1+2-LTS"), version_key("25.0.5.1"));
    }

    #[test]
    fn gds_picks_newest_free_release() {
        let sum = |c: char| c.to_string().repeat(64);
        let item = |id: &str, version: &str, free: bool, c: char| {
            format!(r#"{{"id":"{id}","checksum":"{}","isLicenseImplicitlyAccepted":{free},"metadata":[{{"key":"os","value":"linux"}},{{"key":"version","value":"{version}"}}]}}"#, sum(c))
        };
        let json = format!(
            r#"{{"items":[{},{},{},{},{}]}}"#,
            item("A1", "25.6.5.1", true, 'a'),
            item("B2", "25.0.5.1", true, 'b'),
            item("C3", "25.0.5.0.3", true, 'c'),
            item("D4", "25.0.6", false, 'd'),
            item("E/5", "25.0.9", true, 'e'),
        );
        let picked = gds_pick(serde_json::from_str(&json).unwrap(), 25).unwrap();
        assert_eq!(picked, ("B2".to_string(), sum('b'), "25.0.5.1".to_string()));
        let none = format!(r#"{{"items":[{}]}}"#, item("X1", "21.0.13.1", false, 'f'));
        assert!(gds_pick(serde_json::from_str(&none).unwrap(), 21).is_none());
    }

    #[test]
    fn strip_rejects_traversal() {
        assert_eq!(stripped(Path::new("jdk-21/bin/java")), Some(PathBuf::from("bin/java")));
        assert_eq!(stripped(Path::new("jdk-21")), None);
        assert_eq!(stripped(Path::new("jdk-21/../evil")), None);
    }

    #[tokio::test]
    #[ignore]
    async fn runtime_install_cancels_cleanly() {
        let home = home_dir(Flavor::Temurin, 25);
        assert!(!home.exists());
        let progress = |_: &str, done: u32, total: u32| {
            if total == 100 && done >= 5 {
                net::cancel("cancel-test");
            }
        };
        let result = net::cancellable("cancel-test", install_by_id(&net::client(), "temurin", 25, false, &progress)).await;
        assert_eq!(result.unwrap_err().to_string(), net::CANCELLED);
        assert!(!home.exists());
        let leftovers: Vec<_> = std::fs::read_dir(paths::runtimes().join(".download"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[tokio::test]
    #[ignore]
    async fn runtime_updates_live() {
        let client = net::client();
        let found = updates(&client).await;
        eprintln!("{found:#?}");
        for u in found.iter().filter(|u| u.flavor == "temurin") {
            let java = install_by_id(&client, &u.flavor, u.major, true, &|_, _, _| {}).await.unwrap();
            eprintln!("updated to {}", java.version);
        }
        assert!(updates(&client).await.iter().all(|u| u.flavor != "temurin"));
    }

    #[tokio::test]
    #[ignore]
    async fn runtime_download() {
        let client = net::client();
        let progress = |s: &str, d: u32, t: u32| {
            if d.is_multiple_of(25) {
                eprintln!("{s} {d}/{t}");
            }
        };
        let j8 = ensure(&client, 8, &progress).await.unwrap().unwrap();
        eprintln!("{j8:?}");
        assert_eq!(j8.major, 8);
        let j21 = ensure(&client, 21, &progress).await.unwrap().unwrap();
        eprintln!("{j21:?}");
        assert_eq!(j21.major, 21);
        assert!(j21.is_graal, "GraalVM atteso");
    }
}
