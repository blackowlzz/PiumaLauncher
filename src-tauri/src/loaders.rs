
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::hostenv::HostEnv;
use crate::minecraft::{self, VersionJson};
use crate::net::{self, Check, Job};
use crate::{java, paths, runtime};

pub type Progress<'a> = &'a (dyn Fn(&str, u32, u32) + Sync);

const FORGE_MAVEN: &str = "https://maven.minecraftforge.net";
const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases";

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Loader {
    #[default]
    Vanilla,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
}

struct Artifact {
    base: &'static str,
    group: &'static str,
    name: &'static str,
    prefix: String,
    full: bool,
}

impl Artifact {
    fn metadata_url(&self) -> String {
        format!("{}/{}/{}/maven-metadata.xml", self.base, self.group, self.name)
    }

    fn version(&self, v: &str) -> String {
        if self.full { format!("{}{v}", self.prefix) } else { v.to_string() }
    }

    fn installer_url(&self, v: &str) -> String {
        let full = self.version(v);
        format!("{}/{}/{}/{full}/{}-{full}-installer.jar", self.base, self.group, self.name, self.name)
    }
}

fn neoforge_prefix(mc: &str) -> String {
    let stripped = mc.strip_prefix("1.");
    let want = if stripped.is_some() { 2 } else { 3 };
    let mut parts: Vec<&str> = stripped.unwrap_or(mc).split('.').collect();
    while parts.len() < want {
        parts.push("0");
    }
    format!("{}.", parts.join("."))
}

fn artifact(loader: Loader, mc: &str) -> Option<Artifact> {
    match loader {
        Loader::Forge => Some(Artifact {
            base: FORGE_MAVEN,
            group: "net/minecraftforge",
            name: "forge",
            prefix: format!("{mc}-"),
            full: true,
        }),
        Loader::NeoForge if mc == "1.20.1" => Some(Artifact {
            base: NEOFORGE_MAVEN,
            group: "net/neoforged",
            name: "forge",
            prefix: format!("{mc}-"),
            full: true,
        }),
        Loader::NeoForge => Some(Artifact {
            base: NEOFORGE_MAVEN,
            group: "net/neoforged",
            name: "neoforge",
            prefix: neoforge_prefix(mc),
            full: false,
        }),
        _ => None,
    }
}

impl Loader {
    fn meta_base(self) -> Option<&'static str> {
        match self {
            Loader::Vanilla => None,
            Loader::Fabric => Some("https://meta.fabricmc.net/v2"),
            Loader::Quilt => Some("https://meta.quiltmc.org/v3"),
            Loader::Forge | Loader::NeoForge => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Loader::Vanilla => "Vanilla",
            Loader::Fabric => "Fabric",
            Loader::Quilt => "Quilt",
            Loader::Forge => "Forge",
            Loader::NeoForge => "NeoForge",
        }
    }
}

#[derive(Deserialize)]
struct Entry {
    loader: Info,
}

#[derive(Deserialize)]
struct Info {
    version: String,
    #[serde(default)]
    stable: Option<bool>,
}

pub struct Installed {
    pub id: String,
    pub loader_version: String,
}

fn safe(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
}

fn is_stable(i: &Info) -> bool {
    match i.stable {
        Some(s) => s,
        None => !["alpha", "beta", "rc", "pre"].iter().any(|t| i.version.contains(t)),
    }
}

fn numbers(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap_or(0)).collect()
}

fn maven_versions(xml: &str, art: &Artifact) -> Vec<String> {
    let mut out: Vec<String> = xml
        .split("<version>")
        .skip(1)
        .filter_map(|chunk| chunk.split("</version>").next())
        .filter(|v| v.starts_with(art.prefix.as_str()) && v.len() > art.prefix.len())
        .map(|v| if art.full { v[art.prefix.len()..].to_string() } else { v.to_string() })
        .collect();
    out.sort_by_cached_key(|v| std::cmp::Reverse(numbers(v)));
    let (stable, other): (Vec<_>, Vec<_>) = out
        .into_iter()
        .partition(|v| !["alpha", "beta", "rc", "pre", "snapshot"].iter().any(|t| v.to_lowercase().contains(t)));
    stable.into_iter().chain(other).collect()
}

fn has_installer(loader: Loader, mc: &str) -> bool {
    loader != Loader::Forge || (numbers(mc) >= vec![1, 6, 1] && mc != "1.7.2")
}

fn matching(available: &[String], requested: &str, loader: Loader) -> Option<String> {
    let build = format!("{requested}-");
    available
        .iter()
        .find(|v| v.as_str() == requested)
        .or_else(|| available.iter().find(|v| loader == Loader::Forge && v.starts_with(&build)))
        .cloned()
}

fn without_minecraft_suffix(version: &str, mc: &str) -> String {
    [format!("-{mc}"), format!("-{mc}.0")]
        .iter()
        .find_map(|suffix| version.strip_suffix(suffix.as_str()))
        .unwrap_or(version)
        .to_string()
}

pub async fn versions(client: &reqwest::Client, loader: Loader, mc: &str) -> Result<Vec<String>> {
    if !safe(mc) {
        return Err(Error::msg(format!("{} doesn't support version {mc}", loader.label())));
    }
    if !has_installer(loader, mc) {
        return Ok(Vec::new());
    }
    if let Some(art) = artifact(loader, mc) {
        let xml = net::get_text(client, &art.metadata_url()).await?;
        return Ok(maven_versions(&xml, &art));
    }
    let base = loader.meta_base().ok_or_else(|| Error::msg("Vanilla has no loader"))?;
    let entries: Vec<Entry> =
        serde_json::from_str(&net::get_text(client, &format!("{base}/versions/loader/{mc}")).await?)?;
    let (stable, other): (Vec<_>, Vec<_>) = entries.into_iter().map(|e| e.loader).partition(is_stable);
    Ok(stable.into_iter().chain(other).map(|i| i.version).collect())
}

pub async fn install(
    client: &reqwest::Client,
    loader: Loader,
    mc: &str,
    requested: Option<String>,
    progress: Progress<'_>,
) -> Result<Installed> {
    if loader == Loader::Vanilla {
        return Err(Error::msg("Vanilla has no loader"));
    }
    let available = versions(client, loader, mc).await?;
    let loader_version = match requested.and_then(|v| matching(&available, &v, loader)) {
        Some(v) => v,
        None => available
            .into_iter()
            .next()
            .ok_or_else(|| Error::msg(format!("{} doesn't support Minecraft {mc} yet", loader.label())))?,
    };
    if !safe(&loader_version) {
        return Err(Error::msg("invalid loader version"));
    }

    if let Some(art) = artifact(loader, mc) {
        let id = install_forge_like(client, &art, mc, &loader_version, progress).await?;
        return Ok(Installed { id, loader_version: without_minecraft_suffix(&loader_version, mc) });
    }

    let base = loader.meta_base().ok_or_else(|| Error::msg("Vanilla has no loader"))?;
    let text = net::get_text(client, &format!("{base}/versions/loader/{mc}/{loader_version}/profile/json")).await?;
    let profile: VersionJson = serde_json::from_str(&text)?;
    if !safe(&profile.id) {
        return Err(Error::msg("invalid profile id"));
    }
    let dir = paths::versions().join(&profile.id);
    tokio::fs::create_dir_all(&dir).await?;
    tokio::fs::write(dir.join(format!("{}.json", profile.id)), text).await?;
    Ok(Installed { id: profile.id, loader_version })
}

fn installer_version_id(jar: &std::path::Path) -> Result<String> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let mut read = |name: &str| -> Option<serde_json::Value> {
        let mut entry = archive.by_name(name).ok()?;
        let mut text = String::new();
        entry.read_to_string(&mut text).ok()?;
        serde_json::from_str(&text).ok()
    };
    let id = read("version.json")
        .and_then(|v| v.get("id").and_then(|i| i.as_str().map(String::from)))
        .or_else(|| {
            read("install_profile.json").and_then(|v| {
                v.pointer("/versionInfo/id").or_else(|| v.get("version")).and_then(|i| i.as_str().map(String::from))
            })
        })
        .ok_or_else(|| Error::msg("The installer doesn't describe a version"))?;
    if safe(&id) { Ok(id) } else { Err(Error::msg("invalid profile id")) }
}

struct Legacy {
    version: serde_json::Value,
    library: std::path::PathBuf,
    entry: String,
}

fn legacy_version(info: &serde_json::Value, minecraft: &str) -> serde_json::Value {
    let mut version = info.clone();
    if version.get("inheritsFrom").is_none() {
        version["inheritsFrom"] = minecraft.into();
        if let Some(libraries) = version.get_mut("libraries").and_then(|l| l.as_array_mut()) {
            libraries.retain(|l| ["url", "clientreq", "serverreq"].iter().any(|k| l.get(k).is_some()));
        }
    }
    if minecraft == "1.7.10" {
        if let Some(libraries) = version.get_mut("libraries").and_then(|l| l.as_array_mut()) {
            for name in ["com.google.guava:guava:17.0", "org.apache.commons:commons-lang3:3.3.2"] {
                let artifact = &name[..=name.rfind(':').unwrap_or_default()];
                if !libraries.iter().any(|l| l["name"].as_str().is_some_and(|n| n.starts_with(artifact))) {
                    libraries.push(serde_json::json!({ "name": name }));
                }
            }
        }
    }
    version
}

fn legacy_profile(jar: &std::path::Path) -> Result<Option<Legacy>> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let Ok(mut entry) = archive.by_name("install_profile.json") else { return Ok(None) };
    let mut text = String::new();
    entry.read_to_string(&mut text)?;
    let profile: serde_json::Value = serde_json::from_str(&text)?;
    let Some(info) = profile.get("versionInfo") else { return Ok(None) };
    let field = |name: &str| {
        profile["install"][name]
            .as_str()
            .ok_or_else(|| Error::msg("The installer doesn't describe a version"))
    };
    let library = minecraft::maven_path(field("path")?)
        .map(std::path::PathBuf::from)
        .filter(|p| p.components().all(|c| matches!(c, std::path::Component::Normal(_))))
        .ok_or_else(|| Error::msg("invalid library name in the installer"))?;
    Ok(Some(Legacy { version: legacy_version(info, field("minecraft")?), library, entry: field("filePath")?.to_string() }))
}

fn install_legacy(jar: &std::path::Path, legacy: &Legacy, root: &std::path::Path, id: &str) -> Result<()> {
    let target = root.join("libraries").join(&legacy.library);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(Error::at(parent))?;
    }
    let mut archive = zip::ZipArchive::new(std::fs::File::open(jar)?)?;
    let partial = target.with_extension("jar.part");
    let mut out = std::fs::File::create(&partial).map_err(Error::at(&partial))?;
    std::io::copy(&mut archive.by_name(&legacy.entry)?, &mut out).map_err(Error::at(&partial))?;
    drop(out);
    crate::fsx::retry(|| std::fs::rename(&partial, &target)).map_err(Error::at(&target))?;

    let dir = root.join("versions").join(id);
    std::fs::create_dir_all(&dir).map_err(Error::at(&dir))?;
    let json = dir.join(format!("{id}.json"));
    std::fs::write(&json, serde_json::to_vec_pretty(&legacy.version)?).map_err(Error::at(&json))?;
    Ok(())
}

async fn installer_java(client: &reqwest::Client, mc: &str, progress: Progress<'_>) -> Result<java::JavaInstall> {
    let required = minecraft::resolve(client, mc).await?.required_java().max(17);
    if required <= 21 {
        if let Ok(j) = runtime::ensure_temurin(client, 17, progress).await {
            return Ok(j);
        }
    }
    match runtime::ensure(client, required, progress).await {
        Ok(Some(j)) => Ok(j),
        other => {
            let all = java::detect().await;
            java::pick(&all, required).cloned().ok_or_else(|| {
                let reason = other.err().map(|e| format!(" ({e})")).unwrap_or_default();
                Error::msg(format!("Java {required} or newer is required and couldn't be obtained{reason}"))
            })
        }
    }
}

async fn install_forge_like(
    client: &reqwest::Client,
    art: &Artifact,
    mc: &str,
    loader_version: &str,
    progress: Progress<'_>,
) -> Result<String> {
    let full = art.version(loader_version);
    if !safe(&full) {
        return Err(Error::msg("invalid loader version"));
    }
    let dir = paths::root().join("installers");
    tokio::fs::create_dir_all(&dir).await?;
    let jar = dir.join(format!("{}-{full}-installer.jar", art.name));
    progress("Downloading the loader installer", 0, 0);
    net::download(
        client,
        &Job { url: art.installer_url(loader_version), path: jar.clone(), check: Check::None, size: None },
    )
    .await?;

    static INSTALLER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _held = INSTALLER.lock().await;
    net::check_cancelled()?;
    let reader = jar.clone();
    let id = tokio::task::spawn_blocking(move || installer_version_id(&reader))
        .await
        .map_err(|e| Error::msg(e.to_string()))??;

    let version_dir = paths::versions().join(&id);
    let marker = version_dir.join(".piuma-installed");
    if marker.is_file() && version_dir.join(format!("{id}.json")).is_file() {
        return Ok(id);
    }

    let reader = jar.clone();
    let version_id = id.clone();
    let legacy = tokio::task::spawn_blocking(move || -> Result<bool> {
        let Some(legacy) = legacy_profile(&reader)? else { return Ok(false) };
        install_legacy(&reader, &legacy, &paths::root(), &version_id)?;
        Ok(true)
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))??;
    if legacy {
        minecraft::resolve(client, &id).await?;
        tokio::fs::write(&marker, b"").await?;
        return Ok(id);
    }

    let java = installer_java(client, mc, progress).await?;
    minecraft::resolve(client, mc).await?;
    let root = paths::root();
    let profiles = root.join("launcher_profiles.json");
    if !profiles.is_file() {
        tokio::fs::write(&profiles, r#"{"profiles":{},"version":3}"#).await?;
    }

    progress("Installing the loader", 0, 0);
    let run = tokio::process::Command::new(&java.path)
        .host_env()
        .arg("-jar")
        .arg(&jar)
        .arg("--installClient")
        .arg(&root)
        .current_dir(&root)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    tokio::pin!(run);
    let output = loop {
        tokio::select! {
            out = &mut run => break out?,
            _ = tokio::time::sleep(std::time::Duration::from_millis(250)) => net::check_cancelled()?,
        }
    };
    if !output.status.success() || !version_dir.join(format!("{id}.json")).is_file() {
        let log = format!("{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        let tail: Vec<&str> = log.lines().rev().filter(|l| !l.trim().is_empty()).take(3).collect();
        let tail = tail.into_iter().rev().collect::<Vec<_>>().join(" | ");
        return Err(Error::msg(format!("The loader installer failed: {tail}")));
    }
    tokio::fs::write(&marker, b"").await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forge_without_installer_is_not_offered() {
        assert!(!has_installer(Loader::Forge, "1.5.1"));
        assert!(!has_installer(Loader::Forge, "1.4.7"));
        assert!(!has_installer(Loader::Forge, "1.5.2"));
        assert!(has_installer(Loader::Forge, "1.6.1"));
        assert!(!has_installer(Loader::Forge, "1.7.2"));
        assert!(has_installer(Loader::Forge, "1.7.10"));
        assert!(has_installer(Loader::Forge, "1.8.9"));
        assert!(has_installer(Loader::Forge, "1.21.1"));
        assert!(has_installer(Loader::Fabric, "1.14"));
    }

    #[test]
    fn legacy_profile_without_parent_keeps_only_forge_libraries() {
        let info = serde_json::json!({ "id": "1.6.4-Forge", "libraries": [
            { "name": "net.minecraftforge:minecraftforge:9", "url": "https://maven.minecraftforge.net/" },
            { "name": "net.minecraft:launchwrapper:1.8", "serverreq": true },
            { "name": "org.lwjgl.lwjgl:lwjgl:2.9.0" },
        ]});
        let v = legacy_version(&info, "1.6.4");
        assert_eq!(v["inheritsFrom"], "1.6.4");
        assert_eq!(v["libraries"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn legacy_profile_with_parent_is_left_alone() {
        let info = serde_json::json!({ "id": "x", "inheritsFrom": "1.8.9", "libraries": [{ "name": "a:b:1" }] });
        assert_eq!(legacy_version(&info, "1.8.9"), info);
    }

    #[test]
    fn early_1_7_10_builds_get_the_libraries_later_ones_declare() {
        let names = |v: serde_json::Value| {
            v["libraries"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        let early = serde_json::json!({ "inheritsFrom": "1.7.10", "libraries": [] });
        assert_eq!(names(legacy_version(&early, "1.7.10")), ["com.google.guava:guava:17.0", "org.apache.commons:commons-lang3:3.3.2"]);
        let late = serde_json::json!({ "inheritsFrom": "1.7.10", "libraries": [
            { "name": "com.google.guava:guava:17.0" }, { "name": "org.apache.commons:commons-lang3:3.3.2" },
        ]});
        assert_eq!(legacy_version(&late, "1.7.10"), late);
        let other = serde_json::json!({ "inheritsFrom": "1.8.9", "libraries": [] });
        assert_eq!(legacy_version(&other, "1.8.9"), other);
    }

    #[test]
    fn legacy_install_writes_the_library_and_the_version() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("piuma-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let jar = root.join("installer.jar");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&jar).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("install_profile.json", options).unwrap();
        zip.write_all(br#"{"install":{"path":"net.minecraftforge:forge:1.8.9-1","filePath":"universal.jar","minecraft":"1.8.9"},"versionInfo":{"id":"1.8.9-forge","inheritsFrom":"1.8.9","libraries":[]}}"#).unwrap();
        zip.start_file("universal.jar", options).unwrap();
        zip.write_all(b"forge").unwrap();
        zip.finish().unwrap();

        let legacy = legacy_profile(&jar).unwrap().unwrap();
        install_legacy(&jar, &legacy, &root, "1.8.9-forge").unwrap();
        assert_eq!(std::fs::read(root.join("libraries/net/minecraftforge/forge/1.8.9-1/forge-1.8.9-1.jar")).unwrap(), b"forge");
        assert!(root.join("versions/1.8.9-forge/1.8.9-forge.json").is_file());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn requested_forge_build_is_found_despite_the_minecraft_suffix() {
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let old = list(&["10.13.4.1614-1.7.10", "10.13.2.1291"]);
        assert_eq!(matching(&old, "10.13.4.1614", Loader::Forge).as_deref(), Some("10.13.4.1614-1.7.10"));
        assert_eq!(matching(&old, "10.13.4.1614-1.7.10", Loader::Forge).as_deref(), Some("10.13.4.1614-1.7.10"));
        assert_eq!(matching(&old, "10.13.2.1291", Loader::Forge).as_deref(), Some("10.13.2.1291"));
        assert_eq!(matching(&old, "10.13.4.161", Loader::Forge), None);
        assert_eq!(matching(&list(&["21.1.0-beta"]), "21.1.0", Loader::NeoForge), None);
        assert_eq!(without_minecraft_suffix("10.13.4.1614-1.7.10", "1.7.10"), "10.13.4.1614");
        assert_eq!(without_minecraft_suffix("12.18.0.2000-1.10.0", "1.10"), "12.18.0.2000");
        assert_eq!(without_minecraft_suffix("52.1.22", "1.21.1"), "52.1.22");
    }

    #[test]
    fn safe_rejects_path_tricks() {
        assert!(safe("fabric-loader-0.19.5-1.21.1"));
        assert!(!safe("../x"));
        assert!(!safe("a/b"));
        assert!(!safe(""));
    }

    #[test]
    fn neoforge_prefix_follows_minecraft_version() {
        assert_eq!(neoforge_prefix("1.21.1"), "21.1.");
        assert_eq!(neoforge_prefix("1.21"), "21.0.");
        assert_eq!(neoforge_prefix("26.1.2"), "26.1.2.");
        assert_eq!(neoforge_prefix("26.3"), "26.3.0.");
    }

    #[test]
    fn maven_versions_filter_and_order() {
        let art = artifact(Loader::Forge, "1.21.1").unwrap();
        let xml = "<version>1.20.1-47.0.1</version><version>1.21.1-52.0.1</version><version>1.21.1-52.0.9</version><version>1.21.1-52.1.0-beta</version>";
        assert_eq!(maven_versions(xml, &art), vec!["52.0.9", "52.0.1", "52.1.0-beta"]);
        let old = Artifact { base: "", group: "", name: "forge", prefix: "1.17.1-".into(), full: true };
        let xml = "<version>1.17.1-37.1.1</version><version>1.17.1-37.1.0</version><version>1.17.1-37.0.127</version><version>1.17.1-37.0.9</version><version>1.17.1-37.0.0</version>";
        assert_eq!(maven_versions(xml, &old)[..3], ["37.1.1", "37.1.0", "37.0.127"]);
        let mixed = Artifact { base: "", group: "", name: "forge", prefix: "1.12.2-".into(), full: true };
        let xml = "<version>1.12.2-14.23.5.2860</version><version>1.12.2-14.23.5.2864</version><version>1.12.2-14.23.0.2486</version>";
        assert_eq!(maven_versions(xml, &mixed)[0], "14.23.5.2864");
    }

    #[test]
    fn quilt_betas_are_not_stable() {
        let beta = Info { version: "0.20.0-beta.9".into(), stable: None };
        let rel = Info { version: "0.27.1".into(), stable: None };
        assert!(!is_stable(&beta));
        assert!(is_stable(&rel));
    }
}
