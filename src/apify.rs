//! Collector TikTok lewat Apify (layanan scraper berbayar pihak ketiga).
//!
//! Aktif jika `APIFY_TOKEN` dan `APIFY_ACTOR` (mis. `pengguna~nama-actor`) diset.
//! `APIFY_INPUT` = JSON input actor (opsional), mis. `{"country":"ID","period":7}`.
//! `APIFY_MIN_INTERVAL_HOURS` (default 24) membatasi frekuensi pemanggilan agar
//! biaya terkendali; di antara itu collector tidak mengambil data baru.
//!
//! Skema output tiap actor berbeda. Pemetaan di bawah mencoba beberapa nama field
//! umum; sesuaikan `pick_*` setelah memilih actor dan melihat contoh outputnya.

use crate::collector::{Collector, RawItem};
use anyhow::Result;
use async_trait::async_trait;
use serde_json::Value;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub struct Apify {
    token: String,
    actor: String,
    input: Value,
    min_interval: Duration,
    last_call: Mutex<Option<Instant>>,
    client: reqwest::Client,
}

impl Apify {
    pub fn from_env() -> Option<Self> {
        let token = std::env::var("APIFY_TOKEN").ok().filter(|v| !v.is_empty())?;
        let actor = std::env::var("APIFY_ACTOR").ok().filter(|v| !v.is_empty())?;
        let input = std::env::var("APIFY_INPUT")
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({}));
        let hours: u64 = std::env::var("APIFY_MIN_INTERVAL_HOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(24);
        Some(Self {
            token,
            actor,
            input,
            min_interval: Duration::from_secs(hours * 3600),
            last_call: Mutex::new(None),
            client: reqwest::Client::new(),
        })
    }
}

fn pick_str(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| v.get(*k).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_string))
}

fn pick_num(v: &Value, keys: &[&str]) -> f64 {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(|x| x.as_f64().or_else(|| x.as_str().and_then(|s| s.parse().ok()))))
        .unwrap_or(0.0)
}

fn to_item(v: &Value) -> Option<RawItem> {
    let name = pick_str(v, &["name", "title", "hashtag_name", "hashtagName", "hashtag", "product_name", "productName"])?;
    Some(RawItem {
        source: "tiktok",
        ext_id: pick_str(v, &["id", "hashtag_id", "product_id"]).unwrap_or_else(|| name.clone()),
        name,
        category: pick_str(v, &["industry", "industry_name", "category", "category_name"]).unwrap_or_else(|| "Umum".into()),
        price: pick_num(v, &["price"]),
        sold: pick_num(v, &["sold", "posts", "publish_cnt", "post_count", "video_count"]) as i64,
        views: pick_num(v, &["views", "video_views", "play_count", "view_count"]) as i64,
        commission: pick_num(v, &["commission", "commission_rate"]),
        rating: pick_num(v, &["rating"]),
    })
}

#[async_trait]
impl Collector for Apify {
    fn source(&self) -> &'static str {
        "tiktok"
    }
    fn is_mock(&self) -> bool {
        false
    }
    async fn collect(&self, _ts: i64) -> Result<Vec<RawItem>> {
        {
            let mut last = self.last_call.lock().await;
            if matches!(*last, Some(t) if t.elapsed() < self.min_interval) {
                return Ok(vec![]); // belum waktunya; hemat biaya
            }
            *last = Some(Instant::now());
        }
        let url = format!("https://api.apify.com/v2/acts/{}/run-sync-get-dataset-items", self.actor);
        let rows: Vec<Value> = self
            .client
            .post(url)
            .bearer_auth(&self.token)
            .json(&self.input)
            .timeout(Duration::from_secs(300))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(rows.iter().filter_map(to_item).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_hashtag_row() {
        let v = serde_json::json!({"hashtag_name":"skincare","industry":"Beauty","publish_cnt":120,"video_views":"5000"});
        let it = to_item(&v).unwrap();
        assert_eq!(it.name, "skincare");
        assert_eq!(it.ext_id, "skincare");
        assert_eq!(it.sold, 120);
        assert_eq!(it.views, 5000);
    }
}
