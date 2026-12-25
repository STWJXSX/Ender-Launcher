//! API v2 de Modrinth.
use crate::net::url_encode;
use crate::{Ctx, Error, Result, t};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

const API: &str = "https://api.modrinth.com/v2";
const SHORT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Hit {
    pub project_id: String,
    pub project_type: String,
    pub slug: String,
    pub author: String,
    pub title: String,
    pub description: String,
    pub downloads: u64,
    pub icon_url: Option<String>,
    pub date_modified: String,
}
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Search {
    pub hits: Vec<Hit>,
    pub total_hits: u64,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub project_type: String,
    pub title: String,
    pub description: String,
    pub body: String,
    pub downloads: u64,
    pub icon_url: Option<String>,
    pub gallery: Vec<Shot>,
    pub issues_url: Option<String>,
    pub source_url: Option<String>,
    pub wiki_url: Option<String>,
    pub discord_url: Option<String>,
    pub updated: String,
    pub license: License,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct License {
    pub id: String,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Shot {
    pub url: String,
    pub title: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Version {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    pub version_type: String,
    pub date_published: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub files: Vec<File>,
    pub dependencies: Vec<Dependency>,
    pub downloads: u64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub url: String,
    pub filename: String,
    pub primary: bool,
    pub size: u64,
    pub hashes: Hashes,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hashes {
    pub sha1: String,
    pub sha512: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Dependency {
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    pub dependency_type: String,
}
impl Version {
    pub fn file(&self) -> Result<&File> {
        self.files
            .iter()
            .find(|f| f.primary)
            .or(self.files.first())
            .ok_or_else(|| Error::Invalid(t!("La versión {} no tiene ficheros.", "Version {} has no files.", self.version_number)))
    }
    /// `version_type` no es de fiar solo: también cuenta lo que diga el número.
    pub fn is_pre(&self) -> bool {
        let n = self.version_number.to_lowercase();
        self.version_type != "release" || ["alpha", "beta", "-rc", "-pre"].iter().any(|p| n.contains(p))
    }
}
fn list(v: &[impl AsRef<str>]) -> String {
    url_encode(&serde_json::to_string(&v.iter().map(AsRef::as_ref).collect::<Vec<_>>()).unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub text: String,
    /// mod | modpack | resourcepack | shader | datapack
    pub kind: String,
    pub loaders: Vec<String>,
    pub minecraft: String,
    pub categories: Vec<String>,
    /// relevance | downloads | updated | newest
    pub sort: String,
    pub offset: usize,
}
impl Query {
    pub fn facets(&self) -> Vec<Vec<String>> {
        let mut f = vec![vec![format!("project_type:{}", self.kind)]];
        if !self.minecraft.is_empty() {
            f.push(vec![format!("versions:{}", self.minecraft)]);
        }
        if !self.loaders.is_empty() {
            f.push(self.loaders.iter().map(|l| format!("categories:{l}")).collect());
        }
        // Entre categorías es Y: cada una estrecha la búsqueda.
        f.extend(self.categories.iter().map(|c| vec![format!("categories:{c}")]));
        f
    }
}
pub const PAGE: usize = 40;
pub async fn search(ctx: &Ctx, q: &Query) -> Result<Search> {
    let facets = url_encode(&serde_json::to_string(&q.facets())?);
    let sort = if q.sort.is_empty() { "relevance" } else { &q.sort };
    ctx.http
        .json(&format!("{API}/search?query={}&facets={facets}&index={sort}&offset={}&limit={PAGE}", url_encode(&q.text), q.offset), SHORT)
        .await
}
pub async fn project(ctx: &Ctx, id: &str) -> Result<Project> {
    ctx.http.json(&format!("{API}/project/{}", url_encode(id)), SHORT).await
}
pub async fn projects(ctx: &Ctx, ids: &[String]) -> Result<Vec<Project>> {
    let mut out = vec![];
    for c in ids.chunks(100) {
        out.extend(ctx.http.json::<Vec<Project>>(&format!("{API}/projects?ids={}", list(c)), SHORT).await?);
    }
    Ok(out)
}
/// Versiones compatibles, de más nueva a más antigua. Con filtros vacíos, todas.
pub async fn versions(ctx: &Ctx, id: &str, loaders: &[&str], mc: &str) -> Result<Vec<Version>> {
    let mut q = vec![];
    if !loaders.is_empty() {
        q.push(format!("loaders={}", list(loaders)));
    }
    if !mc.is_empty() {
        q.push(format!("game_versions={}", list(&[mc])));
    }
    let mut v: Vec<Version> = ctx.http.json(&format!("{API}/project/{}/version?{}", url_encode(id), q.join("&")), SHORT).await?;
    v.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    Ok(v)
}
pub async fn version(ctx: &Ctx, id: &str) -> Result<Version> {
    ctx.http.json(&format!("{API}/version/{}", url_encode(id)), Duration::from_secs(86400)).await
}
pub async fn identify(ctx: &Ctx, sha1: &[String]) -> Result<HashMap<String, Version>> {
    let mut out = HashMap::new();
    for c in sha1.chunks(400) {
        out.extend(
            ctx.http
                .post_json::<HashMap<String, Version>>(
                    &format!("{API}/version_files"),
                    &serde_json::json!({"hashes": c, "algorithm": "sha1"}),
                )
                .await?,
        );
    }
    Ok(out)
}
pub async fn updates(ctx: &Ctx, sha1: &[String], loaders: &[&str], mc: &str) -> Result<HashMap<String, Version>> {
    let mut out = HashMap::new();
    for c in sha1.chunks(400) {
        out.extend(
            ctx.http
                .post_json::<HashMap<String, Version>>(
                    &format!("{API}/version_files/update"),
                    &serde_json::json!({"hashes": c, "algorithm": "sha1", "loaders": loaders, "game_versions": [mc]}),
                )
                .await?,
        );
    }
    Ok(out)
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Category {
    pub name: String,
    pub project_type: String,
    pub header: String,
}
pub async fn categories(ctx: &Ctx) -> Result<Vec<Category>> {
    ctx.http.json(&format!("{API}/tag/category"), Duration::from_secs(86400)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn facets() {
        let q =
            Query { kind: "mod".into(), loaders: vec!["quilt".into(), "fabric".into()], minecraft: "1.21.1".into(), ..Default::default() };
        assert_eq!(
            serde_json::to_string(&q.facets()).unwrap(),
            r#"[["project_type:mod"],["versions:1.21.1"],["categories:quilt","categories:fabric"]]"#
        );
    }
    #[test]
    fn pre_by_number() {
        let v = Version { version_type: "release".into(), version_number: "1.8.14-beta.1".into(), ..Default::default() };
        assert!(v.is_pre());
    }
}
