//! Logika buat/sunting produk dipakai bersama handler HTTP dan commit impor massal, agar impor memakai aturan SAMA (SKU, validasi harga/kategori, batch awal via ledger), bukan INSERT langsung.

use super::repo::{self, NewBatch, NewProduct, Product, ProdukTerkunci, SaudaraVarian};
use super::sku;
use super::variasi::kunci_variasi;
use crate::error::{AppError, AppResult};
use crate::stock::{self, StockLine, StockReason};
use crate::AppState;
use chrono::NaiveDate;
use rust_decimal::Decimal;

// `ProductPatch` didefinisikan di `repo` (privat ke `catalog`) dan diekspor ulang di sini untuk impor massal, satu-satunya pintu keluar `catalog::service`.
pub(crate) use super::repo::ProductPatch;
use uuid::Uuid;

pub struct CreateProductInput {
    pub name: String,
    pub seo_name: Option<String>,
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
    pub is_active: bool,
    pub low_stock_threshold: Option<i32>,
    pub image_url: Option<String>,
    pub stock_qty: i32,
    pub purchase_price: Option<Decimal>,
    pub batch_number: Option<String>,
    pub expiry_date: Option<NaiveDate>,
    pub storage_location: Option<String>,
}

/// Membuat produk: rakit SKU, simpan, dan catat batch awal bila ada stok, semua satu transaksi (dipakai `routes::create_product` dan commit impor).
pub(crate) async fn create_product(
    state: &AppState,
    created_by: Uuid,
    input: CreateProductInput,
) -> AppResult<Uuid> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Nama produk wajib diisi."));
    }
    periksa_harga(&DaftarHarga {
        price: input.price,
        price_wholesale: input.price_wholesale,
        price_shopee: input.price_shopee,
        price_shopee_wholesale: input.price_shopee_wholesale,
        price_tiktok: input.price_tiktok,
        price_tiktok_wholesale: input.price_tiktok_wholesale,
    })?;
    periksa_ukuran(input.variant_size)?;
    periksa_batas_grosir(input.wholesale_threshold_qty)?;
    periksa_batas_grosir(input.wholesale_threshold_qty_shopee)?;
    periksa_batas_grosir(input.wholesale_threshold_qty_tiktok)?;
    if input.stock_qty < 0 {
        return Err(AppError::bad_request("Stok awal tidak boleh negatif."));
    }

    if let Some(category_id) = input.category_id {
        if !repo::category_ada(&state.pool, category_id).await? {
            return Err(AppError::bad_request("Kategori tidak ditemukan."));
        }
    }

    let brand_name = bersihkan(input.brand_name);
    let product_type = bersihkan(input.product_type);
    let variant_grade = bersihkan(input.variant_grade);
    let variant_size = input.variant_size;

    let sku = rakit_sku(
        state,
        &brand_name,
        &product_type,
        &variant_grade,
        variant_size,
    )
    .await?;

    let batch_number = bersihkan(input.batch_number);

    // Produk, batch pertama, dan baris ledger satu transaksi: produk tanpa stok awal akan tampil habis padahal barangnya ada.
    let mut tx = state.pool.begin().await?;

    let seo_name = bersihkan(input.seo_name);

    // Varian menempel pada induk yang bukan varian (katalog bertingkat tak masuk akal di kasir maupun marketplace), dikunci di tx yang sama dengan penyisipan agar tautan tak balapan.
    if let Some(parent_id) = input.parent_id {
        let induk = kunci_produk_tunggal(&mut tx, parent_id).await?;
        if induk.parent_id.is_some() {
            return Err(AppError::bad_request(
                "Varian tidak bisa punya varian lagi.",
            ));
        }
        if induk.jumlah_varian == 0 {
            periksa_jadi_induk(&induk)?;
            if let Some(penahan) = repo::penahan_jadi_induk(&mut *tx, parent_id).await? {
                return Err(penahan_induk_galat(&induk.name, penahan));
            }
        }
        let saudara = repo::varian_saudara(&mut *tx, parent_id).await?;
        let calon = ProdukTerkunci {
            id: Uuid::nil(),
            name: name.to_string(),
            seo_name: seo_name.clone(),
            parent_id: Some(parent_id),
            stock_qty: 0,
            jumlah_varian: 0,
        };
        periksa_teks_variasi(&[&calon], &saudara)?;
    }

    let id = repo::insert_product(
        &mut tx,
        &NewProduct {
            name: name.to_string(),
            seo_name,
            sku: Some(sku),
            brand_name,
            product_type,
            variant_grade,
            variant_size,
            parent_id: input.parent_id,
            category_id: input.category_id,
            price: input.price,
            price_wholesale: input.price_wholesale,
            price_shopee: input.price_shopee,
            price_tiktok: input.price_tiktok,
            price_shopee_wholesale: input.price_shopee_wholesale,
            price_tiktok_wholesale: input.price_tiktok_wholesale,
            wholesale_threshold_qty: input.wholesale_threshold_qty,
            wholesale_threshold_qty_shopee: input.wholesale_threshold_qty_shopee,
            wholesale_threshold_qty_tiktok: input.wholesale_threshold_qty_tiktok,
            cost_price: input.cost_price,
            is_active: input.is_active,
            low_stock_threshold: input.low_stock_threshold.unwrap_or(5),
            image_url: bersihkan(input.image_url),
            created_by,
        },
    )
    .await?;

    if input.stock_qty > 0 {
        catat_batch(
            &mut tx,
            &NewBatch {
                product_id: id,
                batch_number,
                purchase_price: input.purchase_price,
                quantity: input.stock_qty,
                expiry_date: input.expiry_date,
                storage_location: bersihkan(input.storage_location),
                created_by,
            },
        )
        .await?;
    }

    tx.commit().await?;
    Ok(id)
}

/// Menyunting produk; `patch` harus lengkap, dan `koreksi_sku` tak dipanggil dari sini karena impor tak pernah menyentuh SKU produk yang ada.
pub(crate) async fn update_product(
    state: &AppState,
    id: Uuid,
    patch: ProductPatch,
) -> AppResult<bool> {
    let sekarang = ambil_produk(state, id).await?;

    // Kolom yang tak disebut dinilai dengan nilai tersimpannya, karena grosir dibandingkan dengan ecer kanal yang sama.
    periksa_harga(&DaftarHarga {
        price: patch.price.unwrap_or(sekarang.price),
        price_wholesale: patch.price_wholesale.unwrap_or(sekarang.price_wholesale),
        price_shopee: patch.price_shopee.unwrap_or(sekarang.price_shopee),
        price_shopee_wholesale: patch
            .price_shopee_wholesale
            .unwrap_or(sekarang.price_shopee_wholesale),
        price_tiktok: patch.price_tiktok.unwrap_or(sekarang.price_tiktok),
        price_tiktok_wholesale: patch
            .price_tiktok_wholesale
            .unwrap_or(sekarang.price_tiktok_wholesale),
    })?;
    periksa_ukuran(patch.variant_size.flatten())?;
    periksa_batas_grosir(patch.wholesale_threshold_qty.flatten())?;
    periksa_batas_grosir(patch.wholesale_threshold_qty_shopee.flatten())?;
    periksa_batas_grosir(patch.wholesale_threshold_qty_tiktok.flatten())?;

    if let Some(Some(category_id)) = patch.category_id {
        if !repo::category_ada(&state.pool, category_id).await? {
            return Err(AppError::bad_request("Kategori tidak ditemukan."));
        }
    }

    // Nama SEO varian adalah teks variasi Shopee, jadi hanya dicek bila kuncinya benar-benar berubah agar data lama yang bentrok tak memblokir sunting lain.
    if let (Some(induk_id), Some(seo_baru)) = (sekarang.parent_id, patch.seo_name.as_ref()) {
        let seo_baru = seo_baru.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let kunci_baru = kunci_variasi(seo_baru.unwrap_or(""));
        let kunci_lama = kunci_variasi(sekarang.seo_name.as_deref().unwrap_or(""));
        if kunci_baru != kunci_lama {
            if kunci_baru.is_empty() {
                return Err(AppError::bad_request(
                    "Nama SEO varian tidak boleh dikosongkan karena dipakai sebagai teks variasi Shopee.",
                ));
            }
            let saudara: Vec<SaudaraVarian> = repo::varian_saudara(&state.pool, induk_id)
                .await?
                .into_iter()
                .filter(|s| s.id != id)
                .collect();
            let calon = ProdukTerkunci {
                id,
                name: patch.name.clone().unwrap_or(sekarang.name.clone()),
                seo_name: seo_baru.map(str::to_string),
                parent_id: Some(induk_id),
                stock_qty: sekarang.stock_qty,
                jumlah_varian: 0,
            };
            periksa_teks_variasi(&[&calon], &saudara)?;
        }
    }

    repo::update_product(&state.pool, id, &patch).await
}

pub struct BuatIndukInput {
    pub name: String,
    pub seo_name: Option<String>,
    pub category_id: Option<Uuid>,
    pub product_type: Option<String>,
    pub sku: String,
    pub variant_ids: Vec<Uuid>,
}

pub(crate) const VARIAN_MAKS_SEKALI: usize = 50;

/// Membuat induk Shopee kosong lalu menautkan varian, satu transaksi: induk tanpa anak tak pernah tersimpan.
pub(crate) async fn buat_induk(
    state: &AppState,
    created_by: Uuid,
    input: BuatIndukInput,
) -> AppResult<Uuid> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Nama produk induk wajib diisi."));
    }
    let sku = sku::normalkan(&input.sku).map_err(|err| AppError::bad_request(err.to_string()))?;
    if repo::sku_dipakai(&state.pool, &sku, None).await? {
        return Err(AppError::conflict(format!(
            "SKU \"{sku}\" sudah dipakai produk lain. Bila SKU ini milik produk yang ingin dijadikan induk, buka produk itu lalu tautkan variannya di sana."
        )));
    }
    let variant_ids = rapikan_variant_ids(input.variant_ids)?;
    if let Some(category_id) = input.category_id {
        if !repo::category_ada(&state.pool, category_id).await? {
            return Err(AppError::bad_request("Kategori tidak ditemukan."));
        }
    }

    let mut tx = state.pool.begin().await?;
    let id = repo::insert_product(
        &mut tx,
        &NewProduct {
            name: name.to_string(),
            seo_name: bersihkan(input.seo_name),
            sku: Some(sku),
            brand_name: None,
            product_type: bersihkan(input.product_type),
            variant_grade: None,
            variant_size: None,
            parent_id: None,
            category_id: input.category_id,
            price: Decimal::ZERO,
            price_wholesale: None,
            price_shopee: None,
            price_tiktok: None,
            price_shopee_wholesale: None,
            price_tiktok_wholesale: None,
            wholesale_threshold_qty: None,
            wholesale_threshold_qty_shopee: None,
            wholesale_threshold_qty_tiktok: None,
            cost_price: None,
            is_active: true,
            low_stock_threshold: 5,
            image_url: None,
            created_by,
        },
    )
    .await?;

    let terkunci = repo::kunci_produk(&mut tx, &variant_ids).await?;
    let calon = urutkan_calon(&variant_ids, &terkunci)?;
    for c in &calon {
        periksa_calon(id, c)?;
    }
    periksa_teks_variasi(&calon, &[])?;
    for c in &calon {
        pasang(&mut tx, id, c).await?;
    }

    tx.commit().await?;
    Ok(id)
}

/// Menautkan produk yang ada sebagai varian; produk tanpa varian menjadi induk lewat sini (R2).
pub(crate) async fn tautkan_varian(
    state: &AppState,
    parent_id: Uuid,
    variant_ids: Vec<Uuid>,
) -> AppResult<()> {
    let variant_ids = rapikan_variant_ids(variant_ids)?;
    if variant_ids.contains(&parent_id) {
        return Err(AppError::bad_request(
            "Produk tidak bisa menjadi varian dirinya sendiri.",
        ));
    }

    let mut tx = state.pool.begin().await?;
    let mut semua = variant_ids.clone();
    semua.push(parent_id);
    let terkunci = repo::kunci_produk(&mut tx, &semua).await?;

    let induk = terkunci
        .iter()
        .find(|p| p.id == parent_id)
        .ok_or_else(|| AppError::not_found("Produk tidak ditemukan."))?
        .clone();
    let calon_terkunci: Vec<ProdukTerkunci> =
        terkunci.into_iter().filter(|p| p.id != parent_id).collect();
    let calon = urutkan_calon(&variant_ids, &calon_terkunci)?;

    if induk.jumlah_varian == 0 {
        periksa_jadi_induk(&induk)?;
        if let Some(penahan) = repo::penahan_jadi_induk(&mut *tx, parent_id).await? {
            return Err(penahan_induk_galat(&induk.name, penahan));
        }
    }

    for c in &calon {
        periksa_calon(parent_id, c)?;
    }
    let saudara = repo::varian_saudara(&mut *tx, parent_id).await?;
    periksa_teks_variasi(&calon, &saudara)?;
    for c in &calon {
        pasang(&mut tx, parent_id, c).await?;
    }

    tx.commit().await?;
    Ok(())
}

/// Melepas satu varian dari induknya; varian terakhir tak boleh dilepas karena induk tanpa anak tak punya arti.
pub(crate) async fn lepas_varian(
    state: &AppState,
    parent_id: Uuid,
    variant_id: Uuid,
) -> AppResult<()> {
    let mut tx = state.pool.begin().await?;
    let terkunci = repo::kunci_produk(&mut tx, &[parent_id, variant_id]).await?;

    let induk = terkunci
        .iter()
        .find(|p| p.id == parent_id)
        .ok_or_else(|| AppError::not_found("Produk tidak ditemukan."))?;
    let anak_sah = terkunci
        .iter()
        .any(|p| p.id == variant_id && p.parent_id == Some(parent_id));
    if variant_id == parent_id || !anak_sah {
        return Err(AppError::not_found(
            "Varian tidak ditemukan pada produk ini.",
        ));
    }
    if induk.jumlah_varian <= 1 {
        return Err(AppError::conflict(format!(
            "\"{}\" adalah varian terakhir dan tidak bisa dilepas. Hapus produk induknya bila ingin membubarkan.",
            terkunci
                .iter()
                .find(|p| p.id == variant_id)
                .map_or("", |p| p.name.as_str())
        )));
    }

    if !repo::lepas_induk(&mut tx, parent_id, variant_id).await? {
        return Err(AppError::not_found(
            "Varian tidak ditemukan pada produk ini.",
        ));
    }

    tx.commit().await?;
    Ok(())
}

fn rapikan_variant_ids(ids: Vec<Uuid>) -> AppResult<Vec<Uuid>> {
    let mut terlihat = std::collections::HashSet::new();
    let unik: Vec<Uuid> = ids.into_iter().filter(|id| terlihat.insert(*id)).collect();
    if unik.is_empty() {
        return Err(AppError::bad_request(
            "Pilih minimal satu produk sebagai varian.",
        ));
    }
    if unik.len() > VARIAN_MAKS_SEKALI {
        return Err(AppError::bad_request(
            "Paling banyak 50 varian sekali simpan.",
        ));
    }
    Ok(unik)
}

/// Menyusun calon sesuai urutan permintaan agar pesan galat menyebut produk pertama yang bermasalah.
fn urutkan_calon<'a>(
    urutan: &[Uuid],
    terkunci: &'a [ProdukTerkunci],
) -> AppResult<Vec<&'a ProdukTerkunci>> {
    urutan
        .iter()
        .map(|id| {
            terkunci.iter().find(|p| p.id == *id).ok_or_else(|| {
                AppError::bad_request(
                    "Sebagian produk yang dipilih sebagai varian tidak ditemukan.",
                )
            })
        })
        .collect()
}

async fn kunci_produk_tunggal(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    id: Uuid,
) -> AppResult<ProdukTerkunci> {
    repo::kunci_produk(tx, &[id])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| AppError::not_found("Produk tidak ditemukan."))
}

async fn pasang(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    parent_id: Uuid,
    calon: &ProdukTerkunci,
) -> AppResult<()> {
    if !repo::pasang_induk(tx, parent_id, calon.id).await? {
        return Err(AppError::conflict(format!(
            "\"{}\" berubah saat disimpan. Muat ulang halaman lalu coba lagi.",
            calon.name
        )));
    }
    Ok(())
}

fn penahan_induk_galat(nama: &str, penahan: &str) -> AppError {
    AppError::conflict(format!(
        "\"{nama}\" tidak bisa dijadikan induk karena {penahan}."
    ))
}

/// Aturan R3 tanpa teks variasi: calon harus produk biasa yang belum terikat induk mana pun.
fn periksa_calon(induk_id: Uuid, calon: &ProdukTerkunci) -> AppResult<()> {
    let n = &calon.name;
    if calon.id == induk_id {
        return Err(AppError::bad_request(
            "Produk tidak bisa menjadi varian dirinya sendiri.",
        ));
    }
    if calon.jumlah_varian > 0 {
        return Err(AppError::conflict(format!(
            "\"{n}\" adalah produk induk (punya varian), jadi tidak bisa dijadikan varian."
        )));
    }
    match calon.parent_id {
        Some(p) if p == induk_id => Err(AppError::conflict(format!(
            "\"{n}\" sudah menjadi varian produk ini."
        ))),
        Some(_) => Err(AppError::conflict(format!(
            "\"{n}\" sudah menjadi varian produk lain. Lepas dulu dari induknya sebelum ditautkan ke sini."
        ))),
        None => Ok(()),
    }
}

/// Teks variasi Shopee tiap varian harus berbeda setelah dirapikan, karena label dicocokkan lewat kunci itu.
fn periksa_teks_variasi(calon: &[&ProdukTerkunci], saudara: &[SaudaraVarian]) -> AppResult<()> {
    let mut terpakai: Vec<(String, &str, &str)> = saudara
        .iter()
        .filter_map(|s| {
            let seo = s.seo_name.as_deref()?;
            let kunci = kunci_variasi(seo);
            (!kunci.is_empty()).then_some((kunci, seo, s.name.as_str()))
        })
        .collect();

    for c in calon {
        let seo = c.seo_name.as_deref().unwrap_or("");
        let kunci = kunci_variasi(seo);
        if kunci.is_empty() {
            return Err(AppError::bad_request(format!(
                "\"{}\" belum punya nama SEO. Isi nama SEO-nya persis seperti teks variasi di Shopee (mis. \"0,8 kg afco\") sebelum dijadikan varian.",
                c.name
            )));
        }
        if let Some((_, seo_b, nama_b)) = terpakai.iter().find(|(k, _, _)| *k == kunci) {
            return Err(AppError::conflict(format!(
                "Nama SEO \"{seo}\" ({}) sama dengan \"{seo_b}\" ({nama_b}) setelah dirapikan. Teks variasi Shopee tiap varian harus berbeda.",
                c.name
            )));
        }
        terpakai.push((kunci, seo, c.name.as_str()));
    }
    Ok(())
}

/// Produk hanya bisa menjadi induk bila bukan varian dan stoknya nol, karena stok induk tak dipakai lagi.
fn periksa_jadi_induk(induk: &ProdukTerkunci) -> AppResult<()> {
    if induk.parent_id.is_some() {
        return Err(AppError::bad_request(format!(
            "\"{}\" adalah varian dari produk lain, jadi tidak bisa menjadi induk.",
            induk.name
        )));
    }
    if induk.stock_qty != 0 {
        return Err(AppError::conflict(format!(
            "\"{}\" masih punya stok {}. Produk hanya bisa dijadikan induk saat stoknya 0 — habiskan, koreksi, atau batalkan batch-nya dulu.",
            induk.name, induk.stock_qty
        )));
    }
    Ok(())
}

pub(crate) async fn ambil_produk(state: &AppState, id: Uuid) -> AppResult<Product> {
    repo::find_product(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::not_found("Produk tidak ditemukan."))
}

fn periksa_batas_grosir(batas: Option<i32>) -> AppResult<()> {
    if batas.is_some_and(|b| b <= 0) {
        return Err(AppError::bad_request(
            "Batas grosir harus bilangan bulat lebih dari 0 pack.",
        ));
    }
    Ok(())
}

/// Enam harga jual satu produk; `None` = belum diatur (ecer marketplace jatuh ke `price`, grosir jatuh ke ecer kanalnya).
pub(crate) struct DaftarHarga {
    pub price: Decimal,
    pub price_wholesale: Option<Decimal>,
    pub price_shopee: Option<Decimal>,
    pub price_shopee_wholesale: Option<Decimal>,
    pub price_tiktok: Option<Decimal>,
    pub price_tiktok_wholesale: Option<Decimal>,
}

/// Harga diperiksa di sini agar pesannya menyebut kanal mana yang salah; CHECK di database tetap jaring terakhir.
pub(crate) fn periksa_harga(harga: &DaftarHarga) -> AppResult<()> {
    let shopee = harga.price_shopee.unwrap_or(harga.price);
    let tiktok = harga.price_tiktok.unwrap_or(harga.price);
    for (ecer, grosir, kanal) in [
        (harga.price, harga.price_wholesale, "walk in"),
        (shopee, harga.price_shopee_wholesale, "Shopee"),
        (
            tiktok,
            harga.price_tiktok_wholesale,
            "Tokopedia/TikTok Shop",
        ),
    ] {
        if ecer.is_sign_negative() {
            return Err(AppError::bad_request(format!(
                "Harga ecer {kanal} tidak boleh negatif."
            )));
        }
        if grosir.is_some_and(|h| h.is_sign_negative()) {
            return Err(AppError::bad_request(format!(
                "Harga grosir {kanal} tidak boleh negatif."
            )));
        }
        // Grosir yang lebih mahal dari ecer kanal yang sama hampir pasti tertukar ketik, dan akibatnya pembeli besar membayar lebih.
        if grosir.is_some_and(|h| h > ecer) {
            return Err(AppError::bad_request(format!(
                "Harga grosir {kanal} tidak boleh lebih tinggi dari harga ecernya."
            )));
        }
    }
    Ok(())
}

/// Ukuran harus muat di NUMERIC(8,3) dan positif; di sini agar pesannya terbaca, CHECK di database tetap jaring terakhir.
pub(crate) fn periksa_ukuran(ukuran: Option<Decimal>) -> AppResult<()> {
    if ukuran.is_some_and(|u| u <= Decimal::ZERO || u >= Decimal::from(100_000)) {
        return Err(AppError::bad_request(
            "Ukuran harus lebih dari 0 dan kurang dari 100.000 kg.",
        ));
    }
    Ok(())
}

/// SKU produk baru dipastikan belum dipakai, dipanggil sekali seumur produk (atribut yang disunting tak merakit ulang SKU, lihat modul `sku`).
pub(crate) async fn rakit_sku(
    state: &AppState,
    brand_name: &Option<String>,
    product_type: &Option<String>,
    variant_grade: &Option<String>,
    variant_size: Option<Decimal>,
) -> AppResult<String> {
    let kamus = repo::kamus_sku(&state.pool).await?;

    // Ditulis "2 kg" supaya kodenya tetap `2KG` seperti SKU yang sudah beredar; `normalize` membuang nol di belakang koma (2.000 jadi 2).
    let ukuran = variant_size.map(|u| format!("{} kg", u.normalize()));

    let kode = sku::rakit(
        &kamus,
        product_type.as_deref(),
        variant_grade.as_deref(),
        brand_name.as_deref(),
        ukuran.as_deref(),
    )
    .map_err(|err| AppError::bad_request(err.to_string()))?;

    repo::sku_harus_bebas(&state.pool, &kode, None).await?;
    Ok(kode)
}

/// SKU hasil koreksi manual selama tak ada listing marketplace (`repo::penahan_ubah_sku`); induk boleh dikoreksi agar bisa disamakan dengan SKU Induk Shopee, dan SKU kosong dikecualikan agar produk lama bisa diberi SKU.
pub(crate) async fn koreksi_sku(
    state: &AppState,
    sekarang: &Product,
    diminta: &str,
) -> AppResult<String> {
    if sekarang.sku.is_some() {
        if let Some(penahan) = repo::penahan_ubah_sku(&state.pool, sekarang.id).await? {
            return Err(AppError::conflict(format!(
                "SKU tidak bisa diubah karena produk {penahan}."
            )));
        }
    }

    // Dinormalkan dulu agar koreksi tak melahirkan penyimpangan bentuk; `normalkan` juga menegakkan panjang 6-12 dan karakter yang boleh, sama dengan hasil rakitan.
    let kode = sku::normalkan(diminta).map_err(|err| AppError::bad_request(err.to_string()))?;

    repo::sku_harus_bebas(&state.pool, &kode, Some(sekarang.id)).await?;
    Ok(kode)
}

/// Menulis batch sekaligus menambah stok lewat ledger, disatukan agar tak ada pemanggil yang lupa salah satunya.
pub(crate) async fn catat_batch(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &NewBatch,
) -> AppResult<Uuid> {
    // Batch lahir dengan sisa nol dan `stock::tambah` menaikkannya ke `quantity`, sehingga `remaining_qty` punya satu penulis dan ledger menyebut batch yang datang.
    let id = repo::insert_batch(tx, input).await?;

    stock::tambah(
        tx,
        &[StockLine {
            product_id: input.product_id,
            qty: input.quantity,
            batch_id: Some(id),
        }],
        StockReason::Restock,
        input.product_id,
        Some(input.created_by),
    )
    .await?;

    Ok(id)
}

/// Teks opsional form: spasi tepi dibuang dan yang kosong dianggap tak diisi, agar tak tersimpan sebagai string kosong yang tampak "ada".
pub(crate) fn bersihkan(nilai: Option<String>) -> Option<String> {
    nilai
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn produk(nama: &str, seo: Option<&str>) -> ProdukTerkunci {
        ProdukTerkunci {
            id: Uuid::new_v4(),
            name: nama.to_string(),
            seo_name: seo.map(str::to_string),
            parent_id: None,
            stock_qty: 0,
            jumlah_varian: 0,
        }
    }

    fn saudara(nama: &str, seo: Option<&str>) -> SaudaraVarian {
        SaudaraVarian {
            id: Uuid::new_v4(),
            name: nama.to_string(),
            seo_name: seo.map(str::to_string),
        }
    }

    fn pesan(hasil: AppResult<()>) -> String {
        format!("{:?}", hasil.expect_err("harus ditolak"))
    }

    #[test]
    fn calon_diri_sendiri_ditolak() {
        let c = produk("A", Some("1 kg"));
        assert!(pesan(periksa_calon(c.id, &c)).contains("dirinya sendiri"));
    }

    #[test]
    fn calon_induk_ditolak() {
        let mut c = produk("A", Some("1 kg"));
        c.jumlah_varian = 2;
        assert!(pesan(periksa_calon(Uuid::new_v4(), &c)).contains("produk induk"));
    }

    #[test]
    fn calon_sudah_di_induk_ini_ditolak() {
        let induk = Uuid::new_v4();
        let mut c = produk("A", Some("1 kg"));
        c.parent_id = Some(induk);
        assert!(pesan(periksa_calon(induk, &c)).contains("sudah menjadi varian produk ini"));
    }

    #[test]
    fn calon_milik_induk_lain_ditolak() {
        let mut c = produk("A", Some("1 kg"));
        c.parent_id = Some(Uuid::new_v4());
        assert!(pesan(periksa_calon(Uuid::new_v4(), &c)).contains("produk lain"));
    }

    #[test]
    fn calon_biasa_lolos() {
        let c = produk("A", Some("1 kg"));
        assert!(periksa_calon(Uuid::new_v4(), &c).is_ok());
    }

    #[test]
    fn teks_variasi_kosong_ditolak() {
        let a = produk("A", None);
        let b = produk("B", Some(" -, "));
        assert!(pesan(periksa_teks_variasi(&[&a], &[])).contains("belum punya nama SEO"));
        assert!(pesan(periksa_teks_variasi(&[&b], &[])).contains("belum punya nama SEO"));
    }

    #[test]
    fn teks_variasi_bentrok_saudara_ditolak() {
        let a = produk("A", Some("0,8 kg afco"));
        let s = [saudara("S", Some("0.8 KG AFCO"))];
        let galat = pesan(periksa_teks_variasi(&[&a], &s));
        assert!(galat.contains("setelah dirapikan"));
    }

    #[test]
    fn teks_variasi_bentrok_antar_calon_ditolak() {
        let a = produk("A", Some("0,8 kg afco"));
        let b = produk("B", Some("0.8 KG AFCO"));
        let galat = pesan(periksa_teks_variasi(&[&a, &b], &[]));
        assert!(galat.contains("(B)") && galat.contains("(A)"));
    }

    #[test]
    fn teks_variasi_berbeda_lolos() {
        let a = produk("A", Some("0,8 kg afco"));
        let b = produk("B", Some("1 kg afco"));
        let s = [saudara("S", Some("2 kg afco")), saudara("T", None)];
        assert!(periksa_teks_variasi(&[&a, &b], &s).is_ok());
    }

    #[test]
    fn jadi_induk_dengan_stok_ditolak() {
        let mut p = produk("A", None);
        p.stock_qty = 3;
        assert!(pesan(periksa_jadi_induk(&p)).contains("stok 3"));
    }

    #[test]
    fn jadi_induk_varian_ditolak() {
        let mut p = produk("A", None);
        p.parent_id = Some(Uuid::new_v4());
        assert!(pesan(periksa_jadi_induk(&p)).contains("varian dari produk lain"));
    }

    #[test]
    fn jadi_induk_lolos() {
        assert!(periksa_jadi_induk(&produk("A", None)).is_ok());
    }

    #[test]
    fn variant_ids_dedupe_urutan_dan_batas() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        assert_eq!(rapikan_variant_ids(vec![b, a, b]).unwrap(), vec![b, a]);
        assert!(rapikan_variant_ids(vec![]).is_err());
        let banyak: Vec<Uuid> = (0..=VARIAN_MAKS_SEKALI).map(|_| Uuid::new_v4()).collect();
        assert!(rapikan_variant_ids(banyak).is_err());
    }
}
