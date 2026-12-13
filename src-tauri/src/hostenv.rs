use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub trait HostEnv {
    fn host_env(&mut self) -> &mut Self;
}

impl HostEnv for std::process::Command {
    fn host_env(&mut self) -> &mut Self {
        for (key, value) in overrides() {
            match value {
                Some(v) => self.env(key, v),
                None => self.env_remove(key),
            };
        }
        self
    }
}

impl HostEnv for tokio::process::Command {
    fn host_env(&mut self) -> &mut Self {
        for (key, value) in overrides() {
            match value {
                Some(v) => self.env(key, v),
                None => self.env_remove(key),
            };
        }
        self
    }
}

fn overrides() -> Vec<(OsString, Option<String>)> {
    let Some(appdir) = std::env::var_os("APPDIR").filter(|_| cfg!(target_os = "linux")).map(PathBuf::from) else {
        return vec![];
    };
    let mut out: Vec<(OsString, Option<String>)> = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"].into_iter().map(|k| (k.into(), None)).collect();
    for (key, value) in std::env::vars_os() {
        let Some(value) = value.to_str() else { continue };
        match outside_appimage(value, &appdir) {
            Some(kept) if kept == value => {}
            kept => out.push((key, kept)),
        }
    }
    out
}

fn outside_appimage(value: &str, appdir: &Path) -> Option<String> {
    let inside = |p: &str| Path::new(p).starts_with(appdir) || p.contains("/.mount_");
    if !value.split(':').any(inside) {
        return Some(value.to_string());
    }
    let kept: Vec<&str> = value.split(':').filter(|p| !p.is_empty() && !inside(p)).collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_paths_are_dropped_for_host_programs() {
        let appdir = Path::new("/tmp/.mount_PiumaLabc");
        assert_eq!(
            outside_appimage("/tmp/.mount_PiumaLabc/usr/bin/:/usr/local/bin:/usr/bin", appdir).as_deref(),
            Some("/usr/local/bin:/usr/bin")
        );
        assert_eq!(
            outside_appimage("/tmp/.mount_PiumaLabc/usr/share/:/usr/share:/tmp/.mount_PiumaLold/usr/share", appdir).as_deref(),
            Some("/usr/share")
        );
        assert_eq!(outside_appimage("/tmp/.mount_PiumaLabc/usr/lib/:/tmp/.mount_PiumaLabc/usr/lib/x86_64-linux-gnu/", appdir), None);
        assert_eq!(outside_appimage("/tmp/.mount_PiumaLabc//usr/lib/gtk-3.0", appdir), None);
        assert_eq!(outside_appimage("wayland", appdir).as_deref(), Some("wayland"));
    }
}
