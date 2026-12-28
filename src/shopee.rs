//! Collector Shopee Affiliate Open API (GraphQL, resmi).
//! Aktif jika `SHOPEE_APP_ID` dan `SHOPEE_SECRET` diset. Lihat docs/shopee-setup.md.
//!
//! Catatan: nama field & enum mengikuti dokumentasi publik dan belum diuji
//! dengan akun asli; sesuaikan bila respons berbeda.

use crate::collector::{Collector, RawItem};
use anyhow::{bail, Result};
use async_trait::async_trait;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub struct Shopee {
    app_id: String,
    secret: String,
    url: String,
    client: reqwest::Client,
}

impl Shopee {
    pub fn from_env() -> Option<Self> {
        let app_id = std::env::var("SHOPEE_APP_ID").ok().filter(|v| !v.is_empty())?;
        let secret = std::env::var("SHOPEE_SECRET").ok().filter(|v| !v.is_empty())?;
        let url = std::env::var("SHOPEE_API_URL")
            .unwrap_or_else(|_| "https://open-api.affiliate.shopee.co.id/graphql".into());
        Some(Self { app_id, secret, url, client: reqwest::Client::new() })
    }

    /// signature = SHA256_hex(AppID + Timestamp + Payload + Secret)
    fn signature(&self, ts: i64, payload: &str) -> String {
        let mut h = Sha256::new();
        h.update(format!("{}{}{}{}", self.app_id, ts, payload, self.secret));
        hex::encode(h.finalize())
    }

    async fn page(&self, page: u32) -> Result<Vec<Value>> {
        // sortType 2 = ITEM_SOLD_DESC (terlaris) menurut dokumentasi publik.
        let query = format!(
            "{{productOfferV2(listType:0, sortType:2, page:{page}, limit:50){{\
             nodes{{itemId productName shopName price sales ratingStar commissionRate productCatIds}} \
             pageInfo{{hasNextPage}}}}}}"
        );
        let payload = serde_json::to_string(&json!({ "query": query }))?;
        let ts = chrono::Utc::now().timestamp();
        let auth = format!(
            "SHA256 Credential={}, Timestamp={}, Signature={}",
            self.app_id,
            ts,
            self.signature(ts, &payload)
        );
        let resp: Value = self
            .client
            .post(&self.url)
            .header("Authorization", auth)
            .header("Content-Type", "application/json")
            .body(payload)
            .timeout(std::time::Duration::from_secs(30))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        if let Some(errs) = resp.get("errors") {
            bail!("Shopee API error: {errs}");
        }
        Ok(resp["data"]["productOfferV2"]["nodes"].as_array().cloned().unwrap_or_default())
    }
}

/// Angka bisa datang sebagai number atau string.
fn num(v: &Value) -> f64 {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0)
}

fn to_item(n: &Value) -> Option<RawItem> {
    let id = n["itemId"].as_str().map(str::to_string).or_else(|| n["itemId"].as_i64().map(|i| i.to_string()))?;
    let comm = num(&n["commissionRate"]);
    let cat = n["productCatIds"]
        .as_array()
        .and_then(|a| a.first())
        .map(|c| format!("Kategori {}", c.as_i64().map(|i| i.to_string()).or_else(|| c.as_str().map(str::to_string)).unwrap_or_default()))
        .unwrap_or_else(|| "Lainnya".into());
    Some(RawItem {
        source: "shopee",
        ext_id: id,
        name: n["productName"].as_str()?.to_string(),
        category: cat,
        price: num(&n["price"]),
        sold: num(&n["sales"]) as i64,
        views: 0,
        // commissionRate berupa pecahan (0.08) di dokumentasi publik; ubah ke persen.
        commission: if comm <= 1.0 { comm * 100.0 } else { comm },
        rating: num(&n["ratingStar"]),
    })
}

#[async_trait]
impl Collector for Shopee {
    fn source(&self) -> &'static str {
        "shopee"
    }
    fn is_mock(&self) -> bool {
        false
    }
    async fn collect(&self, _ts: i64) -> Result<Vec<RawItem>> {
        let mut out = Vec::new();
        for p in 1..=3 {
            let nodes = self.page(p).await?;
            let last = nodes.len() < 50;
            out.extend(nodes.iter().filter_map(to_item));
            if last {
                break;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_node() {
        let n = json!({"itemId":"123","productName":"Kaos","price":"55000","sales":1200,
                       "ratingStar":"4.8","commissionRate":"0.08","productCatIds":[100630]});
        let it = to_item(&n).unwrap();
        assert_eq!(it.ext_id, "123");
        assert_eq!(it.sold, 1200);
        assert!((it.commission - 8.0).abs() < 1e-9);
        assert_eq!(it.category, "Kategori 100630");
    }

    #[test]
    fn signature_is_sha256_hex() {
        let s = Shopee { app_id: "a".into(), secret: "s".into(), url: String::new(), client: reqwest::Client::new() };
        assert_eq!(s.signature(1, "p").len(), 64);
    }
}
