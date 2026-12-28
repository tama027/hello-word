# Panduan Mengaktifkan Data Shopee (Affiliate Open API)

> Panduan ini ditulis dari dokumentasi publik dan **belum diuji dengan akun asli**.
> Cocokkan nama field dan URL dengan dokumentasi resmi di portal affiliate sebelum dipakai.

## 1. Daftar dan ambil kredensial
1. Daftar program **Shopee Affiliate Indonesia**: https://affiliate.shopee.co.id dan tunggu akun disetujui.
2. Buka halaman **Open API** di portal affiliate (https://affiliate.shopee.co.id/open_api).
3. Ajukan/aktifkan akses API, lalu catat **AppID** dan **Secret**.
4. Simpan sebagai variabel lingkungan, jangan di-commit:
   ```bash
   export SHOPEE_APP_ID=...
   export SHOPEE_SECRET=...
   ```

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
`listType` dan `sortType` menentukan daftar (mis. terlaris / komisi tertinggi); lihat nilai enum di dokumentasi.
Petakan ke `RawItem` di [src/collector.rs](../src/collector.rs):

| Field Shopee | `RawItem` |
|---|---|
| `itemId` | `ext_id` |
| `productName` | `name` |
| (kategori, dari `productCatIds`) | `category` |
| `price` | `price` |
| `sales` | `sold` |
| `commissionRate` (kemungkinan pecahan, mis. 0.08) | `commission` (persen, kalikan 100) |
| `ratingStar` | `rating` |

## 4. Yang perlu dibuat di kode
Implementasikan `struct ShopeeCollector` dengan trait `Collector`, kirim request bertanda tangan dengan `reqwest`, lalu daftarkan di `build_collectors()` menggantikan `Mock::new("shopee")` saat `SHOPEE_APP_ID` dan `SHOPEE_SECRET` terisi.
Pertumbuhan 24 jam dihitung otomatis dari selisih `sold` antar snapshot; `sales` Shopee bersifat kumulatif, jadi cocok.

## 5. Catatan
- Hormati rate limit; refresh tiap 15 menit sudah cukup.
- Jangan scraping situs Shopee: melanggar ketentuan dan rawan diblokir.
