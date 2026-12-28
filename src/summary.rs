use crate::db;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use sqlx::SqlitePool;

/// Susun data mentah menjadi ringkasan markdown (selalu tersedia, tanpa AI).
async fn build_digest(pool: &SqlitePool, date: &str) -> Result<String> {
    let mut out = format!("## Rangkuman Trend {date}\n");
    for (src, label) in [("shopee", "Shopee"), ("tiktok", "TikTok")] {
        let top = db::latest_trends(pool, src, None, 5).await?;
        out += &format!("\n### {label} — Top 5\n");
        for (i, t) in top.iter().enumerate() {
            out += &format!(
                "- {}. **{}** ({}) — skor {:.0}, naik {:.1}% / 24 jam, komisi {:.0}%, terjual {}\n",
                i + 1, t.name, t.category, t.score, t.growth, t.commission, t.sold
            );
        }
        let cats = db::category_stats(pool, src).await?;
        out += &format!("\n### {label} — Kategori\n");
        for (c, score, growth) in cats {
            out += &format!("- **{c}**: rata-rata skor {score:.0}, pertumbuhan {growth:.1}%\n");
        }
    }
    let geo = std::env::var("GOOGLE_TRENDS_GEO").unwrap_or_else(|_| "ID".into());
    let gt = db::latest_google_trends(pool, &geo, 10).await?;
    if !gt.is_empty() {
        out += &format!("\n### Google Trends ({geo}) — pencarian terpopuler (referensi permintaan)\n");
        for t in gt {
            out += &format!("- **{}** — ±{} pencarian\n", t.keyword, t.traffic);
        }
    }
    Ok(out)
}

async fn gemini(digest: &str, key: &str, model: &str) -> Result<String> {
    let prompt = format!(
        "Kamu analis trend e-commerce untuk affiliate marketer Indonesia (Shopee & TikTok). \
         Berdasarkan data berikut, tulis rangkuman harian singkat dalam Bahasa Indonesia (markdown): \
         (1) gambaran umum, (2) produk/video paling potensial dan alasannya, (3) kategori naik/turun, \
         (4) kaitkan dengan kata kunci Google Trends bila relevan (sebagai sinyal permintaan), (5) 3 saran aksi konkret hari ini. Jangan mengarang angka di luar data.\n\n{digest}"
    );
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent");
    let resp: Value = reqwest::Client::new()
        .post(url)
        .header("x-goog-api-key", key)
        .json(&json!({"contents":[{"parts":[{"text": prompt}]}]}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    resp["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("respons Gemini tidak berisi teks"))
}

/// Buat (atau perbarui) rangkuman untuk `date`. Memakai Gemini bila
/// `GEMINI_API_KEY` diset, jika gagal/tidak ada memakai rangkuman berbasis aturan.
pub async fn generate(pool: &SqlitePool, date: &str, now: i64) -> Result<()> {
    let digest = build_digest(pool, date).await?;
    let (content, model) = match std::env::var("GEMINI_API_KEY") {
        Ok(key) if !key.is_empty() => {
            let model = std::env::var("GEMINI_MODEL").unwrap_or_else(|_| "gemini-2.0-flash".into());
            match gemini(&digest, &key, &model).await {
                Ok(text) => (text, model),
                Err(e) => {
                    eprintln!("Gemini gagal ({e}); memakai rangkuman otomatis");
                    (digest, "rule-based".to_string())
                }
            }
        }
        _ => (digest, "rule-based".to_string()),
    };
    db::save_summary(pool, date, &content, &model, now).await
}
