# Panduan Mengaktifkan Data Shopee (Affiliate Open API)

> Panduan ini ditulis dari dokumentasi publik dan **belum diuji dengan akun asli**.
> Cocokkan nama field dan URL dengan dokumentasi resmi di portal affiliate sebelum dipakai.

## 1. Mendapatkan AppID dan Secret (langkah demi langkah)

Prasyarat: akun Shopee Affiliate Indonesia yang sudah **disetujui** (Anda sudah punya).

1. Login di https://affiliate.shopee.co.id dengan akun affiliate Anda (di komputer, bukan aplikasi HP).
2. Buka halaman **Open API**: https://affiliate.shopee.co.id/open_api (daftar API ada di `/open_api/list`).
   Letak menu di dashboard bisa berubah; jika tidak ketemu, cari menu bernama "Open API" / "API" di sidebar atau menu profil.
3. Jika muncul tombol untuk **mengajukan/mengaktifkan akses** Open API, ajukan dan tunggu disetujui.
   Tanda akun belum punya akses: API membalas error `10035` ("You currently do not have access to the Shopee Affiliate Open API Platform").
4. Setelah akses aktif, di halaman itu akan tampil **AppID** (angka) dan **Secret** (string panjang).
   Salin keduanya. Secret biasanya hanya ditampilkan sekali atau perlu di-generate ulang; simpan di tempat aman.
5. Masukkan ke aplikasi sebagai variabel lingkungan (jangan di-commit, jangan dikirim lewat chat):
   ```bash
   export SHOPEE_APP_ID=<AppID>
   export SHOPEE_SECRET=<Secret>
   cargo run --release
   ```
   Tab Shopee di dashboard akan berganti dari "(data mock)" menjadi "(live)".

### Jika gagal
| Kode error | Arti dan solusi |
|---|---|
| `10020` | Signature/timestamp/credential salah, atau App dinonaktifkan. Cek AppID & Secret, dan pastikan jam server akurat (toleransi ±5 menit). |
| `10030` | Rate limit. Naikkan `REFRESH_MINUTES`. |
| `10031` / `10033` / `10034` | Akses ditolak / akun dibekukan / masuk blacklist. Hubungi dukungan Shopee Affiliate. |
| `10035` | Akun belum punya akses Open API. Ajukan akses (langkah 3). |

## 2. Cara kerja API
- Berbentuk **GraphQL**. Endpoint Indonesia yang diharapkan: `https://open-api.affiliate.shopee.co.id/graphql` (versi Brazil memakai `.com.br`; pastikan URL Indonesia di dokumentasi).
- Setiap request ditandatangani:
  ```
  signature = SHA256_hex( AppID + Timestamp + Payload + Secret )
  Authorization: SHA256 Credential=<AppID>, Timestamp=<unix detik>, Signature=<signature>
  ```
  `Payload` adalah body JSON persis seperti yang dikirim; `Timestamp` harus dalam kisaran 5 menit dari waktu server.

## 3. Query yang relevan untuk trend
Query `productOfferV2` mengembalikan produk beserta komisi, jumlah terjual, dan rating. Contoh:
```graphql
{
  productOfferV2(listType: 0, sortType: 2, page: 1, limit: 50) {
    nodes {
      itemId productName shopName
      price sales ratingStar
      commissionRate offerLink imageUrl
    }
    pageInfo { hasNextPage }
  }
}
```
`listType`: 0 = semua, 2 = top performing. `sortType`: 1 = relevansi, 2 = jumlah terjual, 3 = harga tinggi→rendah, 4 = rendah→tinggi, 5 = komisi tertinggi (dari dokumentasi komunitas yang merujuk dokumen resmi).
Petakan ke `RawItem` di [src/collector.rs](../src/collector.rs):

| Field Shopee | `RawItem` |
|---|---|
| `itemId` | `ext_id` |
| `productName` | `name` |
| (kategori, dari `productCatIds`) | `category` |
| `price` | `price` |
| `sales` | `sold` |
| `commissionRate` (string pecahan, \"0.25\" = 25%) | `commission` (persen, kalikan 100) |
| `ratingStar` | `rating` |

## 4. Yang perlu dibuat di kode
Implementasikan `struct ShopeeCollector` dengan trait `Collector`, kirim request bertanda tangan dengan `reqwest`, lalu daftarkan di `build_collectors()` menggantikan `Mock::new("shopee")` saat `SHOPEE_APP_ID` dan `SHOPEE_SECRET` terisi.
Pertumbuhan 24 jam dihitung otomatis dari selisih `sold` antar snapshot; `sales` Shopee bersifat kumulatif, jadi cocok.

## 5. Catatan
- Hormati rate limit; refresh tiap 15 menit sudah cukup.
- Jangan scraping situs Shopee: melanggar ketentuan dan rawan diblokir.
