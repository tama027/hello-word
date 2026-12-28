//! Lapisan pengambilan data trend.
//!
//! Tambahkan sumber data asli (Shopee Affiliate API, TikTok Creative Center /
//! TikTok Shop API) dengan mengimplementasikan trait [`Collector`] lalu
//! mendaftarkannya di [`build_collectors`].

use anyhow::Result;
use async_trait::async_trait;

/// Satu data mentah item pada satu waktu pengambilan.
#[derive(Debug, Clone)]
pub struct RawItem {
    pub source: &'static str,
    pub ext_id: String,
    pub name: String,
    pub category: String,
    pub price: f64,
    /// Jumlah terjual kumulatif (produk) / jumlah penjualan terkait.
    pub sold: i64,
    pub views: i64,
    /// Persentase komisi affiliate.
    pub commission: f64,
    pub rating: f64,
}

#[async_trait]
pub trait Collector: Send + Sync {
    fn source(&self) -> &'static str;
    /// `ts` = unix detik; collector asli boleh mengabaikannya.
    async fn collect(&self, ts: i64) -> Result<Vec<RawItem>>;
    /// true jika data simulasi (bisa di-backfill dengan waktu historis).
    fn is_mock(&self) -> bool {
        false
    }
}

/// Pilih collector asli bila kredensial tersedia, jika tidak pakai mock.
pub fn build_collectors() -> Vec<Box<dyn Collector>> {
    let shopee: Box<dyn Collector> = match crate::shopee::Shopee::from_env() {
        Some(c) => Box::new(c),
        None => Box::new(Mock::new("shopee")),
    };
    let tiktok: Box<dyn Collector> = match crate::apify::Apify::from_env() {
        Some(c) => Box::new(c),
        None => Box::new(Mock::new("tiktok")),
    };
    vec![shopee, tiktok]
}

/// Collector data simulasi deterministik (fungsi dari waktu), sehingga
/// backfill historis dan pertumbuhan harian bisa dihitung.
pub struct Mock {
    source: &'static str,
    catalog: &'static [(&'static str, &'static str, f64, f64, f64)],
}

const SHOPEE: &[(&str, &str, f64, f64, f64)] = &[
    ("Earphone Bluetooth TWS", "Elektronik", 89_000.0, 8.0, 4.7),
    ("Rak Sepatu Susun 4 Tingkat", "Rumah Tangga", 65_000.0, 10.0, 4.6),
    ("Serum Vitamin C 20ml", "Kecantikan", 49_000.0, 12.0, 4.8),
    ("Kaos Oversize Unisex", "Fashion", 55_000.0, 9.0, 4.5),
    ("Tumbler Stainless 1 Liter", "Rumah Tangga", 79_000.0, 7.0, 4.9),
    ("Lampu LED Tidur Sensor", "Rumah Tangga", 35_000.0, 11.0, 4.4),
    ("Case HP Anti Shock", "Aksesoris HP", 25_000.0, 6.0, 4.6),
    ("Sunscreen SPF 50", "Kecantikan", 59_000.0, 13.0, 4.8),
    ("Mouse Wireless Silent", "Elektronik", 69_000.0, 8.0, 4.7),
    ("Celana Kulot Highwaist", "Fashion", 75_000.0, 10.0, 4.5),
    ("Botol Spray Mini Parfum", "Kecantikan", 19_000.0, 14.0, 4.3),
    ("Kabel Charger Fast 65W", "Aksesoris HP", 45_000.0, 7.0, 4.7),
    ("Organizer Kabel Silikon", "Rumah Tangga", 15_000.0, 15.0, 4.4),
    ("Jam Tangan Digital Sporty", "Fashion", 99_000.0, 9.0, 4.6),
];

const TIKTOK: &[(&str, &str, f64, f64, f64)] = &[
    ("Video: Review Skincare Glowing 7 Hari", "Kecantikan", 0.0, 15.0, 4.8),
    ("Video: Unboxing Gadget Murah <100rb", "Elektronik", 0.0, 10.0, 4.6),
    ("Video: Hack Dapur Praktis", "Rumah Tangga", 0.0, 12.0, 4.7),
    ("Video: OOTD Outfit Kerja Budget", "Fashion", 0.0, 11.0, 4.5),
    ("Mini Blender Portable", "Rumah Tangga", 119_000.0, 14.0, 4.7),
    ("Ring Light Tripod HP", "Elektronik", 85_000.0, 12.0, 4.6),
    ("Lip Tint Tahan Lama", "Kecantikan", 39_000.0, 16.0, 4.8),
    ("Tas Selempang Mini", "Fashion", 69_000.0, 10.0, 4.5),
    ("Video: Tips Foto Produk Pakai HP", "Aksesoris HP", 0.0, 9.0, 4.4),
    ("Popsocket Magnetik", "Aksesoris HP", 22_000.0, 13.0, 4.5),
    ("Humidifier Mini Aroma", "Rumah Tangga", 59_000.0, 12.0, 4.6),
    ("Video: Rekomendasi Parfum Viral", "Kecantikan", 0.0, 14.0, 4.7),
];

impl Mock {
    pub fn new(source: &'static str) -> Self {
        let catalog = if source == "shopee" { SHOPEE } else { TIKTOK };
        Self { source, catalog }
    }
}

#[async_trait]
impl Collector for Mock {
    fn source(&self) -> &'static str {
        self.source
    }
    fn is_mock(&self) -> bool {
        true
    }

    async fn collect(&self, ts: i64) -> Result<Vec<RawItem>> {
        let h = (ts - 1_767_225_600) as f64 / 3600.0; // jam sejak 2026-01-01
        let salt = if self.source == "shopee" { 0 } else { 101 };
        Ok(self
            .catalog
            .iter()
            .enumerate()
            .map(|(i, (name, cat, price, comm, rating))| {
                let k = (i + salt) as u64;
                let base = 5_000 + (k * 7_919) % 40_000;
                // Penjualan 30 hari bergelombang: amplitudo & periode berbeda per item,
                // sehingga ada item yang sedang naik dan yang sedang turun.
                let amp = 0.04 + (k % 10) as f64 * 0.025;
                let period = 24.0 + (k % 7) as f64 * 8.0;
                let wave = (h / period + k as f64).sin();
                let sold = (base as f64 * (1.0 + amp * wave) + 3.0 * h.rem_euclid(1000.0)) as i64;
                let views = sold * (12 + (k % 9) as i64);
                RawItem {
                    source: self.source,
                    ext_id: format!("mock-{}-{}", self.source, i),
                    name: name.to_string(),
                    category: cat.to_string(),
                    price: *price,
                    sold,
                    views,
                    commission: *comm,
                    rating: *rating,
                }
            })
            .collect())
    }
}
