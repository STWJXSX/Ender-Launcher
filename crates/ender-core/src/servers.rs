//! `servers.dat` y el protocolo de estado.
use crate::instance::Instance;
use crate::{Ctx, Error, Result, fsx, launch, t};
use fastnbt::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Server {
    pub name: String,
    pub ip: String,
    pub icon: Vec<u8>,
}
type Root = HashMap<String, Value>;

fn file(ctx: &Ctx, i: &Instance) -> std::path::PathBuf {
    i.game_dir(ctx).join("servers.dat")
}
fn load(ctx: &Ctx, i: &Instance) -> Result<Root> {
    let f = file(ctx, i);
    if !f.exists() {
        return Ok(Root::new());
    }
    fastnbt::from_bytes(&fsx::read(&f)?).map_err(|e| Error::parse("servers.dat", e))
}
fn entries(r: &mut Root) -> &mut Vec<Value> {
    let v = r.entry("servers".into()).or_insert_with(|| Value::List(vec![]));
    if !matches!(v, Value::List(_)) {
        *v = Value::List(vec![]);
    }
    match v {
        Value::List(l) => l,
        _ => unreachable!(),
    }
}
pub fn list(ctx: &Ctx, i: &Instance) -> Result<Vec<Server>> {
    let mut r = load(ctx, i)?;
    Ok(entries(&mut r)
        .iter()
        .filter_map(|v| {
            let Value::Compound(c) = v else { return None };
            let s = |k: &str| if let Some(Value::String(s)) = c.get(k) { s.clone() } else { String::new() };
            Some(Server { name: s("name"), ip: s("ip"), icon: unbase64(&s("icon")) })
        })
        .collect())
}
fn check(name: &str, ip: &str) -> Result<()> {
    if name.trim().is_empty() || ip.trim().is_empty() || ip.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err(Error::user(
            t!("Faltan datos del servidor.", "The server details are incomplete."),
            t!("Escribe un nombre y una dirección sin espacios.", "Type a name and an address without spaces."),
        ));
    }
    Ok(())
}
/// Añade o edita (`at`). Se conservan los campos que no se conocen.
pub fn put(ctx: &Ctx, i: &Instance, at: Option<usize>, name: &str, ip: &str) -> Result<()> {
    check(name, ip)?;
    let mut r = load(ctx, i)?;
    let l = entries(&mut r);
    let mut c = match at.and_then(|n| l.get(n)) {
        Some(Value::Compound(c)) => c.clone(),
        _ => HashMap::new(),
    };
    c.insert("name".into(), Value::String(name.trim().into()));
    c.insert("ip".into(), Value::String(ip.trim().into()));
    match at.filter(|n| *n < l.len()) {
        Some(n) => l[n] = Value::Compound(c),
        None => l.push(Value::Compound(c)),
    }
    save(ctx, i, &r)
}
pub fn remove(ctx: &Ctx, i: &Instance, at: usize) -> Result<()> {
    let mut r = load(ctx, i)?;
    let l = entries(&mut r);
    if at < l.len() {
        l.remove(at);
    }
    save(ctx, i, &r)
}
fn save(ctx: &Ctx, i: &Instance, r: &Root) -> Result<()> {
    if crate::watch::running(ctx, &i.id).is_some() {
        return Err(Error::user(
            t!("El juego está abierto.", "The game is open."),
            t!("Ciérralo antes: al salir reescribe esta lista.", "Close it first: it rewrites this list on exit."),
        ));
    }
    fsx::write_atomic(&file(ctx, i), &fastnbt::to_bytes(r).map_err(|e| Error::parse("servers.dat", e))?)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub motd: String,
    pub online: i64,
    pub max: i64,
    pub version: String,
    pub ping_ms: u32,
    pub icon: Vec<u8>,
}
fn varint(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        out.push(if v == 0 { b } else { b | 0x80 });
        if v == 0 {
            return;
        }
    }
}
async fn read_varint(s: &mut (impl AsyncReadExt + Unpin)) -> std::io::Result<u32> {
    let mut v = 0;
    for n in 0..5 {
        let b = s.read_u8().await?;
        v |= u32::from(b & 0x7f) << (7 * n);
        if b & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(std::io::ErrorKind::InvalidData.into())
}
fn packet(body: &[u8]) -> Vec<u8> {
    let mut o = vec![];
    varint(body.len() as u32, &mut o);
    o.extend(body);
    o
}
/// Texto plano de un componente de chat, sin códigos §.
pub fn plain(v: &serde_json::Value) -> String {
    let mut s = match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Array(a) => a.iter().map(plain).collect(),
        serde_json::Value::Object(o) => o.get("text").map(plain).unwrap_or_default() + &o.get("extra").map(plain).unwrap_or_default(),
        _ => String::new(),
    };
    while let Some(i) = s.find('§') {
        let end = s[i..].char_indices().nth(2).map_or(s.len(), |c| i + c.0);
        s.replace_range(i..end, "");
    }
    s
}
pub async fn ping(addr: &str) -> std::io::Result<Status> {
    tokio::time::timeout(Duration::from_secs(5), ping_in(addr)).await.map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?
}
async fn ping_in(addr: &str) -> std::io::Result<Status> {
    let (mut host, mut port) = launch::split_addr(addr);
    if !addr.contains(':')
        && let Some((h, p)) = srv(&host).await
    {
        (host, port) = (h, p);
    }
    let mut s = tokio::net::TcpStream::connect((host.as_str(), port)).await?;
    s.set_nodelay(true)?;
    let mut b = vec![0];
    varint(767, &mut b);
    varint(host.len() as u32, &mut b);
    b.extend(host.as_bytes());
    b.extend(port.to_be_bytes());
    b.push(1);
    s.write_all(&packet(&b)).await?;
    s.write_all(&packet(&[0])).await?;
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    read_varint(&mut s).await?;
    if read_varint(&mut s).await? != 0 {
        return Err(bad());
    }
    let n = read_varint(&mut s).await? as usize;
    if n > 1 << 20 {
        return Err(bad());
    }
    let mut j = vec![0; n];
    s.read_exact(&mut j).await?;
    let v: serde_json::Value = serde_json::from_slice(&j).map_err(|_| bad())?;
    let at = Instant::now();
    s.write_all(&packet(&[1, 0, 0, 0, 0, 0, 0, 0, 7])).await?;
    let _ = read_varint(&mut s).await?;
    Ok(Status {
        motd: plain(&v["description"]).split_whitespace().collect::<Vec<_>>().join(" "),
        online: v["players"]["online"].as_i64().unwrap_or(0),
        max: v["players"]["max"].as_i64().unwrap_or(0),
        version: plain(&v["version"]["name"]),
        ping_ms: at.elapsed().as_millis() as u32,
        icon: unbase64(v["favicon"].as_str().unwrap_or("").split(',').nth(1).unwrap_or("")),
    })
}
/// Registro SRV `_minecraft._tcp`: muchos servidores no escuchan en 25565.
async fn srv(host: &str) -> Option<(String, u16)> {
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return None;
    }
    let conf = tokio::fs::read_to_string("/etc/resolv.conf").await.ok()?;
    let ns: std::net::IpAddr = conf.lines().find_map(|l| l.trim().strip_prefix("nameserver")?.trim().parse().ok())?;
    let mut q = vec![0x4d, 0x43, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for l in ["_minecraft", "_tcp"].into_iter().chain(host.split('.')) {
        if l.is_empty() || l.len() > 63 {
            return None;
        }
        q.push(l.len() as u8);
        q.extend(l.as_bytes());
    }
    q.extend([0, 0, 33, 0, 1]);
    let sock = tokio::net::UdpSocket::bind(if ns.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await.ok()?;
    sock.connect((ns, 53)).await.ok()?;
    sock.send(&q).await.ok()?;
    let mut b = [0u8; 1500];
    let n = tokio::time::timeout(Duration::from_millis(1500), sock.recv(&mut b)).await.ok()?.ok()?;
    parse_srv(&b[..n], q.len())
}
fn parse_srv(b: &[u8], mut at: usize) -> Option<(String, u16)> {
    fn name(b: &[u8], mut at: usize) -> Option<(String, usize)> {
        let mut out: Vec<String> = vec![];
        let mut end = None;
        for _ in 0..64 {
            let n = *b.get(at)? as usize;
            if n & 0xc0 == 0xc0 {
                end.get_or_insert(at + 2);
                at = (n & 0x3f) << 8 | *b.get(at + 1)? as usize;
            } else if n == 0 {
                return Some((out.join("."), end.unwrap_or(at + 1)));
            } else {
                out.push(String::from_utf8_lossy(b.get(at + 1..at + 1 + n)?).into_owned());
                at += n + 1;
            }
        }
        None
    }
    let u16_at = |i: usize| Some(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]));
    if b.get(..2)? != [0x4d, 0x43] {
        return None;
    }
    for _ in 0..u16_at(6)? {
        let (_, p) = name(b, at)?;
        let (ty, len) = (u16_at(p)?, u16_at(p + 8)? as usize);
        if ty == 33 {
            return Some((name(b, p + 16)?.0, u16_at(p + 14)?));
        }
        at = p + 10 + len;
    }
    None
}

pub fn unbase64(s: &str) -> Vec<u8> {
    let mut out = vec![];
    let (mut acc, mut n) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = acc << 6 | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((acc >> n) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dat_roundtrip() {
        let (_d, c) = crate::instance::tests::ctx();
        let i = crate::instance::create(&c, Instance { name: "a".into(), ..Default::default() }).unwrap();
        put(&c, &i, None, "Uno", "uno.net").unwrap();
        put(&c, &i, None, "Dos", "dos.net:1234").unwrap();
        put(&c, &i, Some(0), "Uno!", "uno.net").unwrap();
        remove(&c, &i, 1).unwrap();
        assert_eq!(list(&c, &i).unwrap(), [Server { name: "Uno!".into(), ip: "uno.net".into(), icon: vec![] }]);
        assert!(put(&c, &i, None, "x", "con espacio").is_err());
    }
    #[test]
    fn text() {
        assert_eq!(plain(&serde_json::json!({"text":"§aHola","extra":[{"text":" §lmundo"}]})), "Hola mundo");
        assert_eq!(unbase64("aG9sYQ=="), b"hola");
    }
    #[tokio::test]
    async fn status_protocol() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = l.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            for _ in 0..2 {
                let n = read_varint(&mut s).await.unwrap();
                s.read_exact(&mut vec![0; n as usize]).await.unwrap();
            }
            let j = br#"{"version":{"name":"26.4.1"},"players":{"online":3,"max":20},"description":"Hola"}"#;
            let mut b = vec![0];
            varint(j.len() as u32, &mut b);
            b.extend(j);
            s.write_all(&packet(&b)).await.unwrap();
            let n = read_varint(&mut s).await.unwrap();
            let mut p = vec![0; n as usize];
            s.read_exact(&mut p).await.unwrap();
            s.write_all(&packet(&p)).await.unwrap();
        });
        let s = ping(&a.to_string()).await.unwrap();
        assert_eq!((s.motd.as_str(), s.online, s.max), ("Hola", 3, 20));
    }
}
