use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::instance::{self, Instance, PackSource};
use crate::loaders::{self, Loader};
use crate::net::{self, Check, Job};
use crate::paths;

const API: &str = "https://api.modrinth.com/v2";
const ALLOWED_HOSTS: [&str; 4] = ["cdn.modrinth.com", "github.com", "raw.githubusercontent.com", "gitlab.com"];
const PAGE_SIZE: u32 = 20;
const MAX_EXTRACT_BYTES: u64 = 4 << 30;

pub type Progress<'a> = &'a (dyn Fn(&str, u32, u32) + Sync);


#[derive(Deserialize)]
struct RawSearch {
    hits: Vec<RawHit>,
    total_hits: u32,
}

#[derive(Deserialize)]
struct RawHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    author: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    versions: Vec<String>,
    #[serde(default)]
    featured_gallery: Option<String>,
    #[serde(default)]
    gallery: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub banner_url: Option<String>,
    pub downloads: u64,
    pub author: String,
    pub categories: Vec<String>,
    pub latest_mc: Option<String>,
    pub game_versions: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub hits: Vec<ProjectHit>,
    pub total: u32,
    pub page_size: u32,
}

fn safe_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn loader_tags(loader: Loader) -> &'static [&'static str] {
    match loader {
        Loader::Vanilla => &[],
        Loader::Fabric => &["fabric"],
        Loader::Quilt => &["quilt", "fabric"],
        Loader::Forge => &["forge"],
        Loader::NeoForge => &["neoforge"],
    }
}

#[derive(Clone, Copy)]
pub struct Search<'a> {
    pub query: &'a str,
    pub project_type: &'a str,
    pub mc_version: Option<&'a str>,
    pub loaders: &'a [String],
    pub categories: &'a [String],
    pub sort: &'a str,
    pub offset: u32,
}

pub async fn search(client: &reqwest::Client, search: Search<'_>) -> Result<SearchResult> {
    let Search { query, project_type, mc_version, loaders, categories, sort, offset } = search;
    if !matches!(project_type, "modpack" | "mod" | "resourcepack" | "shader") {
        return Err(Error::msg("invalid project type"));
    }
    let mut facets = vec![vec![format!("project_type:{project_type}")]];
    if let Some(v) = mc_version.filter(|v| !v.is_empty()) {
        facets.push(vec![format!("versions:{v}")]);
    }
    if !loaders.is_empty() {
        facets.push(loaders.iter().filter(|l| safe_id(l)).map(|l| format!("categories:{l}")).collect());
    }
    for c in categories.iter().filter(|c| safe_id(c)) {
        facets.push(vec![format!("categories:{c}")]);
    }
    let index = if matches!(sort, "downloads" | "follows" | "newest" | "updated") { sort } else { "relevance" };

    let resp = client
        .get(format!("{API}/search"))
        .query(&[
            ("query", query),
            ("facets", &serde_json::to_string(&facets)?),
            ("index", index),
            ("limit", &PAGE_SIZE.to_string()),
            ("offset", &offset.to_string()),
        ])
        .send()
        .await?
        .error_for_status()?;
    let raw: RawSearch = resp.json().await?;
    Ok(SearchResult {
        total: raw.total_hits,
        page_size: PAGE_SIZE,
        hits: raw
            .hits
            .into_iter()
            .map(|h| ProjectHit {
                latest_mc: h.versions.last().cloned(),
                game_versions: h.versions,
                banner_url: h.featured_gallery.or_else(|| h.gallery.into_iter().next()),
                project_id: h.project_id,
                slug: h.slug,
                title: h.title,
                description: h.description,
                icon_url: h.icon_url,
                downloads: h.downloads,
                author: h.author,
                categories: h.categories,
            })
            .collect(),
    })
}


#[derive(Deserialize, Clone)]
struct Version {
    #[serde(default)]
    id: String,
    #[serde(default)]
    project_id: String,
    #[serde(default)]
    version_number: String,
    #[serde(default)]
    name: String,
    version_type: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    date_published: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    files: Vec<VFile>,
    #[serde(default)]
    dependencies: Vec<Dep>,
}

#[derive(Deserialize, Clone)]
pub(crate) struct VFile {
    pub(crate) url: String,
    pub(crate) filename: String,
    #[serde(default)]
    pub(crate) primary: bool,
    #[serde(default)]
    pub(crate) size: Option<u64>,
    pub(crate) hashes: Hashes,
}

#[derive(Deserialize, Clone, Default)]
pub(crate) struct Hashes {
    #[serde(default)]
    pub(crate) sha1: Option<String>,
    #[serde(default)]
    pub(crate) sha512: Option<String>,
}

#[derive(Deserialize, Clone)]
struct Dep {
    #[serde(default)]
    project_id: Option<String>,
    dependency_type: String,
}

async fn versions_of(
    client: &reqwest::Client,
    project: &str,
    mc: Option<&str>,
    loaders: &[&str],
) -> Result<Vec<Version>> {
    if !safe_id(project) {
        return Err(Error::msg("invalid project id"));
    }
    let mut params: Vec<(&str, String)> = vec![];
    if let Some(mc) = mc {
        params.push(("game_versions", serde_json::to_string(&[mc])?));
    }
    if !loaders.is_empty() {
        params.push(("loaders", serde_json::to_string(loaders)?));
    }
    let resp = client
        .get(format!("{API}/project/{project}/version"))
        .query(&params)
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json().await?)
}

async fn pinned_version(client: &reqwest::Client, project: &str, version_id: &str, mc: &str, tags: &[&str], kind: Content) -> Result<Version> {
    if !safe_id(version_id) {
        return Err(Error::msg("invalid version id"));
    }
    let v: Version = client.get(format!("{API}/version/{version_id}")).send().await?.error_for_status()?.json().await?;
    if v.project_id != project {
        return Err(Error::msg("this version does not belong to the project"));
    }
    if !version_fits(&v, mc, tags, kind) {
        return Err(Error::msg(format!("This version is not compatible with Minecraft {mc} on this instance")));
    }
    Ok(v)
}

fn version_fits(v: &Version, mc: &str, tags: &[&str], kind: Content) -> bool {
    v.game_versions.iter().any(|g| g == mc) && (kind != Content::Mods || v.loaders.iter().any(|l| tags.contains(&l.as_str())))
}

fn best(versions: Vec<Version>) -> Option<Version> {
    let first_release = versions.iter().position(|v| v.version_type == "release");
    versions.into_iter().nth(first_release.unwrap_or(0))
}

fn primary(v: &Version) -> Option<&VFile> {
    v.files.iter().find(|f| f.primary).or(v.files.first())
}

pub(crate) fn allowed_url(url: &str) -> Result<()> {
    let parsed = reqwest::Url::parse(url).map_err(|_| Error::msg("invalid download URL"))?;
    let host_ok = parsed.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h));
    if parsed.scheme() == "https" && host_ok {
        Ok(())
    } else {
        Err(Error::msg(format!("download from a disallowed host: {url}")))
    }
}

pub(crate) fn plain_file_name(name: &str) -> Result<&str> {
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && Path::new(name).components().count() == 1;
    if ok { Ok(name) } else { Err(Error::msg(format!("invalid file name: {name}"))) }
}


#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    Mods,
    Resourcepacks,
    Shaderpacks,
}

impl Content {
    pub(crate) fn folder(self) -> &'static str {
        match self {
            Content::Mods => "mods",
            Content::Resourcepacks => "resourcepacks",
            Content::Shaderpacks => "shaderpacks",
        }
    }

    fn accepts(self, name: &str) -> bool {
        match self {
            Content::Mods => name.ends_with(".jar") || name.ends_with(".jar.disabled"),
            _ => name.ends_with(".zip"),
        }
    }
}


pub async fn install_content(
    client: &reqwest::Client,
    inst: &Instance,
    project_id: &str,
    kind: Content,
    version_id: Option<&str>,
    progress: Progress<'_>,
) -> Result<Vec<String>> {
    let tags: &[&str] = if kind == Content::Mods { loader_tags(inst.loader) } else { &[] };
    if kind == Content::Mods && tags.is_empty() {
        return Err(Error::msg("This instance is Vanilla: create one with a mod loader to use mods"));
    }
    let dir = paths::game_dir(&inst.id).join(kind.folder());
    tokio::fs::create_dir_all(&dir).await?;

    let mut queue = vec![project_id.to_string()];
    let mut seen: HashSet<String> = HashSet::new();
    let mut installed = vec![];

    while let Some(project) = queue.pop() {
        if !seen.insert(project.clone()) || seen.len() > 40 {
            continue;
        }
        let is_root = project == project_id;
        let found = match version_id.filter(|_| is_root) {
            Some(id) => match pinned_version(client, &project, id, &inst.mc_version, tags, kind).await {
                Ok(v) => Some(v),
                Err(_) => best(versions_of(client, &project, Some(&inst.mc_version), tags).await?),
            },
            None => best(versions_of(client, &project, Some(&inst.mc_version), tags).await?),
        };
        let Some(version) = found else {
            if is_root {
                return Err(Error::msg(format!("No version compatible with Minecraft {}", inst.mc_version)));
            }
            continue;
        };
        let file = primary(&version).ok_or_else(|| Error::msg("this version has no files"))?;
        allowed_url(&file.url)?;
        let name = plain_file_name(&file.filename)?;
        if !kind.accepts(name) {
            return Err(Error::msg(format!("unexpected format for {}: {name}", kind.folder())));
        }
        progress(&format!("Downloading {name}"), 0, 0);
        net::download(
            client,
            &Job {
                url: file.url.clone(),
                path: dir.join(name),
                check: Check::sha1(file.hashes.sha1.clone()),
                size: file.size,
            },
        )
        .await?;
        installed.push(name.to_string());

        if kind == Content::Mods {
            queue.extend(
                version
                    .dependencies
                    .iter()
                    .filter(|d| d.dependency_type == "required")
                    .filter_map(|d| d.project_id.clone()),
            );
        }
    }
    Ok(installed)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModFile {
    pub file_name: String,
    pub size: u64,
    pub enabled: bool,
}

pub fn list_content(instance_id: &str, kind: Content) -> Result<Vec<ModFile>> {
    instance::check_id(instance_id)?;
    let dir = paths::game_dir(instance_id).join(kind.folder());
    let mut out: Vec<ModFile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            let name = e.file_name().to_string_lossy().into_owned();
            (meta.is_file() && kind.accepts(&name)).then(|| ModFile {
                enabled: !name.ends_with(".disabled"),
                file_name: name,
                size: meta.len(),
            })
        })
        .collect();
    out.sort_by_cached_key(|c| c.file_name.to_lowercase());
    Ok(out)
}

fn content_path(instance_id: &str, kind: Content, file_name: &str) -> Result<PathBuf> {
    instance::check_id(instance_id)?;
    let name = plain_file_name(file_name)?;
    if !kind.accepts(name) {
        return Err(Error::msg("invalid file type"));
    }
    Ok(paths::game_dir(instance_id).join(kind.folder()).join(name))
}

pub fn remove_content(instance_id: &str, kind: Content, file_name: &str) -> Result<()> {
    std::fs::remove_file(content_path(instance_id, kind, file_name)?)?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferResult {
    pub done: u32,
    pub skipped: u32,
}

pub fn transfer_content(from: &str, to: &str, kind: Content, files: &[String], remove_source: bool) -> Result<TransferResult> {
    instance::check_id(from)?;
    instance::check_id(to)?;
    if from == to {
        return Err(Error::msg("Pick a different instance"));
    }
    let dest_dir = paths::game_dir(to).join(kind.folder());
    std::fs::create_dir_all(&dest_dir)?;
    let mut result = TransferResult { done: 0, skipped: 0 };
    for file in files {
        let src = content_path(from, kind, file)?;
        let base = file.strip_suffix(".disabled").unwrap_or(file);
        let exists = dest_dir.join(base).exists() || dest_dir.join(format!("{base}.disabled")).exists();
        if exists || !src.is_file() {
            result.skipped += 1;
            continue;
        }
        let dest = dest_dir.join(file);
        let tmp = dest_dir.join(format!(".{file}.part"));
        std::fs::copy(&src, &tmp)?;
        std::fs::rename(&tmp, &dest)?;
        if remove_source {
            std::fs::remove_file(&src)?;
        }
        result.done += 1;
    }
    Ok(result)
}

pub fn import_content(instance_id: &str, kind: Content, files: &[String]) -> Result<TransferResult> {
    instance::check_id(instance_id)?;
    let dest_dir = paths::game_dir(instance_id).join(kind.folder());
    std::fs::create_dir_all(&dest_dir)?;
    let mut result = TransferResult { done: 0, skipped: 0 };
    for file in files {
        let src = PathBuf::from(file);
        let Some(name) = src.file_name().and_then(|n| n.to_str()) else {
            result.skipped += 1;
            continue;
        };
        let base = name.strip_suffix(".disabled").unwrap_or(name);
        let ok = plain_file_name(name).is_ok() && kind.accepts(name) && src.is_file();
        if !ok || dest_dir.join(base).exists() || dest_dir.join(format!("{base}.disabled")).exists() {
            result.skipped += 1;
            continue;
        }
        let tmp = dest_dir.join(format!(".{name}.part"));
        std::fs::copy(&src, &tmp)?;
        std::fs::rename(&tmp, dest_dir.join(name))?;
        result.done += 1;
    }
    Ok(result)
}

pub fn set_mod_enabled(instance_id: &str, file_name: &str, enabled: bool) -> Result<()> {
    let from = content_path(instance_id, Content::Mods, file_name)?;
    let base = file_name.strip_suffix(".disabled").unwrap_or(file_name);
    let target = if enabled { base.to_string() } else { format!("{base}.disabled") };
    let to = from.with_file_name(target);
    if to != from {
        std::fs::rename(from, to)?;
    }
    Ok(())
}

#[derive(Debug, Serialize, Clone)]
pub struct Tag {
    pub name: String,
    pub header: String,
    pub icon: String,
}

#[derive(Debug, Serialize)]
pub struct Tags {
    pub categories: Vec<Tag>,
    pub loaders: Vec<Tag>,
}

const HEADERS: [&str; 4] = ["categories", "features", "resolutions", "performance impact"];

fn tag_order(t: &Tag) -> (usize, u32, String) {
    let group = HEADERS.iter().position(|h| *h == t.header).unwrap_or(HEADERS.len());
    let digits: String = t.name.chars().take_while(|c| c.is_ascii_digit()).collect();
    (group, digits.parse().unwrap_or(0), t.name.clone())
}

pub async fn tags(client: &reqwest::Client, project_type: &str) -> Result<Tags> {
    #[derive(Deserialize)]
    struct Cat {
        name: String,
        project_type: String,
        header: String,
        icon: String,
    }
    #[derive(Deserialize)]
    struct Ld {
        name: String,
        icon: String,
        supported_project_types: Vec<String>,
    }
    let (cat_url, loader_url) = (format!("{API}/tag/category"), format!("{API}/tag/loader"));
    let (cats, lds) = tokio::try_join!(net::get_text(client, &cat_url), net::get_text(client, &loader_url))?;
    let cats: Vec<Cat> = serde_json::from_str(&cats)?;
    let lds: Vec<Ld> = serde_json::from_str(&lds)?;
    let mut categories: Vec<Tag> = cats
        .into_iter()
        .filter(|c| c.project_type == project_type)
        .map(|c| Tag { name: c.name, header: c.header, icon: c.icon })
        .collect();
    categories.sort_by_key(tag_order);
    let loaders = lds
        .into_iter()
        .filter(|l| l.supported_project_types.iter().any(|t| t == project_type))
        .map(|l| Tag { name: l.name, header: String::new(), icon: l.icon })
        .collect();
    Ok(Tags { categories, loaders })
}

type HashKey = (PathBuf, u64, u64);

static HASH_CACHE: std::sync::Mutex<Option<HashMap<HashKey, String>>> = std::sync::Mutex::new(None);

pub(crate) fn sha1_of(path: &Path) -> Result<String> {
    use sha1::{Digest, Sha1};
    let meta = std::fs::metadata(path)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let key = (path.to_path_buf(), meta.len(), mtime);
    if let Some(h) = HASH_CACHE.lock().unwrap().get_or_insert_with(HashMap::new).get(&key) {
        return Ok(h.clone());
    }
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let hash = hex::encode(hasher.finalize());
    HASH_CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, hash.clone());
    Ok(hash)
}

#[derive(Deserialize, Clone)]
pub(crate) struct ApiVersion {
    pub(crate) id: String,
    project_id: String,
    version_number: String,
    #[serde(default)]
    pub(crate) files: Vec<VFile>,
}

#[derive(Deserialize)]
struct ApiProject {
    id: String,
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon_url: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMeta {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VersionMeta {
    pub id: String,
    pub number: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentEntry {
    pub file_name: String,
    pub size: u64,
    pub enabled: bool,
    pub project: Option<ProjectMeta>,
    pub version: Option<VersionMeta>,
    pub update: Option<VersionMeta>,
}

fn update_loaders(inst: &Instance, kind: Content) -> Option<Vec<String>> {
    match kind {
        Content::Mods => Some(loader_tags(inst.loader).iter().map(|s| s.to_string()).collect()),
        Content::Resourcepacks => Some(vec!["minecraft".into()]),
        Content::Shaderpacks => None,
    }
}

pub(crate) async fn lookup_versions(client: &reqwest::Client, hashes: &[String]) -> Result<HashMap<String, ApiVersion>> {
    let resp = client
        .post(format!("{API}/version_files"))
        .json(&serde_json::json!({ "hashes": hashes, "algorithm": "sha1" }))
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json().await?)
}

async fn lookup_updates(client: &reqwest::Client, inst: &Instance, kind: Content, hashes: &[String]) -> Result<HashMap<String, ApiVersion>> {
    let Some(loaders) = update_loaders(inst, kind).filter(|l| !l.is_empty()) else { return Ok(HashMap::new()) };
    let resp = client
        .post(format!("{API}/version_files/update"))
        .json(&serde_json::json!({ "hashes": hashes, "algorithm": "sha1", "loaders": loaders, "game_versions": [inst.mc_version] }))
        .send()
        .await?
        .error_for_status()?;
    Ok(resp.json().await?)
}

async fn fetch_projects(client: &reqwest::Client, ids: &[&str]) -> HashMap<String, ApiProject> {
    let mut out = HashMap::new();
    for chunk in ids.chunks(100) {
        let Ok(query) = serde_json::to_string(chunk) else { continue };
        let resp = client.get(format!("{API}/projects")).query(&[("ids", query)]).send().await.and_then(|r| r.error_for_status());
        if let Ok(r) = resp {
            for p in r.json::<Vec<ApiProject>>().await.unwrap_or_default() {
                out.insert(p.id.clone(), p);
            }
        }
    }
    out
}

fn meta_of(p: &ApiProject) -> ProjectMeta {
    ProjectMeta {
        id: p.id.clone(),
        slug: p.slug.clone(),
        title: p.title.clone(),
        description: p.description.clone(),
        icon_url: p.icon_url.clone().filter(|u| u.starts_with("https://cdn.modrinth.com/")),
    }
}

pub async fn content_details(client: &reqwest::Client, inst: &Instance, kind: Content) -> Result<Vec<ContentEntry>> {
    let files = list_content(&inst.id, kind)?;
    let dir = paths::game_dir(&inst.id).join(kind.folder());
    let names: Vec<String> = files.iter().map(|f| f.file_name.clone()).collect();
    let hashes: Vec<(String, String)> = tokio::task::spawn_blocking(move || {
        names.into_iter().filter_map(|n| sha1_of(&dir.join(&n)).ok().map(|h| (n, h))).collect()
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))?;
    let unique: Vec<String> = hashes.iter().map(|(_, h)| h.clone()).collect::<HashSet<_>>().into_iter().collect();

    let (versions, updates, projects) = if unique.is_empty() {
        (HashMap::new(), HashMap::new(), HashMap::new())
    } else {
        let (versions, updates) = tokio::join!(lookup_versions(client, &unique), lookup_updates(client, inst, kind, &unique));
        let (versions, updates) = (versions.unwrap_or_default(), updates.unwrap_or_default());
        let ids: Vec<&str> = versions.values().map(|v| v.project_id.as_str()).collect::<HashSet<_>>().into_iter().collect();
        let projects = fetch_projects(client, &ids).await;
        (versions, updates, projects)
    };

    let hash_of: HashMap<&str, &str> = hashes.iter().map(|(n, h)| (n.as_str(), h.as_str())).collect();
    Ok(files
        .into_iter()
        .map(|f| {
            let h = hash_of.get(f.file_name.as_str()).copied().unwrap_or("");
            let version = versions.get(h);
            let latest = updates.get(h).filter(|u| version.is_some_and(|v| v.id != u.id));
            ContentEntry {
                project: version.and_then(|v| projects.get(&v.project_id)).map(meta_of),
                version: version.map(|v| VersionMeta { id: v.id.clone(), number: v.version_number.clone() }),
                update: latest.map(|u| VersionMeta { id: u.id.clone(), number: u.version_number.clone() }),
                file_name: f.file_name,
                size: f.size,
                enabled: f.enabled,
            }
        })
        .collect())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledProject {
    pub project_id: String,
    pub file_name: String,
    pub update: bool,
}

pub async fn installed_projects(client: &reqwest::Client, inst: &Instance, kind: Content, check_updates: bool) -> Result<Vec<InstalledProject>> {
    let files = list_content(&inst.id, kind)?;
    let dir = paths::game_dir(&inst.id).join(kind.folder());
    let hashes: Vec<(String, String)> = tokio::task::spawn_blocking(move || {
        files.into_iter().filter_map(|f| sha1_of(&dir.join(&f.file_name)).ok().map(|h| (f.file_name, h))).collect()
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))?;
    if hashes.is_empty() {
        return Ok(vec![]);
    }
    let unique: Vec<String> = hashes.iter().map(|(_, h)| h.clone()).collect::<HashSet<_>>().into_iter().collect();
    let (versions, updates) = if check_updates {
        let (v, u) = tokio::join!(lookup_versions(client, &unique), lookup_updates(client, inst, kind, &unique));
        (v?, u.unwrap_or_default())
    } else {
        (lookup_versions(client, &unique).await?, HashMap::new())
    };
    Ok(pick_installed(hashes, &versions, &updates))
}

fn pick_installed(hashes: Vec<(String, String)>, versions: &HashMap<String, ApiVersion>, updates: &HashMap<String, ApiVersion>) -> Vec<InstalledProject> {
    let mut seen = HashSet::new();
    hashes
        .into_iter()
        .filter_map(|(file_name, hash)| {
            let version = versions.get(&hash)?;
            seen.insert(version.project_id.clone()).then(|| InstalledProject {
                project_id: version.project_id.clone(),
                update: updates.get(&hash).is_some_and(|u| u.id != version.id),
                file_name,
            })
        })
        .collect()
}

pub async fn update_content(client: &reqwest::Client, inst: &Instance, kind: Content, file_name: &str) -> Result<String> {
    let old = content_path(&inst.id, kind, file_name)?;
    let hash = sha1_of(&old)?;
    let latest = lookup_updates(client, inst, kind, std::slice::from_ref(&hash))
        .await?
        .remove(&hash)
        .ok_or_else(|| Error::msg("no update available"))?;
    let file = latest
        .files
        .iter()
        .find(|f| f.primary)
        .or(latest.files.first())
        .ok_or_else(|| Error::msg("the new version has no files"))?;
    allowed_url(&file.url)?;
    let new_name = plain_file_name(&file.filename)?;
    if !kind.accepts(new_name) {
        return Err(Error::msg(format!("unexpected format for {}: {new_name}", kind.folder())));
    }
    let dir = paths::game_dir(&inst.id).join(kind.folder());
    net::download(
        client,
        &Job { url: file.url.clone(), path: dir.join(new_name), check: Check::sha1(file.hashes.sha1.clone()), size: file.size },
    )
    .await?;

    let was_disabled = file_name.ends_with(".disabled");
    let final_name = if was_disabled { format!("{new_name}.disabled") } else { new_name.to_string() };
    if was_disabled {
        std::fs::rename(dir.join(new_name), dir.join(&final_name))?;
    }
    if old != dir.join(&final_name) {
        let _ = std::fs::remove_file(old);
    }
    Ok(final_name)
}


#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    name: String,
    files: Vec<IndexFile>,
    dependencies: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexFile {
    path: String,
    #[serde(default)]
    hashes: Hashes,
    #[serde(default)]
    env: Option<Env>,
    downloads: Vec<String>,
    #[serde(default)]
    file_size: Option<u64>,
}

#[derive(Deserialize)]
struct Env {
    #[serde(default)]
    client: Option<String>,
}

fn relative_safe(path: &str) -> Option<PathBuf> {
    let p = Path::new(path);
    (!path.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))).then(|| p.to_path_buf())
}

fn read_index(archive: &Path) -> Result<Index> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    let entry = zip
        .by_name("modrinth.index.json")
        .map_err(|_| Error::msg("Not a valid Modrinth modpack (modrinth.index.json is missing)"))?;
    let mut text = String::new();
    entry.take(32 << 20).read_to_string(&mut text)?;
    Ok(serde_json::from_str(&text)?)
}

const OVERRIDE_PREFIXES: [&str; 2] = ["overrides/", "client-overrides/"];

fn pack_key(rel: &Path) -> String {
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

struct Hashing<W> {
    inner: W,
    hasher: sha1::Sha1,
}

impl<W: std::io::Write> std::io::Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        sha1::Digest::update(&mut self.hasher, &buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn same_hash(path: &Path, expected: &str) -> bool {
    !expected.is_empty() && sha1_of(path).is_ok_and(|now| now.eq_ignore_ascii_case(expected))
}

fn user_owned(previous: &BTreeMap<String, String>, key: &str, game_dir: &Path) -> bool {
    if let Some(rest) = key.strip_prefix("saves/") {
        let world = rest.split('/').next().unwrap_or("");
        if game_dir.join("saves").join(world).exists() {
            return true;
        }
    }
    let path = game_dir.join(key);
    path.exists() && previous.get(key).is_none_or(|old| !same_hash(&path, old))
}

fn override_keys(archive: &Path) -> Result<HashSet<String>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    let mut keys = HashSet::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Ok(name) = entry.name() else { continue };
        let rest = OVERRIDE_PREFIXES.iter().find_map(|p| name.strip_prefix(p));
        if let Some(rel) = rest.and_then(relative_safe) {
            keys.insert(pack_key(&rel));
        }
    }
    Ok(keys)
}

fn apply_overrides(archive: &Path, game_dir: &Path, previous: Option<&BTreeMap<String, String>>) -> Result<BTreeMap<String, String>> {
    use sha1::{Digest, Sha1};
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    let mut total = 0u64;
    let mut files = BTreeMap::new();
    let mut keep: HashMap<String, bool> = HashMap::new();
    for prefix in OVERRIDE_PREFIXES {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            let Ok(name) = entry.name().map(|n| n.into_owned()) else { continue };
            let Some(rest) = name.strip_prefix(prefix) else { continue };
            let Some(rel) = relative_safe(rest) else { continue };
            let out = game_dir.join(&rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&out)?;
                continue;
            }
            let key = pack_key(&rel);
            let skip = *keep.entry(key.clone()).or_insert_with(|| previous.is_some_and(|prev| user_owned(prev, &key, game_dir)));
            let limit = MAX_EXTRACT_BYTES - total;
            let (written, hasher) = if skip {
                let mut sink = Hashing { inner: std::io::sink(), hasher: Sha1::new() };
                (std::io::copy(&mut (&mut entry).take(limit), &mut sink)?, sink.hasher)
            } else {
                if let Some(parent) = out.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut file = Hashing { inner: std::fs::File::create(&out)?, hasher: Sha1::new() };
                (std::io::copy(&mut (&mut entry).take(limit), &mut file)?, file.hasher)
            };
            total += written;
            if total >= MAX_EXTRACT_BYTES {
                return Err(Error::msg("The modpack is too large to extract"));
            }
            files.insert(key, hex::encode(hasher.finalize()));
        }
    }
    Ok(files)
}

struct PackItem {
    key: String,
    rel: PathBuf,
    sha1: Option<String>,
    url: String,
    size: Option<u64>,
}

fn pack_items(index: &Index) -> Result<Vec<PackItem>> {
    index
        .files
        .iter()
        .filter(|f| f.env.as_ref().and_then(|e| e.client.as_deref()) != Some("unsupported"))
        .map(|f| {
            let rel = relative_safe(&f.path).ok_or_else(|| Error::msg(format!("invalid path in modpack: {}", f.path)))?;
            let url = f
                .downloads
                .iter()
                .find(|u| allowed_url(u).is_ok())
                .ok_or_else(|| Error::msg(format!("no allowed download link for {}", f.path)))?;
            Ok(PackItem {
                key: pack_key(&rel),
                rel,
                sha1: f.hashes.sha1.as_ref().map(|h| h.to_ascii_lowercase()),
                url: url.clone(),
                size: f.file_size,
            })
        })
        .collect()
}

fn pack_loader(index: &Index) -> Result<(String, Loader, String)> {
    let mc = index
        .dependencies
        .get("minecraft")
        .cloned()
        .ok_or_else(|| Error::msg("The modpack doesn't specify a Minecraft version"))?;
    let (loader, version) = if let Some(v) = index.dependencies.get("fabric-loader") {
        (Loader::Fabric, v.clone())
    } else if let Some(v) = index.dependencies.get("quilt-loader") {
        (Loader::Quilt, v.clone())
    } else if let Some(v) = index.dependencies.get("neoforge") {
        (Loader::NeoForge, v.clone())
    } else if let Some(v) = index.dependencies.get("forge") {
        (Loader::Forge, v.clone())
    } else {
        (Loader::Vanilla, String::new())
    };
    Ok((mc, loader, version))
}

async fn install_pack_loader(
    client: &reqwest::Client,
    loader: Loader,
    mc: &str,
    version: String,
    progress: Progress<'_>,
) -> Result<(Option<String>, Option<String>)> {
    if loader == Loader::Vanilla {
        return Ok((None, None));
    }
    let installed = loaders::install(client, loader, mc, Some(version), progress).await?;
    Ok((Some(installed.loader_version), Some(installed.id)))
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to)?;
        let _ = std::fs::remove_file(from);
    }
    Ok(())
}

pub async fn resolve_modpack(client: &reqwest::Client, slug: &str, version: Option<&str>) -> Result<(String, Option<String>)> {
    #[derive(Deserialize)]
    struct Info {
        id: String,
        project_type: String,
    }
    if !safe_id(slug) {
        return Err(Error::msg("This link isn't a Modrinth modpack"));
    }
    let resp = client.get(format!("{API}/project/{slug}")).send().await?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::msg("That modpack doesn't exist on Modrinth"));
    }
    let info: Info = resp.error_for_status()?.json().await?;
    if info.project_type != "modpack" {
        return Err(Error::msg("This link isn't a Modrinth modpack"));
    }
    let Some(wanted) = version else {
        return Ok((info.id, None));
    };
    let versions = versions_of(client, &info.id, None, &[]).await?;
    let found = versions
        .iter()
        .find(|v| v.id == wanted)
        .or_else(|| versions.iter().find(|v| v.version_number == wanted))
        .ok_or_else(|| Error::msg("That version doesn't exist"))?;
    Ok((info.id, Some(found.id.clone())))
}

pub async fn install_modpack(
    client: &reqwest::Client,
    project_id: &str,
    version_id: Option<&str>,
    mc_version: Option<&str>,
    progress: Progress<'_>,
) -> Result<Instance> {
    progress("Finding the latest version", 0, 0);
    let version = pick_version(versions_of(client, project_id, None, &[]).await?, version_id, mc_version)?;
    let file = version
        .files
        .iter()
        .find(|f| f.filename.ends_with(".mrpack"))
        .ok_or_else(|| Error::msg("The version doesn't contain a .mrpack file"))?;
    allowed_url(&file.url)?;

    let archive = paths::root().join("tmp").join(format!("{}.mrpack", plain_file_name(&file.filename)?));
    let _ = tokio::fs::remove_file(&archive).await;
    progress("Downloading the modpack", 0, 0);
    net::download(
        client,
        &Job { url: file.url.clone(), path: archive.clone(), check: Check::sha1(file.hashes.sha1.clone()), size: None },
    )
    .await?;

    let result = install_archive(client, &archive, project_images(client, project_id), progress).await;
    let _ = tokio::fs::remove_file(&archive).await;
    let mut inst = result?;
    inst.pack = Some(PackSource {
        project_id: if version.project_id.is_empty() { project_id.to_string() } else { version.project_id.clone() },
        version_id: version.id.clone(),
        version_number: version.version_number.clone(),
    });
    let _ = instance::save(&inst);
    Ok(inst)
}

pub(crate) async fn link_pack(client: &reqwest::Client, inst: &mut Instance, archive_sha1: &str) {
    let Ok(found) = lookup_versions(client, &[archive_sha1.to_ascii_lowercase()]).await else { return };
    let Some(v) = found.into_values().find(|v| v.files.iter().any(|f| f.filename.ends_with(".mrpack"))) else { return };
    inst.pack = Some(PackSource { project_id: v.project_id, version_id: v.id, version_number: v.version_number });
    let _ = instance::save(inst);
}

pub(crate) async fn install_archive(
    client: &reqwest::Client,
    archive: &Path,
    images: impl std::future::Future<Output = Option<(Option<String>, Option<String>)>>,
    progress: Progress<'_>,
) -> Result<Instance> {
    let path = archive.to_path_buf();
    let index = tokio::task::spawn_blocking(move || read_index(&path))
        .await
        .map_err(|e| Error::msg(e.to_string()))??;

    let (mc, loader, loader_version) = pack_loader(&index)?;
    progress("Installing the loader", 0, 0);
    let (installed, images) = tokio::join!(install_pack_loader(client, loader, &mc, loader_version, progress), images);
    let (loader_version, launch_version) = installed?;

    let mut inst = instance::create(&index.name, &mc, loader, loader_version, launch_version)?;
    inst.custom_performance = true;
    inst.memory_max_mb = 4096;
    inst.memory_min_mb = inst.memory_min_mb.min(inst.memory_max_mb);
    if let Some((icon, banner)) = images {
        inst.icon_url = icon;
        inst.banner_url = banner;
    }
    instance::save(&inst)?;

    match fill_instance(client, &inst, &index, archive, progress).await {
        Ok(()) => Ok(inst),
        Err(e) => {
            let _ = instance::delete(&inst.id);
            Err(e)
        }
    }
}

async fn project_images(client: &reqwest::Client, project_id: &str) -> Option<(Option<String>, Option<String>)> {
    #[derive(Deserialize)]
    struct Info {
        #[serde(default)]
        icon_url: Option<String>,
        #[serde(default)]
        gallery: Vec<Shot>,
    }
    #[derive(Deserialize)]
    struct Shot {
        url: String,
        #[serde(default)]
        featured: bool,
    }
    if !safe_id(project_id) {
        return None;
    }
    let text = net::get_text(client, &format!("{API}/project/{project_id}")).await.ok()?;
    let info: Info = serde_json::from_str(&text).ok()?;
    let trusted = |u: String| u.starts_with("https://cdn.modrinth.com/").then_some(u);
    let banner = info
        .gallery
        .iter()
        .find(|g| g.featured)
        .or(info.gallery.first())
        .map(|g| g.url.clone())
        .and_then(trusted);
    Some((info.icon_url.and_then(trusted), banner))
}


#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PackFile {
    pub path: String,
    pub file_name: String,
    pub kind: String,
    pub size: u64,
    pub optional: bool,
    pub project: Option<ProjectMeta>,
    pub version: Option<VersionMeta>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PackDetails {
    pub version: String,
    pub mc_version: Option<String>,
    pub loader: Option<String>,
    pub files: Vec<PackFile>,
    pub overrides: u32,
}

static PACK_CACHE: std::sync::Mutex<Option<HashMap<String, PackDetails>>> = std::sync::Mutex::new(None);

fn count_overrides(archive: &Path) -> u32 {
    let Ok(file) = std::fs::File::open(archive) else { return 0 };
    let Ok(mut zip) = zip::ZipArchive::new(file) else { return 0 };
    (0..zip.len())
        .filter(|&i| {
            zip.by_index(i).is_ok_and(|e| {
                !e.is_dir() && e.name().is_ok_and(|n| n.starts_with("overrides/") || n.starts_with("client-overrides/"))
            })
        })
        .count() as u32
}

pub async fn modpack_details(client: &reqwest::Client, project_id: &str, version_id: Option<&str>) -> Result<PackDetails> {
    if let Some(hit) = version_id.and_then(|id| PACK_CACHE.lock().unwrap().as_ref().and_then(|m| m.get(id).cloned())) {
        return Ok(hit);
    }
    let version = pick_version(versions_of(client, project_id, None, &[]).await?, version_id, None)?;
    if let Some(hit) = PACK_CACHE.lock().unwrap().as_ref().and_then(|m| m.get(&version.id)) {
        return Ok(hit.clone());
    }
    let file = version
        .files
        .iter()
        .find(|f| f.filename.ends_with(".mrpack"))
        .ok_or_else(|| Error::msg("The version doesn't contain a .mrpack file"))?;
    allowed_url(&file.url)?;

    let archive = paths::root().join("tmp").join(format!("peek-{}.mrpack", plain_file_name(&file.filename)?));
    let _ = tokio::fs::remove_file(&archive).await;
    net::download(
        client,
        &Job { url: file.url.clone(), path: archive.clone(), check: Check::sha1(file.hashes.sha1.clone()), size: None },
    )
    .await?;
    let path = archive.clone();
    let parsed = tokio::task::spawn_blocking(move || read_index(&path).map(|i| (i, count_overrides(&path))))
        .await
        .map_err(|e| Error::msg(e.to_string()))?;
    let _ = tokio::fs::remove_file(&archive).await;
    let (index, overrides) = parsed?;

    let hashes: Vec<String> = index.files.iter().filter_map(|f| f.hashes.sha1.clone()).collect::<HashSet<_>>().into_iter().collect();
    let versions = if hashes.is_empty() { HashMap::new() } else { lookup_versions(client, &hashes).await.unwrap_or_default() };
    let ids: Vec<&str> = versions.values().map(|v| v.project_id.as_str()).collect::<HashSet<_>>().into_iter().collect();
    let projects = fetch_projects(client, &ids).await;

    let mut files: Vec<PackFile> = index
        .files
        .iter()
        .filter(|f| f.env.as_ref().and_then(|e| e.client.as_deref()) != Some("unsupported"))
        .map(|f| {
            let ver = f.hashes.sha1.as_deref().and_then(|h| versions.get(h));
            let file_name = f.path.rsplit('/').next().unwrap_or(&f.path).to_string();
            let kind = match f.path.split('/').next().unwrap_or("") {
                "mods" => "mod",
                "resourcepacks" => "resourcepack",
                "shaderpacks" => "shader",
                _ => "other",
            };
            PackFile {
                path: f.path.clone(),
                file_name,
                kind: kind.into(),
                size: f.file_size.unwrap_or(0),
                optional: f.env.as_ref().and_then(|e| e.client.as_deref()) == Some("optional"),
                project: ver.and_then(|v| projects.get(&v.project_id)).map(meta_of),
                version: ver.map(|v| VersionMeta { id: v.id.clone(), number: v.version_number.clone() }),
            }
        })
        .collect();
    files.sort_by(|a, b| {
        let title = |f: &PackFile| f.project.as_ref().map_or_else(|| f.file_name.to_lowercase(), |p| p.title.to_lowercase());
        title(a).cmp(&title(b))
    });

    let loader = ["fabric-loader", "quilt-loader", "neoforge", "forge"]
        .iter()
        .find(|k| index.dependencies.contains_key(**k))
        .map(|k| k.trim_end_matches("-loader").to_string());
    let details = PackDetails {
        version: version.version_number.clone(),
        mc_version: index.dependencies.get("minecraft").cloned(),
        loader,
        files,
        overrides,
    };
    PACK_CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(version.id, details.clone());
    Ok(details)
}


#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PackChange {
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PackDiff {
    pub added: Vec<PackChange>,
    pub removed: Vec<PackChange>,
    pub updated: Vec<PackChange>,
    pub mc_from: Option<String>,
    pub mc_to: Option<String>,
}

fn diff_packs(old: &PackDetails, new: &PackDetails) -> PackDiff {
    let key = |f: &PackFile| f.project.as_ref().map_or_else(|| f.path.clone(), |p| p.id.clone());
    let name = |f: &PackFile| f.project.as_ref().map_or_else(|| f.file_name.clone(), |p| p.title.clone());
    let version = |f: &PackFile| f.version.as_ref().map_or_else(|| f.file_name.clone(), |v| v.number.clone());
    let before: HashMap<String, &PackFile> = old.files.iter().map(|f| (key(f), f)).collect();
    let after: HashMap<String, &PackFile> = new.files.iter().map(|f| (key(f), f)).collect();
    let mut diff = PackDiff::default();
    for (k, f) in &after {
        match before.get(k) {
            None => diff.added.push(PackChange { name: name(f), from: None, to: Some(version(f)) }),
            Some(o) if version(o) != version(f) => diff.updated.push(PackChange { name: name(f), from: Some(version(o)), to: Some(version(f)) }),
            Some(_) => {}
        }
    }
    for (k, f) in &before {
        if !after.contains_key(k) {
            diff.removed.push(PackChange { name: name(f), from: Some(version(f)), to: None });
        }
    }
    for list in [&mut diff.added, &mut diff.removed, &mut diff.updated] {
        list.sort_by_key(|c| c.name.to_lowercase());
    }
    if old.mc_version != new.mc_version {
        diff.mc_from = old.mc_version.clone();
        diff.mc_to = new.mc_version.clone();
    }
    diff
}

pub async fn pack_diff(client: &reqwest::Client, inst: &Instance, version_id: &str) -> Result<PackDiff> {
    let pack = inst.pack.as_ref().ok_or_else(|| Error::msg("This instance isn't linked to a Modrinth modpack"))?;
    let (old, new) = tokio::try_join!(
        modpack_details(client, &pack.project_id, Some(&pack.version_id)),
        modpack_details(client, &pack.project_id, Some(version_id)),
    )?;
    Ok(diff_packs(&old, &new))
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PackVersion {
    pub id: String,
    pub number: String,
    pub name: String,
    pub kind: String,
    pub mc_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub date: String,
    pub downloads: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryImage {
    pub url: String,
    pub title: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPage {
    pub body: String,
    pub gallery: Vec<GalleryImage>,
    pub versions: Vec<PackVersion>,
}

pub async fn project_page(client: &reqwest::Client, project_id: &str) -> Result<ProjectPage> {
    #[derive(Deserialize)]
    struct Info {
        #[serde(default)]
        body: String,
        #[serde(default)]
        gallery: Vec<Shot>,
    }
    #[derive(Deserialize)]
    struct Shot {
        url: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        ordering: i64,
    }
    if !safe_id(project_id) {
        return Err(Error::msg("invalid project id"));
    }
    let url = format!("{API}/project/{project_id}");
    let (info, versions) = tokio::join!(net::get_text(client, &url), versions_of(client, project_id, None, &[]));
    let info: Info = serde_json::from_str(&info?)?;
    let mut shots = info.gallery;
    shots.sort_by_key(|g| g.ordering);
    Ok(ProjectPage {
        body: info.body.chars().take(60_000).collect(),
        gallery: shots
            .into_iter()
            .filter(|g| g.url.starts_with("https://cdn.modrinth.com/"))
            .take(12)
            .map(|g| GalleryImage { url: g.url, title: g.title.filter(|t| !t.is_empty()) })
            .collect(),
        versions: versions?
            .into_iter()
            .take(60)
            .map(|v| PackVersion {
                id: v.id,
                number: v.version_number,
                name: v.name,
                kind: v.version_type,
                mc_versions: v.game_versions,
                loaders: v.loaders,
                date: v.date_published,
                downloads: v.downloads,
            })
            .collect(),
    })
}

fn pick_version(versions: Vec<Version>, version_id: Option<&str>, mc_version: Option<&str>) -> Result<Version> {
    if let Some(id) = version_id {
        return versions.into_iter().find(|v| v.id == id).ok_or_else(|| Error::msg("That version doesn't exist"));
    }
    let versions = match mc_version {
        Some(mc) if versions.iter().any(|v| v.game_versions.iter().any(|g| g == mc)) => {
            versions.into_iter().filter(|v| v.game_versions.iter().any(|g| g == mc)).collect()
        }
        _ => versions,
    };
    best(versions).ok_or_else(|| Error::msg("The modpack has no versions"))
}

async fn fill_instance(
    client: &reqwest::Client,
    inst: &Instance,
    index: &Index,
    archive: &Path,
    progress: Progress<'_>,
) -> Result<()> {
    let game_dir = paths::game_dir(&inst.id);
    let items = pack_items(index)?;
    let jobs = items
        .iter()
        .map(|i| Job { url: i.url.clone(), path: game_dir.join(&i.rel), check: Check::sha1(i.sha1.clone()), size: i.size })
        .collect();
    net::download_all(client, jobs, &|d, t| progress("Downloading mods", d, t)).await?;

    progress("Applying configuration", 0, 0);
    let (archive, dir) = (archive.to_path_buf(), game_dir);
    let overrides = tokio::task::spawn_blocking(move || apply_overrides(&archive, &dir, None))
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
    let mut files: BTreeMap<String, String> = items.into_iter().map(|i| (i.key, i.sha1.unwrap_or_default())).collect();
    files.extend(overrides);
    let _ = instance::save_pack_files(&inst.id, &files);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackUpdate {
    pub version_id: String,
    pub version_number: String,
    pub mc_version: Option<String>,
}

pub async fn pack_update(client: &reqwest::Client, inst: &Instance) -> Result<Option<PackUpdate>> {
    let Some(pack) = &inst.pack else { return Ok(None) };
    let versions = versions_of(client, &pack.project_id, None, &[]).await?;
    let installed = versions.iter().find(|v| v.id == pack.version_id).map(|v| v.date_published.clone());
    let latest = pick_version(versions, None, Some(&inst.mc_version))?;
    if latest.id == pack.version_id || installed.is_some_and(|d| latest.date_published <= d) {
        return Ok(None);
    }
    let mc_version = latest.game_versions.iter().find(|g| **g == inst.mc_version).or(latest.game_versions.first()).cloned();
    Ok(Some(PackUpdate { version_id: latest.id, version_number: latest.version_number, mc_version }))
}

pub async fn update_modpack(client: &reqwest::Client, inst: &Instance, version_id: Option<&str>, progress: Progress<'_>) -> Result<Instance> {
    let pack = inst.pack.clone().ok_or_else(|| Error::msg("This instance isn't linked to a Modrinth modpack"))?;
    progress("Finding the latest version", 0, 0);
    let version = pick_version(versions_of(client, &pack.project_id, None, &[]).await?, version_id, Some(&inst.mc_version))?;
    let file = version
        .files
        .iter()
        .find(|f| f.filename.ends_with(".mrpack"))
        .ok_or_else(|| Error::msg("The version doesn't contain a .mrpack file"))?;
    allowed_url(&file.url)?;

    let tmp = paths::root().join("tmp");
    let archive = tmp.join(format!("update-{}.mrpack", inst.id));
    let staging = tmp.join(format!("update-{}", inst.id));
    let _ = tokio::fs::remove_file(&archive).await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    progress("Downloading the modpack", 0, 0);
    net::download(
        client,
        &Job { url: file.url.clone(), path: archive.clone(), check: Check::sha1(file.hashes.sha1.clone()), size: None },
    )
    .await?;

    let result = apply_update(client, inst, &archive, &staging, progress).await;
    let _ = tokio::fs::remove_file(&archive).await;
    let _ = tokio::fs::remove_dir_all(&staging).await;
    let mut updated = result?;
    updated.pack = Some(PackSource { project_id: pack.project_id, version_id: version.id.clone(), version_number: version.version_number.clone() });
    instance::save(&updated)?;
    Ok(updated)
}

async fn apply_update(client: &reqwest::Client, inst: &Instance, archive: &Path, staging: &Path, progress: Progress<'_>) -> Result<Instance> {
    let path = archive.to_path_buf();
    let (index, overridden) = tokio::task::spawn_blocking(move || Ok::<_, Error>((read_index(&path)?, override_keys(&path)?)))
        .await
        .map_err(|e| Error::msg(e.to_string()))??;
    let (mc, loader, loader_version) = pack_loader(&index)?;
    let items = pack_items(&index)?;

    progress("Installing the loader", 0, 0);
    let (loader_version, launch_version) = install_pack_loader(client, loader, &mc, loader_version, progress).await?;

    let game_dir = paths::game_dir(&inst.id);
    let previous = instance::pack_files(&inst.id);
    let wanted: BTreeMap<String, String> = items.iter().map(|i| (i.key.clone(), i.sha1.clone().unwrap_or_default())).collect();
    let disabled = disabled_mods(client, &game_dir, &previous, &wanted).await;

    let (dir, stage) = (game_dir.clone(), staging.to_path_buf());
    let (jobs, moves) = tokio::task::spawn_blocking(move || {
        let mut jobs = vec![];
        let mut moves = vec![];
        for item in items {
            let target = if disabled.contains(&item.key) { dir.join(format!("{}.disabled", item.key)) } else { dir.join(&item.rel) };
            if item.sha1.as_deref().is_some_and(|h| same_hash(&target, h)) {
                continue;
            }
            let staged = stage.join(&item.rel);
            jobs.push(Job { url: item.url, path: staged.clone(), check: Check::sha1(item.sha1), size: item.size });
            moves.push((staged, target));
        }
        (jobs, moves)
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))?;
    net::download_all(client, jobs, &|d, t| progress("Downloading mods", d, t)).await?;

    net::check_cancelled()?;
    progress("Applying configuration", 0, 0);
    let (archive, id) = (archive.to_path_buf(), inst.id.clone());
    tokio::task::spawn_blocking(move || {
        for (key, old) in previous.iter().filter(|(k, _)| !wanted.contains_key(*k) && !overridden.contains(*k)) {
            for path in [game_dir.join(key), game_dir.join(format!("{key}.disabled"))] {
                if same_hash(&path, old) {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        for (staged, target) in &moves {
            move_file(staged, target)?;
        }
        let mut files = wanted;
        files.extend(apply_overrides(&archive, &game_dir, Some(&previous))?);
        instance::save_pack_files(&id, &files)
    })
    .await
    .map_err(|e| Error::msg(e.to_string()))??;

    let mut updated = inst.clone();
    updated.mc_version = mc;
    updated.loader = loader;
    updated.loader_version = loader_version;
    updated.launch_version = launch_version;
    Ok(updated)
}

async fn disabled_mods(client: &reqwest::Client, game_dir: &Path, previous: &BTreeMap<String, String>, wanted: &BTreeMap<String, String>) -> HashSet<String> {
    let is_off = |key: &str| key.starts_with("mods/") && !game_dir.join(key).exists() && game_dir.join(format!("{key}.disabled")).exists();
    let mut out: HashSet<String> = wanted.keys().filter(|k| is_off(k)).cloned().collect();
    let old_off: Vec<&String> = previous.iter().filter(|(k, h)| is_off(k) && !h.is_empty()).map(|(_, h)| h).collect();
    if old_off.is_empty() {
        return out;
    }
    let new_mods: Vec<(&String, &String)> = wanted.iter().filter(|(k, h)| k.starts_with("mods/") && !h.is_empty()).collect();
    let hashes: Vec<String> = old_off.iter().map(|h| h.to_string()).chain(new_mods.iter().map(|(_, h)| h.to_string())).collect::<HashSet<_>>().into_iter().collect();
    let Ok(found) = lookup_versions(client, &hashes).await else { return out };
    let off_projects: HashSet<&str> = old_off.iter().filter_map(|h| found.get(h.as_str())).map(|v| v.project_id.as_str()).collect();
    out.extend(
        new_mods
            .iter()
            .filter(|(_, h)| found.get(h.as_str()).is_some_and(|v| off_projects.contains(v.project_id.as_str())))
            .map(|(k, _)| (*k).clone()),
    );
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn tags_group_by_header_then_number() {
        let t = |name: &str, header: &str| Tag { name: name.into(), header: header.into(), icon: String::new() };
        let mut v = [t("128x", "resolutions"), t("zebra", "features"), t("16x", "resolutions"), t("adventure", "categories"), t("8x-", "resolutions")];
        v.sort_by_key(tag_order);
        let names: Vec<&str> = v.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["adventure", "zebra", "8x-", "16x", "128x"]);
    }
    use super::*;

    #[test]
    fn relative_paths_cannot_escape() {
        assert!(relative_safe("mods/a.jar").is_some());
        assert!(relative_safe("../x").is_none());
        assert!(relative_safe("/etc/passwd").is_none());
        assert!(relative_safe("a/../../b").is_none());
        assert!(relative_safe("").is_none());
    }

    #[test]
    fn only_trusted_hosts() {
        assert!(allowed_url("https://cdn.modrinth.com/data/x/a.jar").is_ok());
        assert!(allowed_url("http://cdn.modrinth.com/a.jar").is_err());
        assert!(allowed_url("https://evil.example/a.jar").is_err());
        assert!(allowed_url("https://cdn.modrinth.com.evil.example/a.jar").is_err());
    }

    #[test]
    fn toggling_a_mod_renames_the_file() {
        let id = format!("test-toggle-{}", std::process::id());
        let dir = paths::game_dir(&id).join("mods");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jar"), b"x").unwrap();

        set_mod_enabled(&id, "a.jar", false).unwrap();
        let mods = list_content(&id, Content::Mods).unwrap();
        assert_eq!((mods[0].file_name.as_str(), mods[0].enabled), ("a.jar.disabled", false));

        set_mod_enabled(&id, "a.jar.disabled", true).unwrap();
        assert_eq!(list_content(&id, Content::Mods).unwrap()[0].file_name, "a.jar");

        assert!(set_mod_enabled(&id, "../a.jar", false).is_err());
        assert!(remove_content(&id, Content::Mods, "notes.txt").is_err());
        assert!(remove_content(&id, Content::Resourcepacks, "a.jar").is_err());
        remove_content(&id, Content::Mods, "a.jar").unwrap();
        let _ = std::fs::remove_dir_all(paths::instance_dir(&id));
    }

    fn sha1_hex(data: &[u8]) -> String {
        use sha1::{Digest, Sha1};
        hex::encode(Sha1::digest(data))
    }

    #[test]
    fn pack_overrides_never_clobber_user_files() {
        use std::io::Write;
        let base = std::env::temp_dir().join(format!("piuma-overrides-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let game = base.join("game");
        let archive = base.join("pack.mrpack");
        std::fs::create_dir_all(game.join("config")).unwrap();
        std::fs::create_dir_all(game.join("saves/World")).unwrap();

        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in [
            ("overrides/config/edited.toml", "pack v2"),
            ("overrides/config/untouched.toml", "pack v2"),
            ("overrides/config/new.toml", "pack v2"),
            ("overrides/saves/World/level.dat", "pack world"),
            ("overrides/saves/Fresh/level.dat", "pack world"),
            ("client-overrides/config/client.toml", "client v2"),
            ("overrides/config/client.toml", "common v2"),
        ] {
            zip.start_file(name, opts).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.finish().unwrap();

        std::fs::write(game.join("config/edited.toml"), "mine").unwrap();
        std::fs::write(game.join("config/untouched.toml"), "pack v1").unwrap();
        std::fs::write(game.join("config/client.toml"), "client v1").unwrap();
        std::fs::write(game.join("saves/World/level.dat"), "my progress").unwrap();
        let previous: BTreeMap<String, String> = [
            ("config/edited.toml", "pack v1"),
            ("config/untouched.toml", "pack v1"),
            ("config/client.toml", "client v1"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), sha1_hex(v.as_bytes())))
        .collect();

        let files = apply_overrides(&archive, &game, Some(&previous)).unwrap();
        let read = |p: &str| std::fs::read_to_string(game.join(p)).unwrap();
        assert_eq!(read("config/edited.toml"), "mine");
        assert_eq!(read("config/untouched.toml"), "pack v2");
        assert_eq!(read("config/new.toml"), "pack v2");
        assert_eq!(read("config/client.toml"), "client v2");
        assert_eq!(read("saves/World/level.dat"), "my progress");
        assert_eq!(read("saves/Fresh/level.dat"), "pack world");
        assert_eq!(files["config/edited.toml"], sha1_hex(b"pack v2"));
        assert_eq!(files["config/client.toml"], sha1_hex(b"client v2"));
        assert!(override_keys(&archive).unwrap().contains("config/new.toml"));

        let fresh = base.join("fresh");
        apply_overrides(&archive, &fresh, None).unwrap();
        assert_eq!(std::fs::read_to_string(fresh.join("config/client.toml")).unwrap(), "client v2");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    #[ignore]
    async fn pack_diff_e2e() {
        let client = net::client();
        let versions = versions_of(&client, "1KVo5zza", None, &[]).await.unwrap();
        let latest = best(versions.clone()).unwrap();
        let mc = latest.game_versions[0].clone();
        let older: Vec<&Version> = versions.iter().filter(|v| v.id != latest.id && v.version_type == "release" && v.game_versions.contains(&mc)).collect();
        let old = older[older.len().min(3) - 1];
        let inst = Instance {
            pack: Some(PackSource { project_id: "1KVo5zza".into(), version_id: old.id.clone(), version_number: old.version_number.clone() }),
            ..instance::tests_instance("diff-e2e")
        };
        let d = pack_diff(&client, &inst, &latest.id).await.unwrap();
        eprintln!("{} -> {}: +{} -{} ~{}", old.version_number, latest.version_number, d.added.len(), d.removed.len(), d.updated.len());
        for c in d.added.iter().chain(&d.removed).chain(&d.updated).take(12) {
            eprintln!("  {} {:?} -> {:?}", c.name, c.from, c.to);
        }
        assert!(!(d.added.is_empty() && d.removed.is_empty() && d.updated.is_empty()));
    }

    #[tokio::test]
    #[ignore]
    async fn cancelled_install_leaves_nothing_behind() {
        let client = net::client();
        let before: HashSet<String> = instance::list().into_iter().map(|i| i.id).collect();
        let progress = |stage: &str, done: u32, _total: u32| {
            if stage == "Downloading mods" && done >= 5 {
                net::cancel("test");
            }
        };
        let result = net::cancellable("test", install_modpack(&client, "1KVo5zza", None, None, &progress)).await;
        assert_eq!(result.unwrap_err().to_string(), net::CANCELLED);
        let after: HashSet<String> = instance::list().into_iter().map(|i| i.id).collect();
        assert_eq!(before, after);
        let leftovers: Vec<_> = std::fs::read_dir(paths::instances())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !before.contains(n))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let parts: Vec<_> = std::fs::read_dir(paths::root().join("tmp"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
            .collect();
        assert!(parts.is_empty());
    }

    #[tokio::test]
    #[ignore]
    async fn modpack_update_e2e() {
        let client = net::client();
        let project = "1KVo5zza";
        let versions = versions_of(&client, project, None, &[]).await.unwrap();
        let latest = best(versions.clone()).unwrap();
        let mc = latest.game_versions[0].clone();
        let older: Vec<&Version> = versions.iter().filter(|v| v.id != latest.id && v.version_type == "release" && v.game_versions.contains(&mc)).collect();
        let old = older[older.len().min(3) - 1];
        eprintln!("installo {} (mc {mc}), poi aggiorno a {}", old.version_number, latest.version_number);

        let progress = |s: &str, d: u32, t: u32| {
            if t == 0 || d == t {
                eprintln!("{s} {d}/{t}");
            }
        };
        let inst = install_modpack(&client, project, Some(&old.id), None, &progress).await.unwrap();
        assert_eq!(inst.pack.as_ref().unwrap().version_id, old.id);
        let game = paths::game_dir(&inst.id);
        let before = instance::pack_files(&inst.id);
        assert!(!before.is_empty());

        let config = before.keys().find(|k| k.starts_with("config/") && game.join(k).is_file()).cloned();
        if let Some(c) = &config {
            std::fs::write(game.join(c), "user edit").unwrap();
        }
        let disabled = before.keys().find(|k| k.starts_with("mods/") && k.contains("sodium")).cloned().or_else(|| before.keys().find(|k| k.starts_with("mods/")).cloned()).unwrap();
        let disabled_name = disabled.trim_start_matches("mods/").to_string();
        set_mod_enabled(&inst.id, &disabled_name, false).unwrap();
        std::fs::write(game.join("mods/my-own-mod.jar"), b"mine").unwrap();
        std::fs::create_dir_all(game.join("saves/My World")).unwrap();
        std::fs::write(game.join("saves/My World/level.dat"), b"progress").unwrap();

        let found = pack_update(&client, &inst).await.unwrap().expect("aggiornamento atteso");
        assert_eq!(found.version_id, latest.id);

        let updated = update_modpack(&client, &inst, None, &progress).await.unwrap();
        assert_eq!(updated.pack.as_ref().unwrap().version_id, latest.id);
        assert_eq!(instance::get(&inst.id).unwrap().pack, updated.pack);
        assert!(pack_update(&client, &updated).await.unwrap().is_none());

        let after = instance::pack_files(&inst.id);
        assert_eq!(std::fs::read(game.join("mods/my-own-mod.jar")).unwrap(), b"mine");
        assert_eq!(std::fs::read(game.join("saves/My World/level.dat")).unwrap(), b"progress");
        if let Some(c) = &config {
            assert_eq!(std::fs::read_to_string(game.join(c)).unwrap(), "user edit");
        }
        let mods = list_content(&inst.id, Content::Mods).unwrap();
        let off: Vec<&str> = mods.iter().filter(|m| !m.enabled).map(|m| m.file_name.as_str()).collect();
        eprintln!("mod disattivate dopo l'aggiornamento: {off:?}");
        assert!(!off.is_empty(), "la mod disattivata è tornata attiva");
        for key in after.keys().filter(|k| k.starts_with("mods/")) {
            assert!(game.join(key).exists() || game.join(format!("{key}.disabled")).exists(), "manca {key}");
        }
        for key in before.keys().filter(|k| k.starts_with("mods/") && !after.contains_key(*k)) {
            assert!(!game.join(key).exists() && !game.join(format!("{key}.disabled")).exists(), "vecchia mod rimasta: {key}");
        }
        let jars = mods.iter().filter(|m| m.file_name != "my-own-mod.jar").count();
        assert_eq!(jars, after.keys().filter(|k| k.starts_with("mods/")).count());
        eprintln!("{} mod prima, {} dopo", before.keys().filter(|k| k.starts_with("mods/")).count(), jars);
        let _ = instance::delete(&inst.id);
    }

    #[test]
    fn pack_diff_groups_changes_by_project() {
        let file = |path: &str, project: Option<(&str, &str)>, version: Option<&str>| PackFile {
            path: path.into(),
            file_name: path.rsplit('/').next().unwrap().into(),
            kind: "mod".into(),
            size: 0,
            optional: false,
            project: project.map(|(id, title)| ProjectMeta { id: id.into(), slug: id.into(), title: title.into(), description: String::new(), icon_url: None }),
            version: version.map(|n| VersionMeta { id: format!("v-{n}"), number: n.into() }),
        };
        let old = PackDetails {
            version: "1".into(),
            mc_version: Some("1.21.1".into()),
            loader: Some("fabric".into()),
            files: vec![
                file("mods/sodium-0.5.jar", Some(("AANobbMI", "Sodium")), Some("0.5")),
                file("mods/iris-1.7.jar", Some(("YL57xq9U", "Iris")), Some("1.7")),
                file("mods/old.jar", Some(("oldold00", "Old Mod")), Some("1.0")),
                file("mods/custom.jar", None, None),
            ],
            overrides: 0,
        };
        let new = PackDetails {
            version: "2".into(),
            mc_version: Some("1.21.4".into()),
            loader: Some("fabric".into()),
            files: vec![
                file("mods/sodium-0.6.jar", Some(("AANobbMI", "Sodium")), Some("0.6")),
                file("mods/iris-1.7.jar", Some(("YL57xq9U", "Iris")), Some("1.7")),
                file("mods/zoomify.jar", Some(("w7ThoJFB", "Zoomify")), Some("2.0")),
                file("mods/custom.jar", None, None),
            ],
            overrides: 0,
        };
        let d = diff_packs(&old, &new);
        assert_eq!(d.updated, [PackChange { name: "Sodium".into(), from: Some("0.5".into()), to: Some("0.6".into()) }]);
        assert_eq!(d.added, [PackChange { name: "Zoomify".into(), from: None, to: Some("2.0".into()) }]);
        assert_eq!(d.removed, [PackChange { name: "Old Mod".into(), from: Some("1.0".into()), to: None }]);
        assert_eq!((d.mc_from.as_deref(), d.mc_to.as_deref()), (Some("1.21.1"), Some("1.21.4")));
        let same = diff_packs(&old, &old);
        assert!(same.added.is_empty() && same.removed.is_empty() && same.updated.is_empty() && same.mc_to.is_none());
    }

    #[test]
    fn file_names_are_plain() {
        assert!(plain_file_name("sodium-0.6.jar").is_ok());
        assert!(plain_file_name("../a.jar").is_err());
        assert!(plain_file_name("a/b.jar").is_err());
        assert!(plain_file_name(".hidden").is_err());
    }

    #[tokio::test]
    #[ignore]
    async fn modrinth_e2e() {
        let client = net::client();
        let found = search(&client, Search { query: "fabulously optimized", project_type: "modpack", mc_version: None, loaders: &[], categories: &[], sort: "relevance", offset: 0 })
            .await
            .unwrap();
        assert!(found.total > 0);
        let pack = found.hits.iter().find(|h| h.slug == "fabulously-optimized").expect("modpack atteso");
        eprintln!("trovato: {} ({} download)", pack.title, pack.downloads);

        let progress = |s: &str, d: u32, t: u32| {
            if t == 0 || d == t || d.is_multiple_of(20) {
                eprintln!("{s} {d}/{t}");
            }
        };
        let mut inst = install_modpack(&client, &pack.project_id, None, None, &progress).await.unwrap();
        eprintln!("instance: {} mc={} {:?} {:?}", inst.id, inst.mc_version, inst.loader, inst.loader_version);
        let mods = list_content(&inst.id, Content::Mods).unwrap();
        eprintln!("{} mod installate, es. {:?}", mods.len(), mods.iter().take(3).map(|m| &m.file_name).collect::<Vec<_>>());
        assert!(!mods.is_empty());

        let added = install_content(&client, &inst, "mOgUt4GM", Content::Mods, None, &progress).await.unwrap();
        eprintln!("aggiunte: {added:?}");
        assert!(added.iter().any(|n| n.to_lowercase().contains("modmenu")));

        inst.custom_performance = true;
        inst.flag_profile = crate::flags::FlagProfile::Low;
        inst.memory_max_mb = 3072;
        let log = crate::launch::tests::run_and_capture(&client, &inst, 60).await;
        for l in log.iter().filter(|l| l.contains("Loading") || l.contains("Setting user") || l.contains("ERROR")).take(20) {
            eprintln!("[mc] {}", l.chars().take(220).collect::<String>());
        }
        let _ = instance::delete(&inst.id);
        assert!(log.iter().any(|l| l.contains("Loading Minecraft")), "il loader non è partito");
    }

    #[tokio::test]
    #[ignore]
    async fn resolve_modpack_e2e() {
        let client = net::client();
        let (id, v) = resolve_modpack(&client, "fabulously-optimized", None).await.unwrap();
        assert_eq!(id, "1KVo5zza");
        assert!(v.is_none());
        assert!(resolve_modpack(&client, "sodium", None).await.is_err());
        assert!(resolve_modpack(&client, "this-does-not-exist-zzz", None).await.is_err());
    }

    #[tokio::test]
    #[ignore]
    async fn modpack_details_e2e() {
        let d = modpack_details(&net::client(), "1KVo5zza", None).await.unwrap();
        println!("{} mc={:?} loader={:?} files={} overrides={}", d.version, d.mc_version, d.loader, d.files.len(), d.overrides);
        for f in d.files.iter().take(8) {
            println!("{} | {:?} | {}", f.kind, f.project.as_ref().map(|p| &p.title), f.file_name);
        }
        assert!(!d.files.is_empty());
        assert!(d.files.iter().any(|f| f.project.is_some()), "no recognized files");
    }

    #[tokio::test]
    #[ignore]
    async fn content_details_e2e() {
        let client = net::client();
        let id = format!("test-details-{}", std::process::id());
        let inst = Instance {
            id: id.clone(),
            name: "t".into(),
            mc_version: "1.21.1".into(),
            loader: Loader::Fabric,
            loader_version: None,
            launch_version: None,
            custom_performance: true,
            memory_max_mb: 1024,
            memory_min_mb: 256,
            memory_cap_mb: None,
            flag_profile: crate::flags::FlagProfile::Low,
            java_path: None,
            extra_jvm_args: String::new(),
            icon_url: None,
            banner_url: None,
            pack: None,
            launch: Default::default(),
        };
        let mut versions = versions_of(&client, "AANobbMI", Some("1.21.1"), &["fabric"]).await.unwrap();
        let old = versions.pop().expect("Sodium versions");
        let file = primary(&old).unwrap();
        let dir = paths::game_dir(&id).join("mods");
        std::fs::create_dir_all(&dir).unwrap();
        net::download(&client, &Job { url: file.url.clone(), path: dir.join(&file.filename), check: Check::sha1(file.hashes.sha1.clone()), size: file.size })
            .await
            .unwrap();
        std::fs::write(dir.join("handmade.jar"), b"not from modrinth").unwrap();

        let entries = content_details(&client, &inst, Content::Mods).await.unwrap();
        for e in &entries {
            eprintln!("{} -> {:?} {:?} update={:?}", e.file_name, e.project.as_ref().map(|p| &p.title), e.version.as_ref().map(|v| &v.number), e.update.as_ref().map(|v| &v.number));
        }
        let sodium = entries.iter().find(|e| e.file_name == file.filename).unwrap();
        assert_eq!(sodium.project.as_ref().unwrap().title, "Sodium");
        assert!(sodium.update.is_some(), "una versione vecchia dovrebbe avere un aggiornamento");
        assert!(entries.iter().find(|e| e.file_name == "handmade.jar").unwrap().project.is_none());

        let new_name = update_content(&client, &inst, Content::Mods, &file.filename).await.unwrap();
        eprintln!("aggiornato: {} -> {new_name}", file.filename);
        assert!(dir.join(&new_name).is_file() && !dir.join(&file.filename).exists());
        let after = content_details(&client, &inst, Content::Mods).await.unwrap();
        assert!(after.iter().find(|e| e.file_name == new_name).unwrap().update.is_none());
        let _ = std::fs::remove_dir_all(paths::instance_dir(&id));
    }

    fn api_version(id: &str, project: &str) -> ApiVersion {
        serde_json::from_value(serde_json::json!({ "id": id, "project_id": project, "version_number": "1.0" })).unwrap()
    }

    #[test]
    fn installed_projects_dedupe_and_flag_updates() {
        let hashes = vec![("a.jar".to_string(), "h1".to_string()), ("a-old.jar".to_string(), "h2".to_string()), ("manual.jar".to_string(), "h3".to_string()), ("b.jar".to_string(), "h4".to_string())];
        let versions = HashMap::from([
            ("h1".to_string(), api_version("v1", "P1")),
            ("h2".to_string(), api_version("v0", "P1")),
            ("h4".to_string(), api_version("w1", "P2")),
        ]);
        let updates = HashMap::from([("h1".to_string(), api_version("v2", "P1")), ("h4".to_string(), api_version("w1", "P2"))]);
        let out = pick_installed(hashes, &versions, &updates);
        assert_eq!(out.len(), 2);
        assert_eq!((out[0].project_id.as_str(), out[0].file_name.as_str(), out[0].update), ("P1", "a.jar", true));
        assert_eq!((out[1].project_id.as_str(), out[1].update), ("P2", false));
    }

    fn version(mc: &[&str], loaders: &[&str]) -> Version {
        serde_json::from_value(serde_json::json!({ "version_type": "release", "game_versions": mc, "loaders": loaders })).unwrap()
    }

    #[test]
    fn pinned_versions_must_match_game_and_loader() {
        let v = version(&["1.21.1", "1.21"], &["fabric"]);
        assert!(version_fits(&v, "1.21.1", &["fabric"], Content::Mods));
        assert!(version_fits(&v, "1.21.1", &["quilt", "fabric"], Content::Mods));
        assert!(!version_fits(&v, "1.20.1", &["fabric"], Content::Mods));
        assert!(!version_fits(&v, "1.21.1", &["forge"], Content::Mods));
        assert!(version_fits(&version(&["1.21.1"], &["minecraft"]), "1.21.1", &[], Content::Resourcepacks));
    }
}
