use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::paths;

const HELPER: &[u8] = include_bytes!("../proxy/PiumaProxy.class");
const HELPER_ENTRY: &str = "io/netty/bootstrap/PiumaProxy.class";
const BOOTSTRAP_ENTRY: &str = "io/netty/bootstrap/Bootstrap.class";
const HELPER_CLASS: &str = "io/netty/bootstrap/PiumaProxy";
const HOOK_NAME: &str = "attach";
const INIT_NAME: &str = "init";
const INIT_DESC: &str = "(Lio/netty/channel/Channel;)V";
const SHIFT: u32 = 4;

pub const MISSING: &str = "This version's network library wasn't found, so the game can't go through your proxy";

fn bad(what: &str) -> Error {
    Error::msg(format!("Couldn't prepare the proxy for this version: {what}"))
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn u1(&mut self) -> Result<u8> {
        let v = *self.b.get(self.at).ok_or_else(|| bad("truncated class"))?;
        self.at += 1;
        Ok(v)
    }
    fn u2(&mut self) -> Result<u16> {
        Ok(u16::from(self.u1()?) << 8 | u16::from(self.u1()?))
    }
    fn u4(&mut self) -> Result<u32> {
        Ok(u32::from(self.u2()?) << 16 | u32::from(self.u2()?))
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.b.len()).ok_or_else(|| bad("truncated class"))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
}

fn put2(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn put4(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn utf8_entry(out: &mut Vec<u8>, s: &str) {
    out.push(1);
    put2(out, s.len() as u16);
    out.extend_from_slice(s.as_bytes());
}

fn shift_vti(r: &mut Reader, out: &mut Vec<u8>) -> Result<()> {
    let tag = r.u1()?;
    out.push(tag);
    match tag {
        7 => put2(out, r.u2()?),
        8 => put2(out, r.u2()? + SHIFT as u16),
        0..=6 => {}
        _ => return Err(bad("unknown stack map entry")),
    }
    Ok(())
}

fn shift_stack_map(body: &[u8]) -> Result<Vec<u8>> {
    let mut r = Reader { b: body, at: 0 };
    let mut out = Vec::with_capacity(body.len() + 8);
    let count = r.u2()?;
    put2(&mut out, count);
    for i in 0..count {
        let first = i == 0;
        let add = if first { SHIFT as u16 } else { 0 };
        let tag = r.u1()?;
        match tag {
            0..=63 => {
                let delta = u16::from(tag) + add;
                if delta <= 63 {
                    out.push(delta as u8);
                } else {
                    out.push(251);
                    put2(&mut out, delta);
                }
            }
            64..=127 => {
                let delta = u16::from(tag - 64) + add;
                if delta <= 63 {
                    out.push(64 + delta as u8);
                } else {
                    out.push(247);
                    put2(&mut out, delta);
                }
                shift_vti(&mut r, &mut out)?;
            }
            247 => {
                out.push(tag);
                put2(&mut out, r.u2()? + add);
                shift_vti(&mut r, &mut out)?;
            }
            248..=251 => {
                out.push(tag);
                put2(&mut out, r.u2()? + add);
            }
            252..=254 => {
                out.push(tag);
                put2(&mut out, r.u2()? + add);
                for _ in 0..(tag - 251) {
                    shift_vti(&mut r, &mut out)?;
                }
            }
            255 => {
                out.push(tag);
                put2(&mut out, r.u2()? + add);
                let locals = r.u2()?;
                put2(&mut out, locals);
                for _ in 0..locals {
                    shift_vti(&mut r, &mut out)?;
                }
                let stack = r.u2()?;
                put2(&mut out, stack);
                for _ in 0..stack {
                    shift_vti(&mut r, &mut out)?;
                }
            }
            _ => return Err(bad("unknown stack map frame")),
        }
    }
    Ok(out)
}

fn shift_table(body: &[u8], entry: usize) -> Result<Vec<u8>> {
    let mut r = Reader { b: body, at: 0 };
    let mut out = Vec::with_capacity(body.len());
    let count = r.u2()?;
    put2(&mut out, count);
    for _ in 0..count {
        put2(&mut out, r.u2()? + SHIFT as u16);
        out.extend_from_slice(r.take(entry - 2)?);
    }
    Ok(out)
}

fn patch_code(code: &[u8], pool: &[Option<String>], hook: u16) -> Result<Vec<u8>> {
    let mut r = Reader { b: code, at: 0 };
    let mut out = Vec::with_capacity(code.len() + 16);
    let max_stack = r.u2()?;
    put2(&mut out, max_stack.max(1));
    put2(&mut out, r.u2()?);
    let len = r.u4()?;
    put4(&mut out, len + SHIFT);
    out.push(0x2b);
    out.push(0xb8);
    put2(&mut out, hook);
    out.extend_from_slice(r.take(len as usize)?);
    let handlers = r.u2()?;
    put2(&mut out, handlers);
    for _ in 0..handlers {
        for _ in 0..3 {
            put2(&mut out, r.u2()? + SHIFT as u16);
        }
        put2(&mut out, r.u2()?);
    }
    let attrs = r.u2()?;
    put2(&mut out, attrs);
    for _ in 0..attrs {
        let name_idx = r.u2()?;
        let body_len = r.u4()? as usize;
        let body = r.take(body_len)?;
        let name = pool.get(name_idx as usize).and_then(|n| n.as_deref()).unwrap_or("");
        let body = match name {
            "StackMapTable" => shift_stack_map(body)?,
            "LineNumberTable" => shift_table(body, 4)?,
            "LocalVariableTable" | "LocalVariableTypeTable" => shift_table(body, 10)?,
            "RuntimeVisibleTypeAnnotations" | "RuntimeInvisibleTypeAnnotations" => return Err(bad("unsupported code annotations")),
            _ => body.to_vec(),
        };
        put2(&mut out, name_idx);
        put4(&mut out, body.len() as u32);
        out.extend_from_slice(&body);
    }
    Ok(out)
}

fn skip_members(r: &mut Reader, out: &mut Vec<u8>) -> Result<()> {
    let count = r.u2()?;
    put2(out, count);
    for _ in 0..count {
        out.extend_from_slice(r.take(6)?);
        let attrs = r.u2()?;
        put2(out, attrs);
        for _ in 0..attrs {
            out.extend_from_slice(r.take(2)?);
            let len = r.u4()?;
            put4(out, len);
            out.extend_from_slice(r.take(len as usize)?);
        }
    }
    Ok(())
}

pub fn inject(class: &[u8]) -> Result<Vec<u8>> {
    let mut r = Reader { b: class, at: 0 };
    if r.u4()? != 0xCAFE_BABE {
        return Err(bad("not a class file"));
    }
    r.take(4)?;
    let count = r.u2()?;
    let mut pool: Vec<Option<String>> = vec![None; count as usize];
    let pool_start = r.at;
    let mut i = 1;
    while i < count {
        let tag = r.u1()?;
        match tag {
            1 => {
                let len = r.u2()? as usize;
                pool[i as usize] = Some(String::from_utf8_lossy(r.take(len)?).into_owned());
            }
            3 | 4 | 9 | 10 | 11 | 12 | 17 | 18 => {
                r.take(4)?;
            }
            5 | 6 => {
                r.take(8)?;
                i += 1;
            }
            7 | 8 | 16 | 19 | 20 => {
                r.take(2)?;
            }
            15 => {
                r.take(3)?;
            }
            _ => return Err(bad("unknown constant")),
        }
        i += 1;
    }
    let pool_end = r.at;
    let base = count;
    let hook = base + 5;
    let mut out = Vec::with_capacity(class.len() + 256);
    out.extend_from_slice(&class[..8]);
    put2(&mut out, count + 6);
    out.extend_from_slice(&class[pool_start..pool_end]);
    utf8_entry(&mut out, HELPER_CLASS);
    out.push(7);
    put2(&mut out, base);
    utf8_entry(&mut out, HOOK_NAME);
    utf8_entry(&mut out, INIT_DESC);
    out.push(12);
    put2(&mut out, base + 2);
    put2(&mut out, base + 3);
    out.push(10);
    put2(&mut out, base + 1);
    put2(&mut out, base + 4);

    out.extend_from_slice(r.take(6)?);
    let interfaces = r.u2()?;
    put2(&mut out, interfaces);
    out.extend_from_slice(r.take(interfaces as usize * 2)?);
    skip_members(&mut r, &mut out)?;

    let methods = r.u2()?;
    put2(&mut out, methods);
    let mut patched = false;
    for _ in 0..methods {
        let head = r.take(6)?;
        let name = pool.get(u16::from_be_bytes([head[2], head[3]]) as usize).and_then(|n| n.as_deref());
        let desc = pool.get(u16::from_be_bytes([head[4], head[5]]) as usize).and_then(|n| n.as_deref());
        let target = name == Some(INIT_NAME) && desc == Some(INIT_DESC) && u16::from_be_bytes([head[0], head[1]]) & 0x0008 == 0;
        out.extend_from_slice(head);
        let attrs = r.u2()?;
        put2(&mut out, attrs);
        for _ in 0..attrs {
            let name_idx = r.u2()?;
            let body_len = r.u4()? as usize;
            let body = r.take(body_len)?;
            let is_code = pool.get(name_idx as usize).and_then(|n| n.as_deref()) == Some("Code");
            let body = if target && is_code {
                patched = true;
                patch_code(body, &pool, hook)?
            } else {
                body.to_vec()
            };
            put2(&mut out, name_idx);
            put4(&mut out, body.len() as u32);
            out.extend_from_slice(&body);
        }
    }
    if !patched {
        return Err(bad("Bootstrap.init wasn't found"));
    }
    out.extend_from_slice(&class[r.at..]);
    Ok(out)
}

fn has_bootstrap(jar: &Path) -> bool {
    let name = jar.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !name.contains("netty") {
        return false;
    }
    std::fs::File::open(jar).ok().and_then(|f| zip::ZipArchive::new(f).ok()).is_some_and(|z| z.index_for_name(BOOTSTRAP_ENTRY).is_some())
}

fn signature_file(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("META-INF/") && [".SF", ".RSA", ".DSA", ".EC"].iter().any(|e| upper.ends_with(e))
}

fn build_patched(original: &Path, dest: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(original).map_err(Error::at(original))?).map_err(|e| bad(&e.to_string()))?;
    let mut bootstrap = Vec::new();
    archive.by_name(BOOTSTRAP_ENTRY).map_err(|e| bad(&e.to_string()))?.read_to_end(&mut bootstrap)?;
    let patched = inject(&bootstrap)?;
    let parent = dest.parent().ok_or_else(|| bad("no folder"))?;
    std::fs::create_dir_all(parent).map_err(Error::at(parent))?;
    let tmp = dest.with_extension("jar.part");
    {
        let file = std::fs::File::create(&tmp).map_err(Error::at(&tmp))?;
        let mut writer = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for i in 0..archive.len() {
            let entry = archive.by_index_raw(i).map_err(|e| bad(&e.to_string()))?;
            let name = entry.name().map(|n| n.to_string()).map_err(|e| bad(&e.to_string()))?;
            if name == BOOTSTRAP_ENTRY || name == HELPER_ENTRY || signature_file(&name) {
                continue;
            }
            writer.raw_copy_file(entry).map_err(|e| bad(&e.to_string()))?;
        }
        writer.start_file(BOOTSTRAP_ENTRY, opts).map_err(|e| bad(&e.to_string()))?;
        writer.write_all(&patched)?;
        writer.start_file(HELPER_ENTRY, opts).map_err(|e| bad(&e.to_string()))?;
        writer.write_all(HELPER)?;
        writer.finish().map_err(|e| bad(&e.to_string()))?;
    }
    std::fs::rename(&tmp, dest).map_err(Error::at(dest))?;
    Ok(())
}

fn patched_path(original: &Path) -> Result<PathBuf> {
    let bytes = std::fs::read(original).map_err(Error::at(original))?;
    let mut h = Sha256::new();
    h.update(&bytes);
    h.update(HELPER);
    h.update(b"v1");
    let key = hex::encode(&h.finalize()[..8]);
    let name = original.file_name().ok_or_else(|| bad("no file name"))?;
    Ok(paths::root().join("proxy-netty").join(key).join(name))
}

pub fn patch_classpath(classpath: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut out = classpath.to_vec();
    let mut found = false;
    for entry in out.iter_mut() {
        if !has_bootstrap(entry) {
            continue;
        }
        let dest = patched_path(entry)?;
        if !dest.is_file() {
            build_patched(entry, &dest)?;
        }
        *entry = dest;
        found = true;
    }
    if found { Ok(out) } else { Err(Error::msg(MISSING)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn libraries() -> PathBuf {
        dirs::data_dir().unwrap().join("PiumaLauncher").join("libraries").join("io").join("netty")
    }

    fn bootstrap_from(jar: &Path) -> Vec<u8> {
        let mut z = zip::ZipArchive::new(std::fs::File::open(jar).unwrap()).unwrap();
        let mut out = Vec::new();
        z.by_name(BOOTSTRAP_ENTRY).unwrap().read_to_end(&mut out).unwrap();
        out
    }

    #[test]
    fn shifts_the_first_stack_map_frame() {
        let body = [0, 2, 62, 10];
        let out = shift_stack_map(&body).unwrap();
        assert_eq!(out, vec![0, 2, 251, 0, 66, 10]);
        let body = [0, 1, 70, 7, 0, 9];
        assert_eq!(shift_stack_map(&body).unwrap(), vec![0, 1, 74, 7, 0, 9]);
        let body = [0, 1, 255, 0, 3, 0, 1, 8, 0, 5, 0, 0];
        assert_eq!(shift_stack_map(&body).unwrap(), vec![0, 1, 255, 0, 7, 0, 1, 8, 0, 9, 0, 0]);
    }

    #[test]
    #[ignore]
    fn patches_every_local_netty() {
        let mut seen = 0;
        for jar in walk(&libraries()) {
            if jar.extension().is_some_and(|e| e == "jar") && has_bootstrap(&jar) {
                let patched = inject(&bootstrap_from(&jar)).unwrap();
                assert!(patched.len() > 100);
                seen += 1;
            }
        }
        assert!(seen > 0);
    }

    #[test]
    #[ignore]
    fn writes_patched_jars_for_java_tests() {
        let out = PathBuf::from(std::env::var("PIUMA_PATCH_OUT").unwrap());
        std::fs::create_dir_all(&out).unwrap();
        for jar in walk(&libraries()) {
            if jar.extension().is_some_and(|e| e == "jar") && has_bootstrap(&jar) {
                build_patched(&jar, &out.join(jar.file_name().unwrap())).unwrap();
            }
        }
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = vec![];
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    out.extend(walk(&p));
                } else {
                    out.push(p);
                }
            }
        }
        out
    }
}
