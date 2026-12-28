# Trend Reader

Aplikasi web (Rust + SQLite) untuk memantau trend produk/video affiliate **Shopee** dan **TikTok**, dengan refresh realtime dan rangkuman harian.

## Stack
- **Rust**: `axum` (HTTP + SSE), `tokio` (scheduler), `sqlx` (SQLite, mode WAL), `reqwest` (Gemini)
- **SQLite**: satu file `trend.db`, tanpa server database / Redis
- **Frontend**: satu file HTML statis di [static/index.html](static/index.html), disertakan ke binary

## Menjalankan
```bash
cargo run --release
# buka http://localhost:3000
```

Variabel lingkungan (opsional):

| Variabel | Default | Keterangan |
|---|---|---|
| `BIND` | `0.0.0.0:3000` | alamat server |
| `DATABASE_URL` | `sqlite://trend.db` | lokasi database |
| `REFRESH_MINUTES` | `15` | interval auto-refresh |
| `GEMINI_API_KEY` | – | jika diisi, rangkuman ditulis oleh Gemini; jika kosong memakai rangkuman berbasis aturan |
| `GEMINI_MODEL` | `gemini-2.0-flash` | model Gemini |

## Fitur
- Dashboard trend per sumber (Shopee / TikTok), filter kategori, skor trend 0-100 (pertumbuhan 24 jam + komisi + rating)
- Refresh otomatis berkala + tombol refresh manual; browser diperbarui lewat SSE (`/api/events`)
- Rangkuman harian otomatis pukul 00:05 WIB, arsip per tanggal, dan tombol "Buat ulang hari ini"

## API
`GET /api/trends?source=&category=&limit=` · `POST /api/refresh` · `GET /api/status` · `GET /api/events` (SSE) · `GET /api/summaries` · `POST /api/summaries/generate`

## Status data
Saat ini memakai **collector mock** (data simulasi) agar aplikasi langsung berjalan. Untuk data asli, implementasikan trait `Collector` di [src/collector.rs](src/collector.rs) (Shopee Affiliate Open API, TikTok Creative Center / TikTok Shop API) lalu daftarkan di `build_collectors()`. Gunakan API resmi; scraping umumnya melanggar ketentuan layanan.

## Catatan
Belum ada autentikasi; jangan expose ke internet publik tanpa reverse proxy yang memberi auth. Endpoint `POST` sebaiknya dilindungi.
