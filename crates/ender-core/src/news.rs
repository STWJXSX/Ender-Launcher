use crate::{Ctx, Result};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    pub title: String,
    pub date: String,
    pub link: String,
}
/// Última noticia de la edición Java.
pub async fn latest(ctx: &Ctx) -> Result<Option<News>> {
    let v: serde_json::Value = ctx.http.json("https://launchercontent.mojang.com/v2/news.json", Duration::from_secs(3600)).await?;
    let s = |e: &serde_json::Value, k: &str| e[k].as_str().unwrap_or_default().to_string();
    Ok(v["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|e| s(e, "category").contains("Java"))
        .map(|e| News { title: s(e, "title"), date: s(e, "date"), link: s(e, "readMoreLink") })
        .filter(|n| n.link.starts_with("https://")))
}
