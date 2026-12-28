use crate::collector::RawItem;
use anyhow::Result;
use serde::Serialize;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
    FromRow, SqlitePool,
};
use std::str::FromStr;

pub async fn init(url: &str) -> Result<SqlitePool> {
    let opts = SqliteConnectOptions::from_str(url)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(std::time::Duration::from_secs(5));
    let pool = SqlitePoolOptions::new().max_connections(5).connect_with(opts).await?;
    for stmt in [
        "CREATE TABLE IF NOT EXISTS items (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source TEXT NOT NULL, ext_id TEXT NOT NULL,
            name TEXT NOT NULL, category TEXT NOT NULL, price REAL NOT NULL,
            UNIQUE(source, ext_id))",
        "CREATE TABLE IF NOT EXISTS snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            item_id INTEGER NOT NULL REFERENCES items(id),
            ts INTEGER NOT NULL, sold INTEGER NOT NULL, views INTEGER NOT NULL,
            commission REAL NOT NULL, rating REAL NOT NULL,
            growth REAL NOT NULL, score REAL NOT NULL)",
        "CREATE INDEX IF NOT EXISTS idx_snap_item_ts ON snapshots(item_id, ts)",
        "CREATE TABLE IF NOT EXISTS summaries (
            date TEXT PRIMARY KEY, content TEXT NOT NULL,
            model TEXT NOT NULL, created_at INTEGER NOT NULL)",
        "CREATE TABLE IF NOT EXISTS google_trends (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL, geo TEXT NOT NULL,
            keyword TEXT NOT NULL, traffic INTEGER NOT NULL)",
        "CREATE TABLE IF NOT EXISTS runs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL, kind TEXT NOT NULL, count INTEGER NOT NULL)",
    ] {
        sqlx::query(stmt).execute(&pool).await?;
    }
    Ok(pool)
}

/// Skor trend 0-100: pertumbuhan penjualan 24 jam + komisi + rating.
pub fn score(growth_pct: f64, commission: f64, rating: f64) -> f64 {
    (growth_pct * 5.0).clamp(0.0, 50.0) + (commission * 1.5).clamp(0.0, 25.0) + (rating * 5.0).clamp(0.0, 25.0)
}

pub async fn insert_batch(pool: &SqlitePool, items: &[RawItem], ts: i64) -> Result<()> {
    let mut tx = pool.begin().await?;
    for it in items {
        let item_id: i64 = sqlx::query_scalar(
            "INSERT INTO items(source, ext_id, name, category, price) VALUES(?,?,?,?,?)
             ON CONFLICT(source, ext_id) DO UPDATE SET
               name=excluded.name, category=excluded.category, price=excluded.price
             RETURNING id",
        )
        .bind(it.source)
        .bind(&it.ext_id)
        .bind(&it.name)
        .bind(&it.category)
        .bind(it.price)
        .fetch_one(&mut *tx)
        .await?;

        let baseline: Option<i64> = sqlx::query_scalar(
            "SELECT sold FROM snapshots WHERE item_id=? AND ts>=? AND ts<? ORDER BY ts ASC LIMIT 1",
        )
        .bind(item_id)
        .bind(ts - 86_400)
        .bind(ts)
        .fetch_optional(&mut *tx)
        .await?;
        let growth = match baseline {
            Some(b) if b > 0 => (it.sold - b) as f64 / b as f64 * 100.0,
            _ => 0.0,
        };
        sqlx::query(
            "INSERT INTO snapshots(item_id, ts, sold, views, commission, rating, growth, score)
             VALUES(?,?,?,?,?,?,?,?)",
        )
        .bind(item_id)
        .bind(ts)
        .bind(it.sold)
        .bind(it.views)
        .bind(it.commission)
        .bind(it.rating)
        .bind(growth)
        .bind(score(growth, it.commission, it.rating))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Serialize, FromRow)]
pub struct Trend {
    pub id: i64,
    pub source: String,
    pub name: String,
    pub category: String,
    pub price: f64,
    pub ts: i64,
    pub sold: i64,
    pub views: i64,
    pub commission: f64,
    pub rating: f64,
    pub growth: f64,
    pub score: f64,
}

pub async fn latest_trends(
    pool: &SqlitePool,
    source: &str,
    category: Option<&str>,
    limit: i64,
) -> Result<Vec<Trend>> {
    Ok(sqlx::query_as::<_, Trend>(
        "SELECT i.id, i.source, i.name, i.category, i.price,
                s.ts, s.sold, s.views, s.commission, s.rating, s.growth, s.score
         FROM items i
         JOIN snapshots s ON s.id = (SELECT id FROM snapshots WHERE item_id=i.id ORDER BY ts DESC LIMIT 1)
         WHERE i.source = ? AND (? IS NULL OR i.category = ?)
         ORDER BY s.score DESC, s.growth DESC LIMIT ?",
    )
    .bind(source)
    .bind(category)
    .bind(category)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

pub async fn snapshot_count(pool: &SqlitePool) -> Result<i64> {
    Ok(sqlx::query_scalar("SELECT COUNT(*) FROM snapshots").fetch_one(pool).await?)
}

pub async fn record_run(pool: &SqlitePool, kind: &str, count: i64, ts: i64) -> Result<()> {
    sqlx::query("INSERT INTO runs(ts, kind, count) VALUES(?,?,?)")
        .bind(ts)
        .bind(kind)
        .bind(count)
        .execute(pool)
        .await?;
    Ok(())
}

#[derive(Debug, Serialize, FromRow)]
pub struct Run {
    pub ts: i64,
    pub kind: String,
    pub count: i64,
}

pub async fn last_run(pool: &SqlitePool) -> Result<Option<Run>> {
    Ok(sqlx::query_as("SELECT ts, kind, count FROM runs ORDER BY id DESC LIMIT 1")
        .fetch_optional(pool)
        .await?)
}

#[derive(Debug, Serialize, FromRow)]
pub struct Summary {
    pub date: String,
    pub content: String,
    pub model: String,
    pub created_at: i64,
}

pub async fn save_summary(pool: &SqlitePool, date: &str, content: &str, model: &str, now: i64) -> Result<()> {
    sqlx::query(
        "INSERT INTO summaries(date, content, model, created_at) VALUES(?,?,?,?)
         ON CONFLICT(date) DO UPDATE SET content=excluded.content, model=excluded.model, created_at=excluded.created_at",
    )
    .bind(date)
    .bind(content)
    .bind(model)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn list_summaries(pool: &SqlitePool) -> Result<Vec<Summary>> {
    Ok(sqlx::query_as("SELECT date, content, model, created_at FROM summaries ORDER BY date DESC LIMIT 60")
        .fetch_all(pool)
        .await?)
}

pub async fn has_summary(pool: &SqlitePool, date: &str) -> Result<bool> {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM summaries WHERE date=?")
        .bind(date)
        .fetch_one(pool)
        .await?;
    Ok(n > 0)
}

/// (kategori, rata-rata skor, rata-rata growth) untuk satu sumber.
pub async fn category_stats(pool: &SqlitePool, source: &str) -> Result<Vec<(String, f64, f64)>> {
    Ok(sqlx::query_as(
        "SELECT i.category, AVG(s.score), AVG(s.growth)
         FROM items i
         JOIN snapshots s ON s.id = (SELECT id FROM snapshots WHERE item_id=i.id ORDER BY ts DESC LIMIT 1)
         WHERE i.source = ? GROUP BY i.category ORDER BY AVG(s.score) DESC",
    )
    .bind(source)
    .fetch_all(pool)
    .await?)
}

#[derive(Debug, Serialize, FromRow)]
pub struct SearchTrend {
    pub keyword: String,
    pub traffic: i64,
    pub ts: i64,
}

pub async fn save_google_trends(pool: &SqlitePool, geo: &str, rows: &[(String, i64)], ts: i64) -> Result<()> {
    let mut tx = pool.begin().await?;
    for (kw, traffic) in rows {
        sqlx::query("INSERT INTO google_trends(ts, geo, keyword, traffic) VALUES(?,?,?,?)")
            .bind(ts)
            .bind(geo)
            .bind(kw)
            .bind(traffic)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Kata kunci pada pengambilan terbaru untuk `geo`, diurutkan menurut traffic.
pub async fn latest_google_trends(pool: &SqlitePool, geo: &str, limit: i64) -> Result<Vec<SearchTrend>> {
    Ok(sqlx::query_as(
        "SELECT keyword, traffic, ts FROM google_trends
         WHERE geo=? AND ts=(SELECT MAX(ts) FROM google_trends WHERE geo=?)
         ORDER BY traffic DESC LIMIT ?",
    )
    .bind(geo)
    .bind(geo)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// Hapus data mock sebuah sumber (dipakai saat sumber itu beralih ke data asli).
pub async fn purge_mock(pool: &SqlitePool, source: &str) -> Result<()> {
    sqlx::query("DELETE FROM snapshots WHERE item_id IN (SELECT id FROM items WHERE source=? AND ext_id LIKE 'mock-%')")
        .bind(source)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM items WHERE source=? AND ext_id LIKE 'mock-%'")
        .bind(source)
        .execute(pool)
        .await?;
    Ok(())
}
