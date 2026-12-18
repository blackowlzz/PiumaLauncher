use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use std::io::Write;

use base64::Engine;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::error::{Error, Result};
use crate::{diag, paths};

pub const UNREACHABLE: &str = "Couldn't reach your proxy. Check the address and port";
pub const NEEDS_LOGIN: &str = "Your proxy asks for a username and password";
pub const BAD_LOGIN: &str = "Your proxy refused the username or password";
pub const REFUSED: &str = "Your proxy refused the connection";
pub const WRONG_TYPE: &str = "Your proxy answered in an unexpected way. Check the proxy type";
pub const SLOW: &str = "Your proxy didn't answer in time";
pub const NO_IPV6: &str = "SOCKS4 proxies can't reach IPv6 addresses";
pub const INVALID: &str = "Enter the proxy address and port";
pub const NOT_REACHED: &str = "The game wasn't started because your proxy can't be reached, so your IP stays hidden. Check the proxy in Settings > Security, or turn it off to play without it";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
const RELAY_USER: &str = "piuma";
const RELAY_SETUP_TIMEOUT: Duration = Duration::from_secs(45);

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Socks5,
    Socks4,
    Http,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxyConfig {
    pub enabled: bool,
    pub kind: Kind,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        ProxyConfig { enabled: false, kind: Kind::Socks5, host: String::new(), port: 1080, username: String::new(), password: String::new() }
    }
}

impl ProxyConfig {
    fn sanitized(mut self) -> Result<Self> {
        self.host = self.host.trim().trim_start_matches('[').trim_end_matches(']').to_string();
        if self.host.len() > 253 || self.host.chars().any(|c| c.is_whitespace() || c.is_control() || c == '/' || c == '@') {
            return Err(Error::msg(INVALID));
        }
        self.username = credential(&self.username);
        self.password = credential(&self.password);
        if self.kind == Kind::Socks4 {
            self.password.clear();
        }
        if self.enabled && !self.usable() {
            return Err(Error::msg(INVALID));
        }
        Ok(self)
    }

    fn usable(&self) -> bool {
        !self.host.is_empty() && self.port > 0
    }
}

fn credential(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > 255 {
            break;
        }
        out.push(c);
    }
    out
}

fn file() -> std::path::PathBuf {
    paths::root().join("proxy.json")
}

pub fn load() -> ProxyConfig {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn active_config() -> Option<ProxyConfig> {
    Some(load()).filter(|c| c.enabled && c.usable())
}

pub fn save(config: ProxyConfig) -> Result<ProxyConfig> {
    let config = config.sanitized()?;
    std::fs::create_dir_all(paths::root())?;
    let text = serde_json::to_string_pretty(&config)?;
    let path = file();
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    opts.open(&path).map_err(Error::at(&path))?.write_all(text.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    if config.enabled {
        let mut s = crate::settings::load();
        if s.hide_ip {
            s.hide_ip = false;
            let _ = crate::settings::save(s);
        }
    }
    Ok(config)
}

pub fn disable() {
    let mut c = load();
    if c.enabled {
        c.enabled = false;
        let _ = save(c);
    }
}

fn fail(msg: &'static str) -> std::io::Error {
    std::io::Error::other(msg)
}

async fn read_exact<S: AsyncRead + Unpin>(s: &mut S, buf: &mut [u8]) -> std::io::Result<()> {
    s.read_exact(buf).await.map(|_| ()).map_err(|_| fail(REFUSED))
}

fn authority(host: &str, port: u16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

async fn socks5_handshake<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S, cfg: &ProxyConfig, host: &str, port: u16) -> std::io::Result<()> {
    let login = !cfg.username.is_empty();
    s.write_all(if login { &[5, 2, 0, 2] } else { &[5, 1, 0] }).await?;
    let mut r = [0u8; 2];
    read_exact(s, &mut r).await?;
    if r[0] != 5 {
        return Err(fail(WRONG_TYPE));
    }
    match r[1] {
        0 => {}
        2 if login => {
            let mut auth = vec![1, cfg.username.len() as u8];
            auth.extend_from_slice(cfg.username.as_bytes());
            auth.push(cfg.password.len() as u8);
            auth.extend_from_slice(cfg.password.as_bytes());
            s.write_all(&auth).await?;
            read_exact(s, &mut r).await?;
            if r[1] != 0 {
                return Err(fail(BAD_LOGIN));
            }
        }
        2 | 0xff => return Err(fail(NEEDS_LOGIN)),
        _ => return Err(fail(WRONG_TYPE)),
    }
    let mut req = vec![5, 1, 0];
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            req.push(1);
            req.extend_from_slice(&ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            req.push(4);
            req.extend_from_slice(&ip.octets());
        }
        Err(_) => {
            req.push(3);
            req.push(host.len().min(255) as u8);
            req.extend_from_slice(&host.as_bytes()[..host.len().min(255)]);
        }
    }
    req.extend_from_slice(&port.to_be_bytes());
    s.write_all(&req).await?;
    let mut head = [0u8; 4];
    read_exact(s, &mut head).await?;
    if head[0] != 5 {
        return Err(fail(WRONG_TYPE));
    }
    if head[1] != 0 {
        return Err(fail(REFUSED));
    }
    let skip = match head[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut n = [0u8; 1];
            read_exact(s, &mut n).await?;
            n[0] as usize
        }
        _ => return Err(fail(WRONG_TYPE)),
    };
    let mut rest = vec![0u8; skip + 2];
    read_exact(s, &mut rest).await
}

async fn socks4_handshake<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S, cfg: &ProxyConfig, host: &str, port: u16) -> std::io::Result<()> {
    let mut req = vec![4, 1];
    req.extend_from_slice(&port.to_be_bytes());
    let named = match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            req.extend_from_slice(&ip.octets());
            false
        }
        Ok(IpAddr::V6(_)) => return Err(fail(NO_IPV6)),
        Err(_) => {
            req.extend_from_slice(&[0, 0, 0, 1]);
            true
        }
    };
    req.extend_from_slice(cfg.username.as_bytes());
    req.push(0);
    if named {
        req.extend_from_slice(host.as_bytes());
        req.push(0);
    }
    s.write_all(&req).await?;
    let mut r = [0u8; 8];
    read_exact(s, &mut r).await?;
    match (r[0], r[1]) {
        (0, 0x5a) => Ok(()),
        (0, 0x5d) => Err(fail(BAD_LOGIN)),
        (0, _) => Err(fail(REFUSED)),
        _ => Err(fail(WRONG_TYPE)),
    }
}

async fn http_handshake<S: AsyncRead + AsyncWrite + Unpin>(s: &mut S, cfg: &ProxyConfig, host: &str, port: u16) -> std::io::Result<()> {
    let target = authority(host, port);
    let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if !cfg.username.is_empty() {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", cfg.username, cfg.password));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await?;
    let mut head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16 * 1024 {
            return Err(fail(WRONG_TYPE));
        }
        read_exact(s, &mut byte).await?;
        head.push(byte[0]);
    }
    let line = String::from_utf8_lossy(&head);
    let mut parts = line.split_whitespace();
    if !parts.next().is_some_and(|p| p.starts_with("HTTP/")) {
        return Err(fail(WRONG_TYPE));
    }
    match parts.next().and_then(|c| c.parse::<u16>().ok()) {
        Some(200..=299) => Ok(()),
        Some(407) => Err(fail(if cfg.username.is_empty() { NEEDS_LOGIN } else { BAD_LOGIN })),
        Some(_) => Err(fail(REFUSED)),
        None => Err(fail(WRONG_TYPE)),
    }
}

async fn dial(cfg: &ProxyConfig, host: &str, port: u16) -> std::io::Result<TcpStream> {
    let mut s = match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((cfg.host.as_str(), cfg.port))).await {
        Ok(Ok(s)) => s,
        _ => return Err(fail(UNREACHABLE)),
    };
    let _ = s.set_nodelay(true);
    let shake = async {
        match cfg.kind {
            Kind::Socks5 => socks5_handshake(&mut s, cfg, host, port).await,
            Kind::Socks4 => socks4_handshake(&mut s, cfg, host, port).await,
            Kind::Http => http_handshake(&mut s, cfg, host, port).await,
        }
    };
    match tokio::time::timeout(HANDSHAKE_TIMEOUT, shake).await {
        Ok(Ok(())) => Ok(s),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(fail(SLOW)),
    }
}

fn user_error(e: std::io::Error) -> Error {
    let text = e.to_string();
    let known = [UNREACHABLE, NEEDS_LOGIN, BAD_LOGIN, REFUSED, WRONG_TYPE, SLOW, NO_IPV6];
    Error::msg(known.iter().find(|k| **k == text).copied().unwrap_or(REFUSED))
}

fn trace_ip(body: &str) -> Option<String> {
    body.lines().find_map(|l| l.strip_prefix("ip=")).map(|ip| ip.trim().to_string()).filter(|ip| !ip.is_empty())
}

pub async fn exit_ip(cfg: &ProxyConfig) -> Result<String> {
    let cfg = ProxyConfig { enabled: false, ..cfg.clone() }.sanitized()?;
    if !cfg.usable() {
        return Err(Error::msg(INVALID));
    }
    let mut s = dial(&cfg, "www.cloudflare.com", 80).await.map_err(user_error)?;
    let read = async {
        s.write_all(b"GET /cdn-cgi/trace HTTP/1.1\r\nHost: www.cloudflare.com\r\nUser-Agent: PiumaLauncher\r\nConnection: close\r\n\r\n").await?;
        let mut body = Vec::new();
        (&mut s).take(64 * 1024).read_to_end(&mut body).await?;
        Ok::<_, std::io::Error>(body)
    };
    let body = match tokio::time::timeout(HANDSHAKE_TIMEOUT, read).await {
        Ok(Ok(b)) => b,
        Ok(Err(_)) => return Err(Error::msg(REFUSED)),
        Err(_) => return Err(Error::msg(SLOW)),
    };
    trace_ip(&String::from_utf8_lossy(&body)).ok_or_else(|| Error::msg(REFUSED))
}

static SESSIONS: AtomicU32 = AtomicU32::new(0);

pub fn active() -> bool {
    SESSIONS.load(Ordering::SeqCst) > 0
}

#[derive(Debug)]
pub struct Session {
    port: u16,
    token: String,
    stop: watch::Sender<bool>,
}

impl Session {
    pub fn env_value(&self) -> String {
        format!("{}:{}", self.port, self.token)
    }

    pub fn jvm_args(&self) -> Vec<String> {
        vec![
            "-DsocksProxyHost=127.0.0.1".into(),
            format!("-DsocksProxyPort={}", self.port),
            format!("-Djava.net.socks.username={RELAY_USER}"),
            format!("-Djava.net.socks.password={}", self.token),
        ]
    }

    pub fn game_args(&self) -> Vec<String> {
        vec![
            "--proxyHost".into(),
            "127.0.0.1".into(),
            "--proxyPort".into(),
            self.port.to_string(),
            "--proxyUser".into(),
            RELAY_USER.into(),
            "--proxyPass".into(),
            self.token.clone(),
        ]
    }
}

fn reply(code: u8) -> [u8; 10] {
    [5, code, 0, 1, 0, 0, 0, 0, 0, 0]
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(client: &mut S, cfg: &ProxyConfig, token: &str) -> std::io::Result<Option<TcpStream>> {
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 5 {
        return Ok(None);
    }
    let mut methods = vec![0u8; head[1] as usize];
    client.read_exact(&mut methods).await?;
    if !methods.contains(&2) {
        client.write_all(&[5, 0xff]).await?;
        return Ok(None);
    }
    client.write_all(&[5, 2]).await?;
    let mut ver = [0u8; 2];
    client.read_exact(&mut ver).await?;
    let mut user = vec![0u8; ver[1] as usize];
    client.read_exact(&mut user).await?;
    let mut plen = [0u8; 1];
    client.read_exact(&mut plen).await?;
    let mut pass = vec![0u8; plen[0] as usize];
    client.read_exact(&mut pass).await?;
    if user != RELAY_USER.as_bytes() || pass != token.as_bytes() {
        client.write_all(&[1, 1]).await?;
        return Ok(None);
    }
    client.write_all(&[1, 0]).await?;
    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    let host = match req[3] {
        1 => {
            let mut a = [0u8; 4];
            client.read_exact(&mut a).await?;
            Ipv4Addr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            client.read_exact(&mut a).await?;
            std::net::Ipv6Addr::from(a).to_string()
        }
        3 => {
            let mut n = [0u8; 1];
            client.read_exact(&mut n).await?;
            let mut name = vec![0u8; n[0] as usize];
            client.read_exact(&mut name).await?;
            String::from_utf8_lossy(&name).into_owned()
        }
        _ => return Ok(None),
    };
    let mut port = [0u8; 2];
    client.read_exact(&mut port).await?;
    let port = u16::from_be_bytes(port);
    if req[1] != 1 {
        client.write_all(&reply(7)).await?;
        return Ok(None);
    }
    match dial(cfg, &host, port).await {
        Ok(upstream) => {
            client.write_all(&reply(0)).await?;
            Ok(Some(upstream))
        }
        Err(e) => {
            diag::log(format!("Proxy: couldn't open a connection through the proxy: {e}"));
            let code = if e.to_string() == UNREACHABLE { 3 } else { 5 };
            client.write_all(&reply(code)).await?;
            Ok(None)
        }
    }
}

async fn handle(mut client: TcpStream, cfg: ProxyConfig, token: String, mut stop: watch::Receiver<bool>) {
    let _ = client.set_nodelay(true);
    let work = async {
        if let Ok(Ok(Some(mut upstream))) = tokio::time::timeout(RELAY_SETUP_TIMEOUT, serve(&mut client, &cfg, &token)).await {
            let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        }
    };
    tokio::select! {
        _ = work => {}
        _ = stop.wait_for(|s| *s) => {}
    }
}

async fn start(cfg: ProxyConfig) -> Result<Session> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let token = uuid::Uuid::new_v4().simple().to_string();
    let (tx, rx) = watch::channel(false);
    let accept_token = token.clone();
    tokio::spawn(async move {
        let mut stop = rx.clone();
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    if let Ok((client, _)) = accepted {
                        tokio::spawn(handle(client, cfg.clone(), accept_token.clone(), rx.clone()));
                    }
                }
                _ = stop.wait_for(|s| *s) => break,
            }
        }
    });
    SESSIONS.fetch_add(1, Ordering::SeqCst);
    Ok(Session { port, token, stop: tx })
}

pub fn stop(session: Session) {
    let _ = session.stop.send(true);
    SESSIONS.fetch_sub(1, Ordering::SeqCst);
}

pub async fn open(cfg: ProxyConfig) -> Result<Session> {
    if let Err(e) = dial(&cfg, "1.1.1.1", 443).await {
        diag::log(format!("Proxy: check failed: {e}"));
        return Err(Error::msg(NOT_REACHED));
    }
    start(cfg).await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn echo_server() -> u16 {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let (mut r, mut w) = s.split();
                    let _ = tokio::io::copy(&mut r, &mut w).await;
                });
            }
        });
        port
    }

    async fn fake_upstream(kind: Kind, user: &'static str, pass: &'static str) -> u16 {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let target = match kind {
                        Kind::Http => {
                            let mut head = Vec::new();
                            let mut b = [0u8; 1];
                            while !head.ends_with(b"\r\n\r\n") {
                                s.read_exact(&mut b).await.unwrap();
                                head.push(b[0]);
                            }
                            let text = String::from_utf8(head).unwrap();
                            let expected = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                            if !user.is_empty() && !text.contains(&expected) {
                                s.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").await.unwrap();
                                return;
                            }
                            s.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.unwrap();
                            text.split_whitespace().nth(1).unwrap().to_string()
                        }
                        Kind::Socks4 => {
                            let mut h = [0u8; 8];
                            s.read_exact(&mut h).await.unwrap();
                            let mut rest = Vec::new();
                            let mut b = [0u8; 1];
                            let mut zeros = 0;
                            let want = if h[4..7] == [0, 0, 0] { 2 } else { 1 };
                            while zeros < want {
                                s.read_exact(&mut b).await.unwrap();
                                if b[0] == 0 { zeros += 1 }
                                rest.push(b[0]);
                            }
                            s.write_all(&[0, 0x5a, 0, 0, 0, 0, 0, 0]).await.unwrap();
                            let port = u16::from_be_bytes([h[2], h[3]]);
                            let host = if want == 2 {
                                let parts: Vec<&[u8]> = rest.split(|c| *c == 0).collect();
                                String::from_utf8_lossy(parts[1]).into_owned()
                            } else {
                                Ipv4Addr::new(h[4], h[5], h[6], h[7]).to_string()
                            };
                            format!("{host}:{port}")
                        }
                        Kind::Socks5 => {
                            let mut h = [0u8; 2];
                            s.read_exact(&mut h).await.unwrap();
                            let mut m = vec![0u8; h[1] as usize];
                            s.read_exact(&mut m).await.unwrap();
                            if user.is_empty() {
                                s.write_all(&[5, 0]).await.unwrap();
                            } else {
                                s.write_all(&[5, 2]).await.unwrap();
                                let mut v = [0u8; 2];
                                s.read_exact(&mut v).await.unwrap();
                                let mut u = vec![0u8; v[1] as usize];
                                s.read_exact(&mut u).await.unwrap();
                                let mut pl = [0u8; 1];
                                s.read_exact(&mut pl).await.unwrap();
                                let mut p = vec![0u8; pl[0] as usize];
                                s.read_exact(&mut p).await.unwrap();
                                let ok = u == user.as_bytes() && p == pass.as_bytes();
                                s.write_all(&[1, if ok { 0 } else { 1 }]).await.unwrap();
                                if !ok {
                                    return;
                                }
                            }
                            let mut r = [0u8; 4];
                            s.read_exact(&mut r).await.unwrap();
                            let host = match r[3] {
                                1 => {
                                    let mut a = [0u8; 4];
                                    s.read_exact(&mut a).await.unwrap();
                                    Ipv4Addr::from(a).to_string()
                                }
                                _ => {
                                    let mut n = [0u8; 1];
                                    s.read_exact(&mut n).await.unwrap();
                                    let mut a = vec![0u8; n[0] as usize];
                                    s.read_exact(&mut a).await.unwrap();
                                    String::from_utf8(a).unwrap()
                                }
                            };
                            let mut p = [0u8; 2];
                            s.read_exact(&mut p).await.unwrap();
                            s.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await.unwrap();
                            format!("{host}:{}", u16::from_be_bytes(p))
                        }
                    };
                    let target = target.replace("localhost", "127.0.0.1");
                    let mut out = TcpStream::connect(target).await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut s, &mut out).await;
                });
            }
        });
        port
    }

    fn cfg(kind: Kind, port: u16, user: &str, pass: &str) -> ProxyConfig {
        ProxyConfig { enabled: true, kind, host: "127.0.0.1".into(), port, username: user.into(), password: pass.into() }
    }

    async fn round_trip(cfg: &ProxyConfig, host: &str, echo: u16) -> std::io::Result<()> {
        let mut s = dial(cfg, host, echo).await?;
        s.write_all(b"piuma").await?;
        let mut got = [0u8; 5];
        s.read_exact(&mut got).await?;
        assert_eq!(&got, b"piuma");
        Ok(())
    }

    #[tokio::test]
    async fn dials_through_every_kind() {
        let echo = echo_server().await;
        for (kind, user, pass) in [(Kind::Socks5, "", ""), (Kind::Socks5, "me", "secret"), (Kind::Socks4, "me", ""), (Kind::Http, "", ""), (Kind::Http, "me", "secret")] {
            let up = fake_upstream(kind, user, pass).await;
            round_trip(&cfg(kind, up, user, pass), "127.0.0.1", echo).await.unwrap();
            round_trip(&cfg(kind, up, user, pass), "localhost", echo).await.unwrap();
        }
    }

    #[tokio::test]
    async fn reports_bad_logins() {
        let up = fake_upstream(Kind::Socks5, "me", "secret").await;
        let e = dial(&cfg(Kind::Socks5, up, "me", "nope"), "127.0.0.1", 1).await.unwrap_err();
        assert_eq!(e.to_string(), BAD_LOGIN);
        let up = fake_upstream(Kind::Http, "me", "secret").await;
        let e = dial(&cfg(Kind::Http, up, "", ""), "127.0.0.1", 1).await.unwrap_err();
        assert_eq!(e.to_string(), NEEDS_LOGIN);
        let e = dial(&cfg(Kind::Socks5, 1, "", ""), "127.0.0.1", 1).await.unwrap_err();
        assert_eq!(e.to_string(), UNREACHABLE);
    }

    #[tokio::test]
    async fn relay_needs_the_session_token() {
        let echo = echo_server().await;
        let up = fake_upstream(Kind::Socks5, "", "").await;
        let session = start(cfg(Kind::Socks5, up, "", "")).await.unwrap();
        let relay = ProxyConfig { enabled: true, kind: Kind::Socks5, host: "127.0.0.1".into(), port: session.port, username: RELAY_USER.into(), password: session.token.clone() };
        round_trip(&relay, "127.0.0.1", echo).await.unwrap();
        let wrong = ProxyConfig { password: "guess".into(), ..relay.clone() };
        assert_eq!(dial(&wrong, "127.0.0.1", echo).await.unwrap_err().to_string(), BAD_LOGIN);
        let anonymous = ProxyConfig { username: String::new(), password: String::new(), ..relay };
        assert_eq!(dial(&anonymous, "127.0.0.1", echo).await.unwrap_err().to_string(), NEEDS_LOGIN);
        stop(session);
    }

    #[test]
    fn reads_the_exit_ip() {
        assert_eq!(trace_ip("fl=1\nip=203.0.113.9\nts=1\n").as_deref(), Some("203.0.113.9"));
        assert_eq!(trace_ip("nothing"), None);
    }

    #[test]
    fn cleans_the_config() {
        let c = ProxyConfig { enabled: true, host: " [::1] ".into(), ..ProxyConfig::default() }.sanitized().unwrap();
        assert_eq!(c.host, "::1");
        assert!(ProxyConfig { enabled: true, host: "a b".into(), ..ProxyConfig::default() }.sanitized().is_err());
        assert!(ProxyConfig { enabled: true, host: String::new(), ..ProxyConfig::default() }.sanitized().is_err());
        let c = ProxyConfig { kind: Kind::Socks4, host: "h".into(), password: "x".into(), ..ProxyConfig::default() }.sanitized().unwrap();
        assert!(c.password.is_empty());
    }
}
