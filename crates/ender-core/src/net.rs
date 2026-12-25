//! Cliente HTTP, caché con ETag y descargas verificadas.
use crate::error::IoCtx;
use crate::fsx::{self, Algo};
use crate::{Error, Progress, Result, t};
use futures_util::StreamExt;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const USER_AGENT: &str = concat!("ender-launcher/", env!("CARGO_PKG_VERSION"));

pub struct Http {
    client: reqwest::Client,
    cache: PathBuf,
    /// Modrinth: no pedir nada antes de este momento.
    wait_until: Mutex<Option<Instant>>,
}

#[derive(Clone, Debug)]
pub struct Download {
    pub url: String,
    pub path: PathBuf,
    pub size: Option<u64>,
    pub hash: Option<(Algo, String)>,
    pub executable: bool,
}
impl Download {
    pub fn new(url: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Download { url: url.into(), path: path.into(), size: None, hash: None, executable: false }
    }
    pub fn sha1(mut self, h: Option<String>) -> Self {
        self.hash = h.filter(|h| !h.is_empty()).map(|h| (Algo::Sha1, h));
        self
    }
    pub fn sha512(mut self, h: impl Into<String>) -> Self {
        self.hash = Some((Algo::Sha512, h.into()));
        self
    }
    pub fn size(mut self, s: Option<u64>) -> Self {
        self.size = s.filter(|s| *s > 0);
        self
    }
    /// Comprobación barata: existe y el tamaño coincide.
    pub fn present(&self) -> bool {
        self.path.metadata().is_ok_and(|m| m.is_file() && self.size.is_none_or(|s| s == m.len()))
    }
    pub fn verify(&self) -> bool {
        self.present() && self.hash.as_ref().is_none_or(|(a, h)| fsx::hash_file(&self.path, *a).is_ok_and(|x| x.eq_ignore_ascii_case(h)))
    }
}

/// Solo HTTPS. Los JSON antiguos de Forge llevan http://: se sube a https.
pub fn https(url: &str) -> Result<String> {
    if url.starts_with("https://") || (cfg!(test) && url.starts_with("http://127.0.0.1")) {
        return Ok(url.into());
    }
    url.strip_prefix("http://").map(|r| format!("https://{r}")).ok_or_else(|| {
        Error::user(
            t!("Dirección no admitida: {}", "Unsupported address: {}", url),
            t!("Solo se descarga por HTTPS.", "Downloads only work over HTTPS."),
        )
    })
}
fn host(url: &str) -> String {
    url.split("//").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_string()
}
fn net_err(url: &str, e: &reqwest::Error) -> Error {
    match e.status() {
        Some(s) => Error::Http { status: s.as_u16(), url: url.into() },
        None => Error::Offline { host: host(url), detail: format!("{e:?}") },
    }
}
fn retriable(e: &Error) -> bool {
    match e {
        Error::Offline { .. } | Error::Hash(_) => true,
        Error::Http { status, .. } => *status == 429 || *status >= 500,
        _ => false,
    }
}

impl Http {
    pub fn new(cache: PathBuf) -> Result<Self> {
        fsx::mkdirs(&cache)?;
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::custom(|a| {
                let ok = a.url().scheme() == "https" || cfg!(test);
                if ok && a.previous().len() < 8 { a.follow() } else { a.stop() }
            }))
            .build()
            .map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(Http { client, cache, wait_until: Mutex::new(None) })
    }

    async fn throttle(&self, url: &str) {
        if !url.contains("api.modrinth.com") {
            return;
        }
        let until = *self.wait_until.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(u) = until.and_then(|u| u.checked_duration_since(Instant::now())) {
            tokio::time::sleep(u).await;
        }
    }
    fn note_limits(&self, url: &str, r: &reqwest::Response) {
        if !url.contains("api.modrinth.com") {
            return;
        }
        let num = |k: &str| r.headers().get(k).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
        if let (Some(left), Some(reset)) = (num("x-ratelimit-remaining"), num("x-ratelimit-reset"))
            && (left < 5 || r.status() == 429)
        {
            *self.wait_until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + Duration::from_secs(reset.min(60)));
        }
    }

    async fn retry<T, F: Future<Output = Result<T>>>(f: impl Fn() -> F) -> Result<T> {
        let mut wait = Duration::from_millis(400);
        for _ in 0..2 {
            match f().await {
                Err(e) if retriable(&e) => tokio::time::sleep(wait).await,
                r => return r,
            }
            wait *= 3;
        }
        f().await
    }

    pub async fn bytes(&self, url: &str) -> Result<Vec<u8>> {
        let url = &https(url)?;
        Self::retry(|| async {
            self.throttle(url).await;
            let r = self.client.get(url).send().await.map_err(|e| net_err(url, &e))?;
            self.note_limits(url, &r);
            let r = r.error_for_status().map_err(|e| net_err(url, &e))?;
            Ok(r.bytes().await.map_err(|e| net_err(url, &e))?.to_vec())
        })
        .await
    }

    pub async fn post_json<T: DeserializeOwned>(&self, url: &str, body: &serde_json::Value) -> Result<T> {
        let b = Self::retry(|| async {
            self.throttle(url).await;
            let r = self.client.post(url).json(body).send().await.map_err(|e| net_err(url, &e))?;
            self.note_limits(url, &r);
            let r = r.error_for_status().map_err(|e| net_err(url, &e))?;
            r.bytes().await.map_err(|e| net_err(url, &e))
        })
        .await?;
        serde_json::from_slice(&b).map_err(|e| Error::parse(host(url), e))
    }

    /// Texto con caché. Más joven que `fresh`: sin red. Si no, ETag. Sin conexión: lo guardado.
    pub async fn cached(&self, url: &str, fresh: Duration) -> Result<Vec<u8>> {
        let url = &https(url)?;
        let key = fsx::hash_bytes(url.as_bytes(), Algo::Sha1);
        let file = self.cache.join(&key);
        let tag_file = self.cache.join(format!("{key}.etag"));
        let age = file.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
        if age.is_some_and(|a| a < fresh) {
            return fsx::read(&file);
        }
        let tag = if age.is_some() { std::fs::read_to_string(&tag_file).ok() } else { None };
        let r = Self::retry(|| async {
            self.throttle(url).await;
            let mut q = self.client.get(url);
            if let Some(t) = &tag {
                q = q.header("If-None-Match", t.trim());
            }
            let r = q.send().await.map_err(|e| net_err(url, &e))?;
            self.note_limits(url, &r);
            if r.status() == 304 {
                return Ok(None);
            }
            let r = r.error_for_status().map_err(|e| net_err(url, &e))?;
            let etag = r.headers().get("etag").and_then(|v| v.to_str().ok()).map(String::from);
            Ok(Some((r.bytes().await.map_err(|e| net_err(url, &e))?.to_vec(), etag)))
        })
        .await;
        match r {
            Ok(Some((b, etag))) => {
                fsx::write_atomic(&file, &b)?;
                if let Some(e) = etag {
                    fsx::write_atomic(&tag_file, e.as_bytes())?;
                }
                Ok(b)
            }
            Ok(None) => {
                let b = fsx::read(&file)?;
                // Renueva la fecha para no volver a preguntar enseguida.
                if let Ok(f) = std::fs::File::options().write(true).open(&file) {
                    let _ = f.set_modified(std::time::SystemTime::now());
                }
                Ok(b)
            }
            Err(e) if age.is_some() => {
                tracing::warn!("usando caché de {url}: {e}");
                fsx::read(&file)
            }
            Err(e) => Err(e),
        }
    }
    pub async fn json<T: DeserializeOwned>(&self, url: &str, fresh: Duration) -> Result<T> {
        let b = self.cached(url, fresh).await?;
        serde_json::from_slice(&b).map_err(|e| Error::parse(host(url), e))
    }

    /// Descarga a `.part`, verifica y renombra.
    async fn once(&self, d: &Download, p: &Progress) -> Result<()> {
        let url = &https(&d.url)?;
        let name = d.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        fsx::mkparent(&d.path)?;
        let part = d.path.with_file_name(format!("{name}.part"));
        let mut got = 0u64;
        let r = async {
            let r = self.client.get(url).send().await.map_err(|e| net_err(url, &e))?;
            let r = r.error_for_status().map_err(|e| net_err(url, &e))?;
            let mut f = tokio::fs::File::create(&part).await.at(&part)?;
            let mut s = r.bytes_stream();
            while let Some(c) = s.next().await {
                let c = c.map_err(|e| net_err(url, &e))?;
                tokio::io::AsyncWriteExt::write_all(&mut f, &c).await.at(&part)?;
                got += c.len() as u64;
                p.add(c.len() as u64);
            }
            tokio::io::AsyncWriteExt::flush(&mut f).await.at(&part)?;
            drop(f);
            let (d2, part2, name2) = (d.clone(), part.clone(), name.clone());
            crate::blocking(move || {
                let check = Download { path: part2.clone(), ..d2.clone() };
                if !check.verify() {
                    return Err(Error::Hash(name2));
                }
                #[cfg(unix)]
                if d2.executable {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&part2, std::fs::Permissions::from_mode(0o755)).at(&part2)?;
                }
                std::fs::rename(&part2, &d2.path).at(&d2.path)
            })
            .await
        }
        .await;
        if r.is_err() {
            p.sub(got);
            let _ = std::fs::remove_file(&part);
        }
        r
    }
    pub async fn download(&self, d: &Download, p: &Progress) -> Result<()> {
        p.guard(Self::retry(|| self.once(d, p))).await
    }

    /// Baja lo que falte, con progreso en bytes. `deep` vuelve a comprobar los hashes.
    pub async fn fetch_all(&self, list: Vec<Download>, parallel: usize, p: &Progress, deep: bool) -> Result<()> {
        let missing = crate::blocking(move || {
            let mut seen = std::collections::HashSet::new();
            let mut v: Vec<_> = list.into_iter().filter(|d| seen.insert(d.path.clone())).collect();
            v.retain(|d| if deep { !d.verify() } else { !d.present() });
            Ok(v)
        })
        .await?;
        if missing.is_empty() {
            return Ok(());
        }
        let total: u64 = missing.iter().filter_map(|d| d.size).sum();
        if let Some(free) = missing.first().and_then(|d| fsx::free_space(&d.path))
            && free < total + 64 * 1_048_576
        {
            return Err(Error::NoSpace { need: total + 64 * 1_048_576, free });
        }
        p.set_total(total);
        let mut s = futures_util::stream::iter(missing.into_iter().map(|d| async move { self.download(&d, p).await }))
            .buffer_unordered(parallel.max(1));
        while let Some(r) = s.next().await {
            r?;
        }
        Ok(())
    }
}

pub fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}
pub fn file_name_of(url: &str) -> String {
    let n = url.split(['?', '#']).next().unwrap_or(url).rsplit('/').next().unwrap_or("fichero");
    let mut out = vec![];
    let b = n.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match (b[i], n.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    fsx::safe_name(&String::from_utf8_lossy(&out))
}
pub fn exists(p: &Path) -> bool {
    p.exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn http(d: &tempfile::TempDir) -> Http {
        Http::new(d.path().join("cache")).unwrap()
    }
    #[tokio::test]
    async fn retries_then_ok_and_wrong_hash_leaves_nothing() {
        let s = MockServer::start().await;
        Mock::given(path("/a")).respond_with(ResponseTemplate::new(503)).up_to_n_times(2).mount(&s).await;
        Mock::given(path("/a")).respond_with(ResponseTemplate::new(200).set_body_string("hola")).mount(&s).await;
        let d = tempfile::tempdir().unwrap();
        let h = http(&d);
        let good =
            Download::new(format!("{}/a", s.uri()), d.path().join("a")).sha1(Some(fsx::hash_bytes(b"hola", Algo::Sha1))).size(Some(4));
        h.download(&good, &Progress::default()).await.unwrap();
        assert!(good.verify());
        let bad = Download::new(format!("{}/a", s.uri()), d.path().join("b")).sha1(Some("00".into()));
        assert!(matches!(h.download(&bad, &Progress::default()).await, Err(Error::Hash(_))));
        assert!(!d.path().join("b").exists() && !d.path().join("b.part").exists());
    }
    #[tokio::test]
    async fn truncated_download_fails() {
        let s = MockServer::start().await;
        Mock::given(path("/a")).respond_with(ResponseTemplate::new(200).set_body_string("ho")).mount(&s).await;
        let d = tempfile::tempdir().unwrap();
        let x = Download::new(format!("{}/a", s.uri()), d.path().join("a")).size(Some(4));
        assert!(http(&d).download(&x, &Progress::default()).await.is_err());
        assert!(!d.path().join("a").exists());
    }
    #[tokio::test]
    async fn etag_and_offline_cache() {
        let s = MockServer::start().await;
        Mock::given(method("GET")).and(header("If-None-Match", "\"x\"")).respond_with(ResponseTemplate::new(304)).mount(&s).await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).insert_header("etag", "\"x\"").set_body_string("[1]"))
            .up_to_n_times(1)
            .mount(&s)
            .await;
        let d = tempfile::tempdir().unwrap();
        let h = http(&d);
        let u = format!("{}/j", s.uri());
        for _ in 0..2 {
            assert_eq!(h.json::<Vec<i32>>(&u, Duration::ZERO).await.unwrap(), [1]);
        }
        drop(s);
        assert_eq!(h.json::<Vec<i32>>(&u, Duration::ZERO).await.unwrap(), [1]);
    }
    #[tokio::test]
    async fn cancel_stops() {
        let s = MockServer::start().await;
        Mock::given(path("/a")).respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(20))).mount(&s).await;
        let d = tempfile::tempdir().unwrap();
        let p = Progress::default();
        p.cancel();
        let x = Download::new(format!("{}/a", s.uri()), d.path().join("a"));
        assert!(http(&d).download(&x, &p).await.unwrap_err().is_cancelled());
    }
    #[test]
    fn urls() {
        assert!(https("ftp://x").is_err());
        assert_eq!(https("http://files.minecraftforge.net/a").unwrap(), "https://files.minecraftforge.net/a");
        assert_eq!(file_name_of("https://x/y/sodium%2Bmc.jar?z=1"), "sodium+mc.jar");
    }
}
