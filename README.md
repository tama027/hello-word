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

## Sumber data
Collector dipilih otomatis dari variabel lingkungan; tanpa kredensial dipakai data mock (ditandai "data mock" di tab).

| Sumber | Aktif jika | Keterangan |
|---|---|---|
| Google Trends | selalu (RSS publik, `GOOGLE_TRENDS_GEO`, default `ID`) | Referensi permintaan pencarian |
| Shopee | `SHOPEE_APP_ID` + `SHOPEE_SECRET` | Affiliate Open API resmi, lihat [docs/shopee-setup.md](docs/shopee-setup.md) |
| TikTok | `APIFY_TOKEN` + `APIFY_ACTOR` (+ `APIFY_INPUT`, `APIFY_MIN_INTERVAL_HOURS`=24) | Scraper berbayar Apify untuk TikTok Creative Center. Skema output tiap actor berbeda, sesuaikan pemetaan di [src/apify.rs](src/apify.rs) |

TikTok Creative Center tidak punya API resmi dan memblokir akses langsung dari server, jadi tidak diakses langsung.
Saat sebuah sumber beralih ke data asli, data mock sumber itu dihapus. Pertumbuhan 24 jam baru akurat setelah data asli terkumpul sehari.

## Catatan
Belum ada autentikasi; jangan expose ke internet publik tanpa reverse proxy yang memberi auth. Endpoint `POST` sebaiknya dilindungi.
