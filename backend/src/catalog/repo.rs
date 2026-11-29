//! Akses tabel `products`, `categories`, dan `product_batches`.

use crate::error::{AppError, AppResult};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use super::sku;

/// Bentuk produk ke frontend (skema `Product` di `contracts/api.yaml`); kolom ditulis ulang per query karena `query_as!` butuh literal utuh.
#[derive(Debug, Serialize)]
pub struct Product {
    pub id: Uuid,
    pub category_id: Option<Uuid>,
    pub category_name: Option<String>,
    /// Nama identifikasi internal yang dicari pegawai di kasir dan dibaca pengepak; pendek dan cepat dikenali.
    pub name: String,
    /// Judul untuk marketplace; `None` berarti belum diisi dan pemanggil memutuskan apakah jatuh ke `name`.
    pub seo_name: Option<String>,
    /// Selalu hasil rakitan dari merek/jenis/warna/ukuran, tak pernah diketik manual (lihat modul `sku`).
    pub sku: Option<String>,
    pub brand_name: Option<String>,
    pub product_type: Option<String>,
    /// Mutu / kelas ukuran barang, mis. "SP 08", "Super Besar", "B".
    pub variant_grade: Option<String>,
    /// Isi satu pack dalam kg, mis. 2 atau 0,9; `None` berarti belum diisi sehingga kasir selalu memakai harga ecer. Satu SKU berarti satu pack.
    pub variant_size: Option<Decimal>,
    /// Terisi berarti baris ini varian dari produk lain.
    pub parent_id: Option<Uuid>,
    /// Banyaknya varian; induk yang punya varian tak dijual langsung, yang dijual varian-variannya.
    pub variant_count: i64,
    /// Harga ecer per pack: dipakai kasir di toko saat berat baris tak melebihi batas grosir, sekaligus rujukan saat harga kanal belum diisi.
    pub price: Decimal,
    /// Harga grosir per pack; `None` berarti belum diatur sehingga kasir tetap memakai `price`, bukan gratis (migrasi 0022).
    pub price_wholesale: Option<Decimal>,
    /// `None` berarti belum diatur -- bukan gratis. Lihat migrasi 0005.
    pub price_shopee: Option<Decimal>,
    /// Mencakup Tokopedia; keduanya satu kanal sejak akuisisi TikTok.
    pub price_tiktok: Option<Decimal>,
    /// Grosir per kanal marketplace; `None` berarti kasir memakai harga ecer kanal itu (migrasi 0031).
    pub price_shopee_wholesale: Option<Decimal>,
    pub price_tiktok_wholesale: Option<Decimal>,
    /// Batas grosir produk ini (kg) per kanal; `None` berarti kanal itu memakai batas bawaan di pengaturan.
    pub wholesale_threshold_qty: Option<i32>,
    pub wholesale_threshold_qty_shopee: Option<i32>,
    pub wholesale_threshold_qty_tiktok: Option<i32>,
    pub cost_price: Option<Decimal>,
    pub stock_qty: i32,
    pub low_stock_threshold: i32,
    pub image_url: Option<String>,
    /// Kedaluwarsa terdekat hanya dari batch yang masih bersisa, di query yang sama agar daftar bisa menandai tanpa query per baris; batch habis tak ikut supaya peringatan tak menyala selamanya.
    pub nearest_expiry: Option<NaiveDate>,
    pub is_active: bool,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct Category {
    pub id: Uuid,
    pub name: String,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct StockAdjustment {
    pub id: Uuid,
    pub product_id: Uuid,
    pub change_qty: i32,
    pub reason: String,
    pub reference_type: Option<String>,
    pub reference_id: Option<Uuid>,
    pub stock_before: i32,
    pub stock_after: i32,
    pub adjusted_by_user_id: Option<Uuid>,
    /// Alasan pengurangan manual (`rusak`, `kedaluwarsa`, `hilang`, `salah_catat`); kosong untuk perubahan lain dan koreksi lama.
    pub manual_reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// Satu catatan barang masuk: `quantity` isi saat masuk, `remaining_qty` stok sungguhan (sejak migrasi 0011 `products.stock_qty` = jumlah `remaining_qty`, dijaga `stock.rs`).
#[derive(Debug, Serialize)]
pub struct ProductBatch {
    pub id: Uuid,
    pub product_id: Uuid,
    pub batch_number: Option<String>,
    /// Harga beli per batch. Dipakai untuk menghitung laba barang terjual.
    pub purchase_price: Option<Decimal>,
    /// Isi kiriman saat datang. Tidak pernah berubah.
    pub quantity: i32,
    /// Sisa yang belum keluar. Inilah yang dikurangi penjualan.
    pub remaining_qty: i32,
    pub expiry_date: Option<NaiveDate>,
    /// Rak tempat kiriman ini ditaruh; sifat kiriman, bukan barang (sejak migrasi 0016 tiap batch menyebut sendiri).
    pub storage_location: Option<String>,
    pub received_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
}

/// Bagian katalog yang diminta: halaman produk mengurus induk, kasir hanya melihat yang bisa dijual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Semua baris, varian sekalipun.
    Semua,
    /// Hanya produk induk (`parent_id IS NULL`).
    Induk,
    /// Hanya yang bisa dijual: produk tanpa varian dan varian itu sendiri; induk berevarian tak punya harga berlaku sehingga tak boleh muncul di kasir.
    Terjual,
}

impl Scope {
    fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Semua => None,
            Self::Induk => Some("induk"),
            Self::Terjual => Some("terjual"),
        }
    }
}

pub struct ProductFilter {
    pub search: Option<String>,
    pub category_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub scope: Scope,
    pub only_active: bool,
    pub limit: i64,
    pub offset: i64,
}

/// Hasil `list_products`; `approximate` berarti tak ada produk yang memuat semua kata kunci, jadi yang dikembalikan adalah yang paling mirip.
pub struct DaftarProduk {
    pub rows: Vec<Product>,
    pub total: i64,
    pub approximate: bool,
}

/// Ambang skor kemiripan pencarian longgar; di bawah ini hasilnya diukur pada katalog produksi sudah tak berkaitan dengan kueri.
const SKOR_MIRIP_MIN: f64 = 0.3;

pub async fn list_products(pool: &PgPool, filter: &ProductFilter) -> AppResult<DaftarProduk> {
    let (rows, total) = cari_produk(pool, filter, false).await?;
    // Judul SEO tempelan dari marketplace sering memuat kata yang tak ada di data ("express", "990 gram"); daripada kosong, tampilkan yang paling mirip.
    if total == 0 && filter.search.is_some() {
        let (rows, total) = cari_produk(pool, filter, true).await?;
        return Ok(DaftarProduk {
            rows,
            total,
            approximate: true,
        });
    }
    Ok(DaftarProduk {
        rows,
        total,
        approximate: false,
    })
}

async fn cari_produk(
    pool: &PgPool,
    filter: &ProductFilter,
    longgar: bool,
) -> AppResult<(Vec<Product>, i64)> {
    // `$1 IS NULL OR ...` membuat satu query melayani semua kombinasi filter, tanpa merangkai SQL string yang menutup pemeriksaan saat compile.
    let baris = sqlx::query_as!(
        Product,
        r#"
        SELECT
            p.id, p.category_id, c.name AS "category_name?", p.name, p.seo_name, p.sku,
            p.brand_name, p.product_type, p.variant_grade, p.variant_size, p.parent_id,
            (SELECT count(*) FROM products v WHERE v.parent_id = p.id) AS "variant_count!",
            p.price, p.price_wholesale, p.price_shopee, p.price_tiktok,
            p.price_shopee_wholesale, p.price_tiktok_wholesale, p.wholesale_threshold_qty,
            p.wholesale_threshold_qty_shopee, p.wholesale_threshold_qty_tiktok, p.cost_price,
            p.stock_qty, p.low_stock_threshold,
            p.image_url,
            (SELECT min(b.expiry_date) FROM product_batches b
             WHERE b.product_id = p.id AND b.remaining_qty > 0)
                AS "nearest_expiry?",
            p.is_active, p.created_by,
            p.created_at AS "created_at!", p.updated_at AS "updated_at!"
        FROM products p
        LEFT JOIN categories c ON c.id = p.category_id
        -- Rata-rata dua ukuran: `word_similarity` mengangkat nama SEO pendek yang termuat utuh di kueri panjang, `similarity` mengangkat yang mirip keseluruhan.
        CROSS JOIN LATERAL (
            SELECT greatest(
                (word_similarity(p.name, $1) + similarity(p.name, $1)) / 2,
                (word_similarity(coalesce(p.seo_name, ''), $1) + similarity(coalesce(p.seo_name, ''), $1)) / 2,
                (word_similarity(coalesce(p.sku, ''), $1) + similarity(coalesce(p.sku, ''), $1)) / 2
            ) AS nilai
        ) skor
        WHERE ($1::text IS NULL
               OR ($8::bool AND skor.nilai >= $9)
               OR (NOT $8::bool AND NOT EXISTS (
                   SELECT 1 FROM regexp_split_to_table($1, '[^[:alnum:]]+') AS kata
                   WHERE kata <> ''
                     -- `IS NOT TRUE`, bukan `NOT`: seo_name/sku boleh NULL, dan `NOT (NULL)` bernilai NULL sehingga kata yang tak ada tak terhitung hilang dan produk itu cocok dengan pencarian apa pun.
                     AND (p.name ILIKE '%' || kata || '%'
                          OR p.seo_name ILIKE '%' || kata || '%'
                          OR p.sku ILIKE '%' || kata || '%') IS NOT TRUE)))
          AND ($2::uuid IS NULL OR p.category_id = $2)
          AND (NOT $3::bool OR p.is_active)
          AND ($4::uuid IS NULL OR p.parent_id = $4)
          AND ($5::text IS NULL
               OR ($5 = 'induk' AND p.parent_id IS NULL)
               OR ($5 = 'terjual'
                   AND NOT EXISTS (SELECT 1 FROM products v WHERE v.parent_id = p.id)))
        -- Saat mencari, yang paling mirip seluruh kueri naik ke atas (nama SEO tempelan dari marketplace jadi nomor satu); trigram mengabaikan tanda baca.
        ORDER BY CASE WHEN $1::text IS NULL THEN 0 ELSE skor.nilai END DESC,
        -- `p.id` pemutus urutan: nama produk boleh kembar dan tanpanya baris kembar bisa bertukar antar kueri (muncul dua kali di daftar berhalaman).
                 p.name, p.id
        LIMIT $6 OFFSET $7
        "#,
        filter.search.as_deref(),
        filter.category_id,
        filter.only_active,
        filter.parent_id,
        filter.scope.as_str(),
        filter.limit,
        filter.offset,
        longgar,
        SKOR_MIRIP_MIN
    )
    .fetch_all(pool);

    let hitung = sqlx::query_scalar!(
        r#"
        SELECT count(*) AS "count!"
        FROM products p
        -- Rata-rata dua ukuran: `word_similarity` mengangkat nama SEO pendek yang termuat utuh di kueri panjang, `similarity` mengangkat yang mirip keseluruhan.
        CROSS JOIN LATERAL (
            SELECT greatest(
                (word_similarity(p.name, $1) + similarity(p.name, $1)) / 2,
                (word_similarity(coalesce(p.seo_name, ''), $1) + similarity(coalesce(p.seo_name, ''), $1)) / 2,
                (word_similarity(coalesce(p.sku, ''), $1) + similarity(coalesce(p.sku, ''), $1)) / 2
            ) AS nilai
        ) skor
        WHERE ($1::text IS NULL
               OR ($6::bool AND skor.nilai >= $7)
               OR (NOT $6::bool AND NOT EXISTS (
                   SELECT 1 FROM regexp_split_to_table($1, '[^[:alnum:]]+') AS kata
                   WHERE kata <> ''
                     -- `IS NOT TRUE`, bukan `NOT`: seo_name/sku boleh NULL, dan `NOT (NULL)` bernilai NULL sehingga kata yang tak ada tak terhitung hilang dan produk itu cocok dengan pencarian apa pun.
                     AND (p.name ILIKE '%' || kata || '%'
                          OR p.seo_name ILIKE '%' || kata || '%'
                          OR p.sku ILIKE '%' || kata || '%') IS NOT TRUE)))
          AND ($2::uuid IS NULL OR p.category_id = $2)
          AND (NOT $3::bool OR p.is_active)
          AND ($4::uuid IS NULL OR p.parent_id = $4)
          AND ($5::text IS NULL
               OR ($5 = 'induk' AND p.parent_id IS NULL)
               OR ($5 = 'terjual'
                   AND NOT EXISTS (SELECT 1 FROM products v WHERE v.parent_id = p.id)))
        "#,
        filter.search.as_deref(),
        filter.category_id,
        filter.only_active,
        filter.parent_id,
        filter.scope.as_str(),
        longgar,
        SKOR_MIRIP_MIN
    )
    .fetch_one(pool);

    // Dua query independen dijalankan bersamaan agar latensi total sebesar yang terlambat, bukan jumlahnya.
    let (rows, total) = tokio::try_join!(baris, hitung)?;

    Ok((rows, total))
}

pub async fn find_product(pool: &PgPool, id: Uuid) -> AppResult<Option<Product>> {
    let row = sqlx::query_as!(
        Product,
        r#"
        SELECT
            p.id, p.category_id, c.name AS "category_name?", p.name, p.seo_name, p.sku,
            p.brand_name, p.product_type, p.variant_grade, p.variant_size, p.parent_id,
            (SELECT count(*) FROM products v WHERE v.parent_id = p.id) AS "variant_count!",
            p.price, p.price_wholesale, p.price_shopee, p.price_tiktok,
            p.price_shopee_wholesale, p.price_tiktok_wholesale, p.wholesale_threshold_qty,
            p.wholesale_threshold_qty_shopee, p.wholesale_threshold_qty_tiktok, p.cost_price,
            p.stock_qty, p.low_stock_threshold,
            p.image_url,
            (SELECT min(b.expiry_date) FROM product_batches b
             WHERE b.product_id = p.id AND b.remaining_qty > 0)
                AS "nearest_expiry?",
            p.is_active, p.created_by,
            p.created_at AS "created_at!", p.updated_at AS "updated_at!"
        FROM products p
        LEFT JOIN categories c ON c.id = p.category_id
        WHERE p.id = $1
        "#,
        id
    )
    .fetch_optional(pool)
    .await?;

    Ok(row)
}

/// Varian diurutkan menurut sumbu variannya agar urutan tampil selalu sama.
pub async fn list_variants(pool: &PgPool, parent_id: Uuid) -> AppResult<Vec<Product>> {
    let rows = sqlx::query_as!(
        Product,
        r#"
        SELECT
            p.id, p.category_id, c.name AS "category_name?", p.name, p.seo_name, p.sku,
            p.brand_name, p.product_type, p.variant_grade, p.variant_size, p.parent_id,
            (SELECT count(*) FROM products v WHERE v.parent_id = p.id) AS "variant_count!",
            p.price, p.price_wholesale, p.price_shopee, p.price_tiktok,
            p.price_shopee_wholesale, p.price_tiktok_wholesale, p.wholesale_threshold_qty,
            p.wholesale_threshold_qty_shopee, p.wholesale_threshold_qty_tiktok, p.cost_price,
            p.stock_qty, p.low_stock_threshold,
            p.image_url,
            (SELECT min(b.expiry_date) FROM product_batches b
             WHERE b.product_id = p.id AND b.remaining_qty > 0)
                AS "nearest_expiry?",
            p.is_active, p.created_by,
            p.created_at AS "created_at!", p.updated_at AS "updated_at!"
        FROM products p
        LEFT JOIN categories c ON c.id = p.category_id
        WHERE p.parent_id = $1
        ORDER BY p.variant_grade NULLS FIRST, p.variant_size NULLS FIRST, p.name
        "#,
        parent_id
    )
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

pub struct NewProduct {
    pub name: String,
    pub seo_name: Option<String>,
    pub sku: Option<String>,
    pub brand_name: Option<String>,
    pub product_type: Option<String>,
    pub variant_grade: Option<String>,
    pub variant_size: Option<Decimal>,
    pub parent_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    pub price: Decimal,
    pub price_wholesale: Option<Decimal>,
    pub price_shopee: Option<Decimal>,
    pub price_tiktok: Option<Decimal>,
    pub price_shopee_wholesale: Option<Decimal>,
    pub price_tiktok_wholesale: Option<Decimal>,
    pub wholesale_threshold_qty: Option<i32>,
    pub wholesale_threshold_qty_shopee: Option<i32>,
    pub wholesale_threshold_qty_tiktok: Option<i32>,
    pub cost_price: Option<Decimal>,
    pub low_stock_threshold: i32,
    pub image_url: Option<String>,
    /// Endpoint manual selalu mengirim `true` (langsung terbit); impor massal mengontrolnya lewat toggle "terbitkan setelah commit".
    pub is_active: bool,
    pub created_by: Uuid,
}

/// Produk lahir dengan stok nol; stok awal masuk lewat batch (`insert_batch`, `stock::tambah`) agar tak ada butir tanpa baris ledger.
pub async fn insert_product(
    tx: &mut Transaction<'_, Postgres>,
    input: &NewProduct,
) -> AppResult<Uuid> {
    let id = sqlx::query_scalar!(
        r#"
        INSERT INTO products
            (name, seo_name, sku, brand_name, product_type, variant_grade, variant_size,
             parent_id, category_id, price, price_wholesale, price_shopee, price_tiktok,
             price_shopee_wholesale, price_tiktok_wholesale, wholesale_threshold_qty,
             wholesale_threshold_qty_shopee, wholesale_threshold_qty_tiktok,
             cost_price, stock_qty, low_stock_threshold, image_url, is_active, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                $18, $19, 0, $20, $21, $22, $23)
        RETURNING id
        "#,
        input.name,
        input.seo_name,
        input.sku,
        input.brand_name,
        input.product_type,
        input.variant_grade,
        input.variant_size,
        input.parent_id,
        input.category_id,
        input.price,
        input.price_wholesale,
        input.price_shopee,
        input.price_tiktok,
        input.price_shopee_wholesale,
        input.price_tiktok_wholesale,
        input.wholesale_threshold_qty,
        input.wholesale_threshold_qty_shopee,
        input.wholesale_threshold_qty_tiktok,
        input.cost_price,
        input.low_stock_threshold,
        input.image_url,
        input.is_active,
        input.created_by
    )
    .fetch_one(&mut **tx)
    .await?;

    Ok(id)
}

/// `Ubah<T>`: `None` = tak disebut (biarkan), `Some(None)` = sengaja dikosongkan; tanpa pembedaan ini harga Shopee atau warna varian yang salah tak bisa dikembalikan ke kosong.
pub type Ubah<T> = Option<Option<T>>;

/// Deserializer `Ubah<T>` wajib lewat `deserialize_with`: tanpa ini `null` terbaca `None` (biarkan) sehingga permintaan mengosongkan kolom diam-diam jadi no-op.
pub fn ubah_terkirim<'de, D, T>(deserializer: D) -> Result<Ubah<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    Option::deserialize(deserializer).map(Some)
}

fn teks(kolom: &Ubah<String>) -> (bool, Option<&str>) {
    match kolom {
        None => (false, None),
        Some(isi) => (true, isi.as_deref()),
    }
}

fn salinan<T: Copy>(kolom: &Ubah<T>) -> (bool, Option<T>) {
    match kolom {
        None => (false, None),
        Some(isi) => (true, *isi),
    }
}

/// Semua kolom opsional (tak disebut = biarkan); stok tak ikut karena hanya berubah lewat `stock.rs` agar tercatat di ledger.
#[derive(Default)]
pub struct ProductPatch {
    pub name: Option<String>,
    pub seo_name: Ubah<String>,
    /// Selalu hasil rakitan ulang di `routes`, tidak pernah dari pengguna.
    pub sku: Ubah<String>,
    pub brand_name: Ubah<String>,
    pub product_type: Ubah<String>,
    pub variant_grade: Ubah<String>,
    pub variant_size: Ubah<Decimal>,
    pub category_id: Ubah<Uuid>,
    pub price: Option<Decimal>,
    pub price_wholesale: Ubah<Decimal>,
    pub price_shopee: Ubah<Decimal>,
    pub price_tiktok: Ubah<Decimal>,
    pub price_shopee_wholesale: Ubah<Decimal>,
    pub price_tiktok_wholesale: Ubah<Decimal>,
    pub wholesale_threshold_qty: Ubah<i32>,
    pub wholesale_threshold_qty_shopee: Ubah<i32>,
    pub wholesale_threshold_qty_tiktok: Ubah<i32>,
    pub cost_price: Ubah<Decimal>,
    pub low_stock_threshold: Option<i32>,
    pub image_url: Ubah<String>,
    pub is_active: Option<bool>,
}

pub async fn update_product(pool: &PgPool, id: Uuid, patch: &ProductPatch) -> AppResult<bool> {
    let (ubah_seo, seo_name) = teks(&patch.seo_name);
    let (ubah_sku, sku) = teks(&patch.sku);
    let (ubah_merek, brand_name) = teks(&patch.brand_name);
    let (ubah_jenis, product_type) = teks(&patch.product_type);
    let (ubah_warna, variant_grade) = teks(&patch.variant_grade);
    let (ubah_ukuran, variant_size) = salinan(&patch.variant_size);
    let (ubah_grosir, price_wholesale) = salinan(&patch.price_wholesale);
    let (ubah_kategori, category_id) = salinan(&patch.category_id);
    let (ubah_shopee, price_shopee) = salinan(&patch.price_shopee);
    let (ubah_tiktok, price_tiktok) = salinan(&patch.price_tiktok);
    let (ubah_grosir_shopee, price_shopee_wholesale) = salinan(&patch.price_shopee_wholesale);
    let (ubah_grosir_tiktok, price_tiktok_wholesale) = salinan(&patch.price_tiktok_wholesale);
    let (ubah_batas, wholesale_threshold_qty) = salinan(&patch.wholesale_threshold_qty);
    let (ubah_batas_shopee, wholesale_threshold_qty_shopee) =
        salinan(&patch.wholesale_threshold_qty_shopee);
    let (ubah_batas_tiktok, wholesale_threshold_qty_tiktok) =
        salinan(&patch.wholesale_threshold_qty_tiktok);
    let (ubah_modal, cost_price) = salinan(&patch.cost_price);
    let (ubah_gambar, image_url) = teks(&patch.image_url);

    // Kolom NOT NULL memakai COALESCE, sisanya CASE dengan penanda sendiri karena COALESCE tak membedakan "tak disebut" dari "sengaja dikosongkan".
    let hasil = sqlx::query!(
        r#"
        UPDATE products SET
            name                = COALESCE($2, name),
            price               = COALESCE($3, price),
            low_stock_threshold = COALESCE($4, low_stock_threshold),
            is_active           = COALESCE($5, is_active),
            seo_name            = CASE WHEN $6::bool  THEN $7::varchar  ELSE seo_name END,
            sku                 = CASE WHEN $8::bool  THEN $9::varchar  ELSE sku END,
            brand_name          = CASE WHEN $10::bool THEN $11::varchar ELSE brand_name END,
            product_type        = CASE WHEN $12::bool THEN $13::varchar ELSE product_type END,
            variant_grade       = CASE WHEN $14::bool THEN $15::varchar ELSE variant_grade END,
            variant_size        = CASE WHEN $16::bool THEN $17::numeric ELSE variant_size END,
            category_id         = CASE WHEN $18::bool THEN $19::uuid    ELSE category_id END,
            price_shopee        = CASE WHEN $20::bool THEN $21::numeric ELSE price_shopee END,
            price_tiktok        = CASE WHEN $22::bool THEN $23::numeric ELSE price_tiktok END,
            cost_price          = CASE WHEN $24::bool THEN $25::numeric ELSE cost_price END,
            image_url           = CASE WHEN $26::bool THEN $27::varchar ELSE image_url END,
            price_wholesale     = CASE WHEN $28::bool THEN $29::numeric ELSE price_wholesale END,
            price_shopee_wholesale = CASE WHEN $30::bool THEN $31::numeric ELSE price_shopee_wholesale END,
            price_tiktok_wholesale = CASE WHEN $32::bool THEN $33::numeric ELSE price_tiktok_wholesale END,
            wholesale_threshold_qty = CASE WHEN $34::bool THEN $35::int ELSE wholesale_threshold_qty END,
            wholesale_threshold_qty_shopee = CASE WHEN $36::bool THEN $37::int ELSE wholesale_threshold_qty_shopee END,
            wholesale_threshold_qty_tiktok = CASE WHEN $38::bool THEN $39::int ELSE wholesale_threshold_qty_tiktok END,
            updated_at          = now()
        WHERE id = $1
        "#,
        id,
        patch.name.as_deref(),
        patch.price,
        patch.low_stock_threshold,
        patch.is_active,
        ubah_seo,
        seo_name,
        ubah_sku,
        sku,
        ubah_merek,
        brand_name,
        ubah_jenis,
        product_type,
        ubah_warna,
        variant_grade,
        ubah_ukuran,
        variant_size,
        ubah_kategori,
        category_id,
        ubah_shopee,
        price_shopee,
        ubah_tiktok,
        price_tiktok,
        ubah_modal,
        cost_price,
        ubah_gambar,
        image_url,
        ubah_grosir,
        price_wholesale,
        ubah_grosir_shopee,
        price_shopee_wholesale,
        ubah_grosir_tiktok,
        price_tiktok_wholesale,
        ubah_batas,
        wholesale_threshold_qty,
        ubah_batas_shopee,
        wholesale_threshold_qty_shopee,
        ubah_batas_tiktok,
        wholesale_threshold_qty_tiktok
    )
    .execute(pool)
    .await?;

    Ok(hasil.rows_affected() > 0)
}

/// Memastikan SKU belum dipakai produk lain; tanpa akhiran pembeda otomatis, produk kedua dengan atribut sama ditolak karena `-2` tak memberi tahu bedanya dan melewati batas 12 karakter.
pub async fn sku_harus_bebas(pool: &PgPool, sku: &str, kecuali: Option<Uuid>) -> AppResult<()> {
    if sku_dipakai(pool, sku, kecuali).await? {
        return Err(AppError::conflict(format!(
            "SKU \"{sku}\" sudah dipakai produk lain. \
             Bedakan jenis produk, grade, merek, atau ukurannya."
        )));
    }

    Ok(())
}

pub async fn sku_dipakai(pool: &PgPool, sku: &str, kecuali: Option<Uuid>) -> AppResult<bool> {
    let ada = sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM products WHERE sku = $1 AND ($2::uuid IS NULL OR id <> $2)) AS "ada!""#,
        sku,
        kecuali
    )
    .fetch_one(pool)
    .await?;

    Ok(ada)
}

pub async fn category_ada(pool: &PgPool, id: Uuid) -> AppResult<bool> {
    let ada = sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM categories WHERE id = $1) AS "ada!""#,
        id
    )
    .fetch_one(pool)
    .await?;

    Ok(ada)
}

/// Penahan hapus produk; `None` berarti produk belum menyentuh apa pun dan aman dibuang.
pub async fn penahan_hapus(
    pool: &PgPool,
    id: Uuid,
    abaikan_varian: bool,
) -> AppResult<Option<&'static str>> {
    let row = sqlx::query!(
        r#"
        SELECT
            EXISTS(SELECT 1 FROM products WHERE parent_id = $1)              AS "varian!",
            EXISTS(SELECT 1 FROM ticket_items WHERE product_id = $1)         AS "tiket!",
            EXISTS(SELECT 1 FROM external_order_items WHERE product_id = $1) AS "pesanan!",
            EXISTS(SELECT 1 FROM channel_listings WHERE product_id = $1)     AS "listing!",
            EXISTS(SELECT 1 FROM shopping_list_items WHERE product_id = $1)  AS "belanja!",
            EXISTS(SELECT 1 FROM transaction_items WHERE product_id = $1)    AS "kasir!",
            EXISTS(SELECT 1 FROM products WHERE id = $1 AND stock_qty > 0)   AS "stok!"
        "#,
        id
    )
    .fetch_one(pool)
    .await?;

    Ok(if row.varian && !abaikan_varian {
        Some("masih punya varian")
    } else if row.tiket {
        Some("tercatat di tugas packing")
    } else if row.pesanan {
        Some("tercatat di pesanan marketplace")
    } else if row.listing {
        Some("terhubung ke listing marketplace")
    } else if row.belanja {
        Some("ada di daftar belanja")
    } else if row.kasir {
        Some("pernah terjual di kasir")
    } else if row.stok {
        Some("masih punya stok")
    } else {
        None
    })
}

/// Penahan koreksi SKU lebih longgar dari `penahan_hapus`: hanya listing marketplace yang mengunci, riwayat penjualan/tiket dan varian tidak.
pub async fn penahan_ubah_sku(pool: &PgPool, id: Uuid) -> AppResult<Option<&'static str>> {
    let row = sqlx::query!(
        r#"
        SELECT EXISTS(SELECT 1 FROM channel_listings WHERE product_id = $1) AS "listing!"
        "#,
        id
    )
    .fetch_one(pool)
    .await?;

    Ok(if row.listing {
        Some("terhubung ke listing marketplace")
    } else {
        None
    })
}

#[derive(Debug, Clone)]
pub struct ProdukTerkunci {
    pub id: Uuid,
    pub name: String,
    pub seo_name: Option<String>,
    pub parent_id: Option<Uuid>,
    pub stock_qty: i32,
    pub jumlah_varian: i64,
}

/// Mengunci baris produk berurutan `id` agar tautkan/lepas dua permintaan paralel tak saling menyalip.
pub async fn kunci_produk(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
) -> AppResult<Vec<ProdukTerkunci>> {
    let rows = sqlx::query_as!(
        ProdukTerkunci,
        r#"
        SELECT p.id, p.name, p.seo_name, p.parent_id, p.stock_qty,
               (SELECT count(*) FROM products v WHERE v.parent_id = p.id) AS "jumlah_varian!"
        FROM products p
        WHERE p.id = ANY($1)
        ORDER BY p.id
        FOR UPDATE OF p
        "#,
        ids
    )
    .fetch_all(&mut **tx)
    .await?;

    Ok(rows)
}

#[derive(Debug, Clone)]
pub struct SaudaraVarian {
    pub id: Uuid,
    pub name: String,
    pub seo_name: Option<String>,
}

pub async fn varian_saudara<'e>(
    db: impl sqlx::PgExecutor<'e>,
    parent_id: Uuid,
) -> AppResult<Vec<SaudaraVarian>> {
    let rows = sqlx::query_as!(
        SaudaraVarian,
        "SELECT id, name, seo_name FROM products WHERE parent_id = $1 ORDER BY name, id",
        parent_id
    )
    .fetch_all(db)
    .await?;

    Ok(rows)
}

/// Penahan menjadikan produk sebagai induk: hanya yang masih berjalan; riwayat penjualan tak menghalangi.
pub async fn penahan_jadi_induk<'e>(
    db: impl sqlx::PgExecutor<'e>,
    id: Uuid,
) -> AppResult<Option<&'static str>> {
    let row = sqlx::query!(
        r#"
        SELECT
            EXISTS(SELECT 1 FROM ticket_items ti JOIN tickets t ON t.id = ti.ticket_id
                   WHERE ti.product_id = $1 AND t.status <> 'handed_over')   AS "tiket!",
            EXISTS(SELECT 1 FROM external_order_items i JOIN external_orders o ON o.id = i.external_order_id
                   WHERE i.product_id = $1 AND o.status IN ('new', 'processing')) AS "pesanan!",
            EXISTS(SELECT 1 FROM channel_listings WHERE product_id = $1)      AS "listing!"
        "#,
        id
    )
    .fetch_one(db)
    .await?;

    Ok(if row.tiket {
        Some("masih ada di tugas packing yang belum selesai")
    } else if row.pesanan {
        Some("masih ada di pesanan marketplace yang belum dikirim")
    } else if row.listing {
        Some("terhubung ke listing marketplace")
    } else {
        None
    })
}

/// `false` berarti calon sudah berubah sejak dikunci (race) dan pemanggil wajib membatalkan.
pub async fn pasang_induk(
    tx: &mut Transaction<'_, Postgres>,
    parent_id: Uuid,
    variant_id: Uuid,
) -> AppResult<bool> {
    let hasil = sqlx::query!(
        r#"
        UPDATE products SET parent_id = $1, updated_at = now()
        WHERE id = $2 AND id <> $1 AND parent_id IS NULL
          AND NOT EXISTS(SELECT 1 FROM products v WHERE v.parent_id = $2)
        "#,
        parent_id,
        variant_id
    )
    .execute(&mut **tx)
    .await?;

    Ok(hasil.rows_affected() > 0)
}

pub async fn lepas_induk(
    tx: &mut Transaction<'_, Postgres>,
    parent_id: Uuid,
    variant_id: Uuid,
) -> AppResult<bool> {
    let hasil = sqlx::query!(
        "UPDATE products SET parent_id = NULL, updated_at = now() WHERE id = $2 AND parent_id = $1",
        parent_id,
        variant_id
    )
    .execute(&mut **tx)
    .await?;

    Ok(hasil.rows_affected() > 0)
}

/// Menghapus produk beserta batch dan ledger stoknya; varian induk dilepas lebih dulu; pemanggil wajib memeriksa `penahan_hapus` dulu, karena produk yang pernah terjual tak boleh kehilangan jejaknya.
pub async fn delete_product(pool: &PgPool, id: Uuid) -> AppResult<bool> {
    let mut tx = pool.begin().await?;

    sqlx::query!(
        "UPDATE products SET parent_id = NULL, updated_at = now() WHERE parent_id = $1",
        id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!("DELETE FROM product_batches WHERE product_id = $1", id)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM stock_adjustments WHERE product_id = $1", id)
        .execute(&mut *tx)
        .await?;

    let hasil = sqlx::query!("DELETE FROM products WHERE id = $1", id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(hasil.rows_affected() > 0)
}

// --- Batch barang masuk ---

pub async fn list_batches(pool: &PgPool, product_id: Uuid) -> AppResult<Vec<ProductBatch>> {
    let rows = sqlx::query_as!(
        ProductBatch,
        r#"
        SELECT id, product_id, batch_number, purchase_price, quantity, remaining_qty,
               expiry_date, storage_location, received_at AS "received_at!", created_by
        FROM product_batches
        WHERE product_id = $1
        ORDER BY expiry_date NULLS LAST, received_at DESC
        "#,
        product_id
    )
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

pub struct NewBatch {
    pub product_id: Uuid,
    pub batch_number: Option<String>,
    pub purchase_price: Option<Decimal>,
    pub quantity: i32,
    pub expiry_date: Option<NaiveDate>,
    pub storage_location: Option<String>,
    pub created_by: Uuid,
}

/// Mencatat satu batch; stok ditambah pemanggil lewat `stock.rs` di transaksi yang sama, dan `remaining_qty` mulai nol agar hanya `stock.rs` yang menulis angka itu.
pub async fn insert_batch(tx: &mut Transaction<'_, Postgres>, input: &NewBatch) -> AppResult<Uuid> {
    let id = sqlx::query_scalar!(
        r#"
        INSERT INTO product_batches
            (product_id, batch_number, purchase_price, quantity, remaining_qty, expiry_date,
             storage_location, created_by)
        VALUES ($1, $2, $3, $4, 0, $5, $6, $7)
        RETURNING id
        "#,
        input.product_id,
        input.batch_number,
        input.purchase_price,
        input.quantity,
        input.expiry_date,
        input.storage_location,
        input.created_by
    )
    .fetch_one(&mut **tx)
    .await?;

    Ok(id)
}

/// Seluruh batch bersisa produk yang bisa dijual, dibaca sekali per halaman kasir; urutannya sama persis dengan FEFO di `stock.rs` agar pilihan teratas di layar = yang diambil otomatis.
pub async fn list_batches_tersedia(pool: &PgPool) -> AppResult<Vec<ProductBatch>> {
    let rows = sqlx::query_as!(
        ProductBatch,
        r#"
        SELECT b.id, b.product_id, b.batch_number, b.purchase_price, b.quantity, b.remaining_qty,
               b.expiry_date, b.storage_location, b.received_at AS "received_at!", b.created_by
        FROM product_batches b
        JOIN products p ON p.id = b.product_id
        WHERE b.remaining_qty > 0
          AND p.is_active
          AND NOT EXISTS (SELECT 1 FROM products v WHERE v.parent_id = p.id)
        ORDER BY b.product_id, b.expiry_date NULLS LAST, b.received_at, b.id
        "#
    )
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

/// Dibaca di transaksi penghapusan; jumlahnya dipakai menarik kembali stok yang dulu ditambahkan batch ini.
pub async fn find_batch(
    tx: &mut Transaction<'_, Postgres>,
    product_id: Uuid,
    id: Uuid,
) -> AppResult<Option<ProductBatch>> {
    let row = sqlx::query_as!(
        ProductBatch,
        r#"
        SELECT id, product_id, batch_number, purchase_price, quantity, remaining_qty,
               expiry_date, storage_location, received_at AS "received_at!", created_by
        FROM product_batches
        WHERE id = $1 AND product_id = $2
        "#,
        id,
        product_id
    )
    .fetch_optional(&mut **tx)
    .await?;

    Ok(row)
}

/// Sama dengan `find_batch`, tetapi baris dikunci agar penjualan di antaranya menunggu transaksi ini.
pub async fn kunci_batch(
    tx: &mut Transaction<'_, Postgres>,
    product_id: Uuid,
    id: Uuid,
) -> AppResult<Option<ProductBatch>> {
    let row = sqlx::query_as!(
        ProductBatch,
        r#"
        SELECT id, product_id, batch_number, purchase_price, quantity, remaining_qty,
               expiry_date, storage_location, received_at AS "received_at!", created_by
        FROM product_batches
        WHERE id = $1 AND product_id = $2
        FOR UPDATE
        "#,
        id,
        product_id
    )
    .fetch_optional(&mut **tx)
    .await?;

    Ok(row)
}

/// Kolom batch yang boleh dikoreksi (harga beli, kedaluwarsa, rak), semuanya `Ubah`; `quantity` tak ada karena menggerakkan stok.
#[derive(Default)]
pub struct BatchPatch {
    pub purchase_price: Ubah<Decimal>,
    pub expiry_date: Ubah<NaiveDate>,
    pub storage_location: Ubah<String>,
}

/// Mengoreksi batch: harga beli (batch sebelum migrasi 0014 tak punya), kedaluwarsa (menentukan FEFO dan peringatan merah), dan rak (barang memang dipindah); tak ada butir stok yang berpindah.
pub async fn update_batch(
    pool: &PgPool,
    product_id: Uuid,
    id: Uuid,
    patch: &BatchPatch,
) -> AppResult<bool> {
    let (ubah_harga, purchase_price) = salinan(&patch.purchase_price);
    let (ubah_exp, expiry_date) = salinan(&patch.expiry_date);
    let (ubah_lokasi, storage_location) = teks(&patch.storage_location);

    let hasil = sqlx::query!(
        r#"
        UPDATE product_batches SET
            purchase_price   = CASE WHEN $3::bool THEN $4::numeric ELSE purchase_price END,
            expiry_date      = CASE WHEN $5::bool THEN $6::date    ELSE expiry_date END,
            storage_location = CASE WHEN $7::bool THEN $8::varchar ELSE storage_location END
        WHERE id = $1 AND product_id = $2
        "#,
        id,
        product_id,
        ubah_harga,
        purchase_price,
        ubah_exp,
        expiry_date,
        ubah_lokasi,
        storage_location
    )
    .execute(pool)
    .await?;

    Ok(hasil.rows_affected() > 0)
}

pub async fn delete_batch(tx: &mut Transaction<'_, Postgres>, id: Uuid) -> AppResult<()> {
    sqlx::query!("DELETE FROM product_batches WHERE id = $1", id)
        .execute(&mut **tx)
        .await?;

    Ok(())
}

// --- Kategori dan ledger stok ---

pub async fn list_categories(pool: &PgPool) -> AppResult<Vec<Category>> {
    let rows = sqlx::query_as!(
        Category,
        r#"SELECT id, name, created_by, created_at AS "created_at!" FROM categories ORDER BY name"#
    )
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

pub async fn insert_category(pool: &PgPool, name: &str, created_by: Uuid) -> AppResult<Category> {
    let row = sqlx::query_as!(
        Category,
        r#"
        INSERT INTO categories (name, created_by)
        VALUES ($1, $2)
        RETURNING id, name, created_by, created_at AS "created_at!"
        "#,
        name,
        created_by
    )
    .fetch_one(pool)
    .await?;

    Ok(row)
}

pub async fn category_nama_dipakai(pool: &PgPool, name: &str) -> AppResult<bool> {
    let ada = sqlx::query_scalar!(
        r#"SELECT EXISTS(SELECT 1 FROM categories WHERE lower(name) = lower($1)) AS "ada!""#,
        name
    )
    .fetch_one(pool)
    .await?;

    Ok(ada)
}

pub async fn list_stock_adjustments(
    pool: &PgPool,
    product_id: Uuid,
    limit: i64,
) -> AppResult<Vec<StockAdjustment>> {
    let rows = sqlx::query_as!(
        StockAdjustment,
        r#"
        SELECT id, product_id, change_qty, reason, reference_type, reference_id,
               stock_before, stock_after, adjusted_by_user_id, manual_reason,
               created_at AS "created_at!"
        FROM stock_adjustments
        WHERE product_id = $1
        ORDER BY created_at DESC, id DESC
        LIMIT $2
        "#,
        product_id,
        limit
    )
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

// --- Kamus kode SKU ---

/// Satu entri kamus seperti yang dilihat frontend.
#[derive(Debug, Serialize)]
pub struct SkuCode {
    pub id: Uuid,
    /// `jenis`, `grade`, `merek`, atau `ukuran`.
    pub kind: String,
    /// Nilai atribut apa adanya, mis. "SP 08".
    pub source: String,
    pub code: String,
}

/// Isi kamus dirakit jadi bentuk `catalog::sku`, dibaca sekali per perakitan; baris `kind` tak dikenal dilewati agar satu baris rusak tak menghentikan pembuatan produk.
pub async fn kamus_sku(pool: &PgPool) -> AppResult<sku::Kamus> {
    let rows = sqlx::query!(r#"SELECT kind, source, code FROM sku_codes"#)
        .fetch_all(pool)
        .await?;

    let entri = rows.into_iter().filter_map(|r| {
        let bagian = sku::Bagian::parse(&r.kind).or_else(|| {
            tracing::error!(kind = %r.kind, "bagian kamus SKU tidak dikenal");
            None
        })?;
        Some((bagian, r.source, r.code))
    });

    Ok(sku::Kamus::baru(entri))
}

pub async fn list_sku_codes(pool: &PgPool) -> AppResult<Vec<SkuCode>> {
    let rows = sqlx::query_as!(
        SkuCode,
        r#"
        SELECT id, kind, source, code
        FROM sku_codes
        ORDER BY kind, source
        "#
    )
    .fetch_all(pool)
    .await?;

    Ok(rows)
}

/// `source_key` diturunkan dari `source` lewat aturan yang sama dengan pencarian (`sku::kunci`), tak diterima dari pemanggil, agar entri tersimpan selalu ditemukan.
pub async fn insert_sku_code(
    pool: &PgPool,
    kind: sku::Bagian,
    source: &str,
    code: &str,
    created_by: Uuid,
) -> AppResult<SkuCode> {
    let source_key = sku::kunci(source);

    let row = sqlx::query_as!(
        SkuCode,
        r#"
        INSERT INTO sku_codes (kind, source, source_key, code, created_by)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (kind, source_key) DO UPDATE
            SET source = EXCLUDED.source,
                code = EXCLUDED.code,
                updated_at = CURRENT_TIMESTAMP
        RETURNING id, kind, source, code
        "#,
        kind.as_str(),
        source.trim(),
        source_key,
        code,
        created_by
    )
    .fetch_one(pool)
    .await?;

    Ok(row)
}

pub async fn delete_sku_code(pool: &PgPool, id: Uuid) -> AppResult<bool> {
    let hasil = sqlx::query!(r#"DELETE FROM sku_codes WHERE id = $1"#, id)
        .execute(pool)
        .await?;

    Ok(hasil.rows_affected() > 0)
}
