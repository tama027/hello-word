mod apify;
mod collector;
mod db;
mod gtrends;
mod shopee;
mod summary;

use anyhow::Result;
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        Html, IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Duration as CDuration, FixedOffset, TimeZone, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::SqlitePool;
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::sync::{broadcast, Mutex};
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

struct Inner {
    pool: SqlitePool,
    events: broadcast::Sender<String>,
    collectors: Vec<Box<dyn collector::Collector>>,
    /// Mencegah dua refresh berjalan bersamaan.
    refresh_lock: Mutex<()>,
}
type AppState = Arc<Inner>;

fn wib() -> FixedOffset {
    FixedOffset::east_opt(7 * 3600).unwrap()
}
fn wib_date(ts: i64) -> String {
    DateTime::from_timestamp(ts, 0).unwrap().with_timezone(&wib()).format("%Y-%m-%d").to_string()
}
fn now_ts() -> i64 {
    Utc::now().timestamp()
}

/// Ambil data dari semua collector pada waktu `ts` dan simpan sebagai snapshot.
async fn collect_at(st: &Inner, ts: i64, only_mock: bool) -> Result<usize> {
    let mut total = 0;
    for c in st.collectors.iter().filter(|c| !only_mock || c.is_mock()) {
        match c.collect(ts).await {
            Ok(items) => {
                db::insert_batch(&st.pool, &items, ts).await?;
                total += items.len();
            }
            Err(e) => eprintln!("collector {} gagal: {e}", c.source()),
        }
    }
    Ok(total)
}

fn trends_geo() -> String {
    std::env::var("GOOGLE_TRENDS_GEO").unwrap_or_else(|_| "ID".into())
}

/// Referensi Google Trends; kegagalan tidak boleh menggagalkan refresh utama.
async fn refresh_google(st: &Inner, ts: i64) {
    let geo = trends_geo();
    match gtrends::fetch(&geo).await {
        Ok(rows) => {
            if let Err(e) = db::save_google_trends(&st.pool, &geo, &rows, ts).await {
                eprintln!("simpan Google Trends gagal: {e}");
            }
        }
        Err(e) => eprintln!("Google Trends gagal: {e}"),
    }
}

async fn refresh(st: &Inner, kind: &str) -> Result<usize> {
    let _guard = st.refresh_lock.lock().await;
    let ts = now_ts();
    let n = collect_at(st, ts, false).await?;
    refresh_google(st, ts).await;
    db::record_run(&st.pool, kind, n as i64, ts).await?;
    let _ = st.events.send(json!({"ts": ts, "kind": kind, "count": n}).to_string());
    Ok(n)
}

struct AppError(anyhow::Error);
impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": self.0.to_string()}))).into_response()
    }
}
impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(e: E) -> Self {
        Self(e.into())
    }
}
type Res<T> = Result<T, AppError>;

#[derive(Deserialize)]
struct TrendQuery {
    source: Option<String>,
    category: Option<String>,
    limit: Option<i64>,
}

async fn index() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

async fn trends(State(st): State<AppState>, Query(q): Query<TrendQuery>) -> Res<impl IntoResponse> {
    let source = q.source.unwrap_or_else(|| "shopee".into());
    let category = q.category.filter(|c| !c.is_empty());
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    Ok(Json(db::latest_trends(&st.pool, &source, category.as_deref(), limit).await?))
}

async fn google_trends(State(st): State<AppState>) -> Res<impl IntoResponse> {
    Ok(Json(db::latest_google_trends(&st.pool, &trends_geo(), 20).await?))
}

async fn status(State(st): State<AppState>) -> Res<impl IntoResponse> {
    let sources: serde_json::Map<String, serde_json::Value> = st
        .collectors
        .iter()
        .map(|c| (c.source().to_string(), json!(if c.is_mock() { "mock" } else { "live" })))
        .collect();
    Ok(Json(json!({"last_run": db::last_run(&st.pool).await?, "now": now_ts(), "sources": sources})))
}

async fn refresh_now(State(st): State<AppState>) -> Res<impl IntoResponse> {
    let n = refresh(&st, "manual").await?;
    Ok(Json(json!({"count": n})))
}

async fn summaries(State(st): State<AppState>) -> Res<impl IntoResponse> {
    Ok(Json(db::list_summaries(&st.pool).await?))
}

async fn summarize_now(State(st): State<AppState>) -> Res<impl IntoResponse> {
    let now = now_ts();
    summary::generate(&st.pool, &wib_date(now), now).await?;
    Ok(Json(json!({"ok": true})))
}

async fn sse_events(State(st): State<AppState>) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let stream = BroadcastStream::new(st.events.subscribe())
        .filter_map(|m| m.ok())
        .map(|data| Ok(Event::default().event("refresh").data(data)));
    Sse::new(stream).keep_alive(KeepAlive::default())
}

/// Isi 24 jam terakhir (per jam) saat database masih kosong agar pertumbuhan bisa dihitung.
async fn backfill(st: &Inner) -> Result<()> {
    if db::snapshot_count(&st.pool).await? > 0 {
        return Ok(());
    }
    println!("Database kosong, backfill 24 jam terakhir...");
    let now = now_ts();
    for h in (1..=24).rev() {
        collect_at(st, now - h * 3600, true).await?;
    }
    Ok(())
}

fn spawn_schedulers(st: AppState) {
    let minutes: u64 = std::env::var("REFRESH_MINUTES").ok().and_then(|v| v.parse().ok()).unwrap_or(15).max(1);
    let s1 = st.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(minutes * 60));
        tick.tick().await; // tick pertama langsung, lewati
        loop {
            tick.tick().await;
            if let Err(e) = refresh(&s1, "auto").await {
                eprintln!("auto refresh gagal: {e}");
            }
        }
    });
    // Rangkuman harian: tiap 00:05 WIB untuk hari sebelumnya.
    tokio::spawn(async move {
        loop {
            let now = Utc::now().with_timezone(&wib());
            let next_day = now.date_naive() + CDuration::days(1);
            let target = wib().from_local_datetime(&next_day.and_hms_opt(0, 5, 0).unwrap()).unwrap();
            let wait = (target - now).to_std().unwrap_or(Duration::from_secs(60));
            tokio::time::sleep(wait).await;
            let ts = now_ts();
            let date = wib_date(ts - 3600);
            if let Err(e) = summary::generate(&st.pool, &date, ts).await {
                eprintln!("rangkuman harian gagal: {e}");
            }
        }
    });
}

#[tokio::main]
async fn main() -> Result<()> {
    let db_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://trend.db".into());
    let addr = std::env::var("BIND").unwrap_or_else(|_| "0.0.0.0:3000".into());
    let pool = db::init(&db_url).await?;
    let (events, _) = broadcast::channel(16);
    let st: AppState = Arc::new(Inner {
        pool,
        events,
        collectors: collector::build_collectors(),
        refresh_lock: Mutex::new(()),
    });

    for c in st.collectors.iter().filter(|c| !c.is_mock()) {
        db::purge_mock(&st.pool, c.source()).await?;
    }
    backfill(&st).await?;
    refresh(&st, "startup").await?;
    let today = wib_date(now_ts());
    if !db::has_summary(&st.pool, &today).await? {
        summary::generate(&st.pool, &today, now_ts()).await?;
    }
    spawn_schedulers(st.clone());

    let app = Router::new()
        .route("/", get(index))
        .route("/api/trends", get(trends))
        .route("/api/google-trends", get(google_trends))
        .route("/api/status", get(status))
        .route("/api/refresh", post(refresh_now))
        .route("/api/summaries", get(summaries))
        .route("/api/summaries/generate", post(summarize_now))
        .route("/api/events", get(sse_events))
        .with_state(st);

    println!("Trend Reader berjalan di http://{addr}");
    axum::serve(tokio::net::TcpListener::bind(&addr).await?, app).await?;
    Ok(())
}
