//! Endpoint platform, webhook, pesanan marketplace, dan pemetaan produk.

use super::repo::{self, Mapping, Order, PlatformStatus};
use super::service::{self, HasilLabel, LabelShopee};
use crate::auth::{CurrentUser, PengunggahLabel, Role};
use crate::error::{AppError, AppResult};
use crate::marketplace::tiktok::{self, NAMA_PLATFORM};
use crate::marketplace::{klasifikasi_sla, shopee, tenggat_sla, NormalizedOrder};
use crate::AppState;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/platforms", get(list_platforms))
        .route("/platforms/tiktok/connect", get(connect_tiktok))
        .route("/platforms/tiktok/callback", get(callback_tiktok))
        .route("/platforms/tiktok/disconnect", post(disconnect_tiktok))
        .route("/platforms/shopee/connect", get(connect_shopee))
        .route("/platforms/shopee/callback", get(callback_shopee))
        .route("/platforms/shopee/disconnect", post(disconnect_shopee))
        .route("/platforms/shopee/sync", post(sync_shopee))
        .route("/webhooks/tiktok", post(webhook))
        .route("/orders", get(list_orders))
        .route("/orders/cancel", post(batalkan_pesanan))
        .route("/orders/labels", post(catat_label))
        .route(
            "/orders/labels/shortcut",
            get(periksa_token_label).post(catat_label_shortcut),
        )
        .route("/orders/{id}", get(get_order))
        .route(
            "/products/{id}/mappings",
            get(list_mappings).post(create_mapping),
        )
        .route(
            "/products/{id}/mappings/{mapping_id}",
            axum::routing::delete(delete_mapping),
        )
}

// --- Platform ---

#[derive(Debug, Serialize)]
struct PlatformDto {
    #[serde(flatten)]
    status: PlatformStatus,
    /// Apakah kredensial aplikasi sudah diisi di server, untuk membedakan "belum dihubungkan" dari "belum bisa dihubungkan".
    is_configured: bool,
}

async fn list_platforms(
    State(state): State<AppState>,
    user: CurrentUser,
) -> AppResult<Json<Vec<PlatformDto>>> {
    user.require(&[Role::Owner])?;

    let rows = repo::list_platforms(&state.pool).await?;

    Ok(Json(
        rows.into_iter()
            .map(|status| PlatformDto {
                is_configured: kredensial_terisi(&state, &status.platform_name),
                status,
            })
            .collect(),
    ))
}

/// Kredensial aplikasi satu platform sudah diisi; platform tanpa adapter menjawab `false`, bukan panik, karena baris `platforms` untuk `tokopedia` dan `fakestore` boleh ada (CHECK mengizinkan).
fn kredensial_terisi(state: &AppState, platform_name: &str) -> bool {
    match platform_name {
        NAMA_PLATFORM => state.config.tiktok.is_configured(),
        shopee::NAMA_PLATFORM => state.config.shopee.is_configured(),
        _ => false,
    }
}

// --- Platform: TikTok Shop ---

async fn connect_tiktok(State(state): State<AppState>, user: CurrentUser) -> AppResult<Redirect> {
    user.require(&[Role::Owner])?;

    if !state.config.tiktok.is_configured() {
        return Err(AppError::bad_request(
            "Kredensial TikTok Shop belum diisi di server (TIKTOK_APP_KEY, TIKTOK_APP_SECRET, TIKTOK_HOST).",
        ));
    }

    // `state` mengikat permintaan otorisasi dengan callback-nya; TikTok mengembalikannya apa adanya sehingga callback tanpa state yang dikenal bisa ditolak.
    let state_token = Uuid::new_v4().to_string();
    let url = tiktok::auth::url_otorisasi(&state.config.tiktok, &state_token)?;

    Ok(Redirect::temporary(&url))
}

#[derive(Debug, Deserialize)]
struct CallbackQuery {
    code: Option<String>,
    #[serde(default)]
    app_key: Option<String>,
}

/// Dipanggil browser Owner setelah menyetujui di Partner Center; tak memakai `CurrentUser` karena yang mengarahkan TikTok (cookie sesi tak ikut), yang membuktikan sah adalah `auth_code` sekali pakai.
async fn callback_tiktok(
    State(state): State<AppState>,
    Query(q): Query<CallbackQuery>,
) -> AppResult<Redirect> {
    let _ = q.app_key;

    let code = q
        .code
        .filter(|c| !c.trim().is_empty())
        .ok_or_else(|| AppError::bad_request("TikTok tidak mengirim auth code."))?;

    tiktok::auth::tukar_kode_dengan_token(
        &state.pool,
        &state.config.tiktok,
        &state.config.token_encryption_key,
        &code,
    )
    .await?;

    Ok(Redirect::to("/pengaturan/platform?terhubung=1"))
}

async fn disconnect_tiktok(
    State(state): State<AppState>,
    user: CurrentUser,
) -> AppResult<Json<()>> {
    user.require(&[Role::Owner])?;
    repo::disconnect_platform(&state.pool, NAMA_PLATFORM).await?;
    Ok(Json(()))
}

// --- Platform: Shopee ---

async fn connect_shopee(State(state): State<AppState>, user: CurrentUser) -> AppResult<Redirect> {
    user.require(&[Role::Owner])?;

    if !state.config.shopee.is_configured() {
        return Err(AppError::bad_request(
            "Kredensial Shopee belum diisi di server (SHOPEE_PARTNER_ID, SHOPEE_PARTNER_KEY, SHOPEE_HOST).",
        ));
    }

    let state_token = Uuid::new_v4().to_string();
    let url = shopee::auth::url_otorisasi(&state.config.shopee, &state_token)?;

    Ok(Redirect::temporary(&url))
}

#[derive(Debug, Deserialize)]
struct ShopeeCallbackQuery {
    code: Option<String>,
    /// Shopee menyebut toko sejak callback (beda dari TikTok yang tokonya diketahui setelah token) dan nilainya wajib karena dikirim saat menukar kode.
    shop_id: Option<i64>,
}

/// Callback Owner dari Shopee tanpa `CurrentUser`; yang membuktikan sah adalah `code` sekali pakai yang hanya bisa ditukar pemegang partner key.
async fn callback_shopee(
    State(state): State<AppState>,
    Query(q): Query<ShopeeCallbackQuery>,
) -> AppResult<Redirect> {
    let code = q
        .code
        .filter(|c| !c.trim().is_empty())
        .ok_or_else(|| AppError::bad_request("Shopee tidak mengirim code."))?;

    let shop_id = q
        .shop_id
        .ok_or_else(|| AppError::bad_request("Shopee tidak mengirim shop_id."))?;

    shopee::auth::tukar_kode_dengan_token(
        &state.pool,
        &state.config.shopee,
        &state.config.token_encryption_key,
        &code,
        shop_id,
    )
    .await?;

    Ok(Redirect::to("/pengaturan/platform?terhubung=1"))
}

async fn disconnect_shopee(
    State(state): State<AppState>,
    user: CurrentUser,
) -> AppResult<Json<()>> {
    user.require(&[Role::Owner])?;
    repo::disconnect_platform(&state.pool, shopee::NAMA_PLATFORM).await?;
    Ok(Json(()))
}

#[derive(Debug, Deserialize)]
struct SyncQuery {
    /// Seberapa jauh ke belakang order ditarik, dalam jam.
    jam: Option<i64>,
}

#[derive(Debug, Serialize)]
struct SyncResult {
    ditemukan: usize,
    tersimpan: usize,
    baru: usize,
    dilewati: usize,
}

/// Jam ke belakang yang ditarik bila Owner tak menyebutkan: cukup lebar menutup semalam mati listrik, cukup sempit agar penarikan rutin tak menyeret ribuan order lama.
const SYNC_JAM_DEFAULT: i64 = 24;

/// Menarik order Shopee ke database; Shopee tak mendorong lewat webhook sehingga ini satu-satunya jalan masuk, dua langkah (`get_order_list` nomor, `get_order_detail` isi, maksimum 50 per panggilan).
async fn sync_shopee(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<SyncQuery>,
) -> AppResult<Json<SyncResult>> {
    user.require(&[Role::Owner])?;

    let cfg = &state.config.shopee;
    if !cfg.is_configured() {
        return Err(AppError::bad_request(
            "Kredensial Shopee belum diisi di server.",
        ));
    }

    let jam = q.jam.unwrap_or(SYNC_JAM_DEFAULT);
    if jam <= 0 {
        return Err(AppError::bad_request(
            "Rentang penarikan harus lebih dari nol jam.",
        ));
    }

    let sampai = Utc::now();
    let sejak = sampai - chrono::Duration::hours(jam);

    let kredensial =
        shopee::auth::token_yang_berlaku(&state.pool, cfg, &state.config.token_encryption_key)
            .await?;

    // Batas 15 hari Shopee ditegakkan di `daftar_order`, jadi rentang terlalu lebar ditolak di sini berpesan menyebut batas, bukan `error_param`.
    let nomor = shopee::client::daftar_order(
        cfg,
        &kredensial,
        sejak.timestamp(),
        sampai.timestamp(),
        None,
    )
    .await?;

    let ditemukan = nomor.len();
    let mut tersimpan = 0usize;
    let mut baru = 0usize;
    let mut dilewati = 0usize;

    for potongan in nomor.chunks(shopee::client::MAKS_DETAIL_SEKALI_MINTA) {
        let detail = shopee::client::detail_order(cfg, &kredensial, potongan).await?;

        for isi in detail {
            let order: shopee::ShopeeOrder = match serde_json::from_value(isi.clone()) {
                Ok(order) => order,
                Err(err) => {
                    // Satu order berbentuk tak dikenali tak boleh menggagalkan seluruh penarikan; sisanya masuk dan yang ini dicatat untuk diperiksa.
                    tracing::warn!(error = %err, "order Shopee dilewati: bentuknya tidak dikenali");
                    dilewati += 1;
                    continue;
                }
            };

            if shopee::belum_dibayar(&order.order_status) {
                continue;
            }
            let normal = shopee::normalisasi(&order, isi);
            let Some(hasil) = simpan_order(&state, shopee::NAMA_PLATFORM, normal).await? else {
                dilewati += 1;
                continue;
            };

            tersimpan += 1;
            if hasil.dibuat {
                baru += 1;
            }
        }
    }

    tracing::info!(
        ditemukan,
        tersimpan,
        baru,
        dilewati,
        jam,
        "sinkronisasi Shopee selesai"
    );

    Ok(Json(SyncResult {
        ditemukan,
        tersimpan,
        baru,
        dilewati,
    }))
}

// --- Webhook ---

#[derive(Debug, Deserialize)]
struct WebhookBody {
    #[serde(default)]
    data: Option<WebhookData>,
}

#[derive(Debug, Deserialize)]
struct WebhookData {
    #[serde(default)]
    order_id: Option<String>,
}

/// Webhook TikTok: tanda tangan diperiksa atas body MENTAH, jawaban harus cepat (tanpa polling), dan hanya id order yang dipercaya (detail diambil dari API).
async fn webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<&'static str> {
    let cfg = &state.config.tiktok;

    if !cfg.is_configured() {
        return Err(AppError::bad_request(
            "Kredensial TikTok Shop belum diisi di server.",
        ));
    }

    let raw = std::str::from_utf8(&body)
        .map_err(|_| AppError::bad_request("Body webhook bukan UTF-8."))?;

    let signature = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();

    if !tiktok::signature::webhook_sah(&cfg.app_key, &cfg.app_secret, raw, signature) {
        // Sengaja tak menjelaskan bagian yang salah: pengirim sah tak butuh, yang tak sah tak perlu dibantu menebak.
        tracing::warn!("webhook TikTok ditolak: tanda tangan tidak cocok");
        return Err(AppError::unauthorized("Tanda tangan webhook tidak sah."));
    }

    let parsed: WebhookBody = serde_json::from_str(raw)
        .map_err(|_| AppError::bad_request("Body webhook bukan JSON yang dikenali."))?;

    let Some(order_id) = parsed.data.and_then(|d| d.order_id) else {
        // Webhook tanpa order (mis. event lain) tetap dijawab 200 agar TikTok tak mengirim ulang terus-menerus.
        return Ok("ok");
    };

    let kredensial =
        tiktok::auth::token_yang_berlaku(&state.pool, cfg, &state.config.token_encryption_key)
            .await?;

    let Some(detail) = tiktok::client::detail_order(cfg, &kredensial, &order_id).await? else {
        tracing::warn!(order_id, "detail order tidak ditemukan di TikTok");
        return Ok("ok");
    };

    let order: tiktok::TiktokOrder = serde_json::from_value(detail.clone())
        .map_err(|_| AppError::bad_request("Bentuk order dari TikTok tidak dikenali."))?;

    if tiktok::belum_dibayar(&order.status) {
        return Ok("ok");
    }
    simpan_order(&state, NAMA_PLATFORM, tiktok::normalisasi(&order, detail)).await?;

    Ok("ok")
}

/// Menyimpan satu order ternormalkan (`NormalizedOrder`, bukan JSON mentah) karena penerjemahan urusan adapter; `platform_name` hanya untuk mencari baris `platforms`. `None` bila order baru itu sudah dijual lewat kasir.
async fn simpan_order(
    state: &AppState,
    platform_name: &str,
    normal: NormalizedOrder,
) -> AppResult<Option<repo::HasilUpsert>> {
    let platform_id = repo::find_platform_id(&state.pool, platform_name)
        .await?
        .ok_or_else(|| {
            AppError::not_found(format!(
                "Platform {platform_name} belum terdaftar di database."
            ))
        })?;

    if !repo::pesanan_ada(&state.pool, platform_id, &normal.external_order_id).await?
        && crate::pos::service::nomor_sudah_dijual_kasir(&state.pool, &normal.external_order_id)
            .await?
    {
        tracing::info!(
            platform = platform_name,
            order_id = %normal.external_order_id,
            "order dilewati: sudah dijual lewat kasir"
        );
        return Ok(None);
    }

    let sla = klasifikasi_sla(normal.shipping_carrier.as_deref());
    let hasil = repo::upsert_order(
        &state.pool,
        platform_id,
        &normal,
        sla.as_str(),
        tenggat_sla(Utc::now(), sla),
    )
    .await?;

    tracing::info!(
        platform = platform_name,
        order_id = %normal.external_order_id,
        id = %hasil.id,
        dibuat = hasil.dibuat,
        "order marketplace tersimpan"
    );

    Ok(Some(hasil))
}

// --- Pesanan ---

#[derive(Debug, Deserialize)]
struct OrderListQuery {
    status: Option<String>,
    #[serde(default)]
    pending_ticket: bool,
}

async fn list_orders(
    State(state): State<AppState>,
    _user: CurrentUser,
    Query(q): Query<OrderListQuery>,
) -> AppResult<Json<Vec<Order>>> {
    let rows = repo::list_orders(&state.pool, q.status.as_deref(), q.pending_ticket, 100).await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
struct LabelRequest {
    labels: Vec<LabelShopee>,
}

/// PDF label dibaca di Astro; yang sampai di sini isinya, dan tiap label dijawab tersendiri (dibuat, sudah ada, atau gagal beserta alasannya).
async fn catat_label(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<LabelRequest>,
) -> AppResult<Json<Vec<HasilLabel>>> {
    user.require(&[Role::Owner, Role::Supervisor])?;
    Ok(Json(service::catat_label(&state.pool, body.labels).await?))
}

/// Astro memeriksa token di sini sebelum membaca PDF, agar pemanggil tanpa token sah tak bisa membebani server dengan PDF besar.
async fn periksa_token_label(_pengunggah: PengunggahLabel) -> axum::http::StatusCode {
    axum::http::StatusCode::NO_CONTENT
}

/// Sama dengan `catat_label`, untuk Shortcut iPhone yang memakai token unggah label alih-alih sesi login.
async fn catat_label_shortcut(
    State(state): State<AppState>,
    pengunggah: PengunggahLabel,
    Json(body): Json<LabelRequest>,
) -> AppResult<Json<Vec<HasilLabel>>> {
    tracing::info!(user_id = %pengunggah.id, jumlah = body.labels.len(), "label dicatat lewat Shortcut");
    Ok(Json(service::catat_label(&state.pool, body.labels).await?))
}

#[derive(Debug, Deserialize)]
struct BatalRequest {
    order_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize)]
struct BatalResult {
    dibatalkan: u64,
}

async fn batalkan_pesanan(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<BatalRequest>,
) -> AppResult<Json<BatalResult>> {
    user.require(&[Role::Owner, Role::Supervisor])?;

    if body.order_ids.is_empty() {
        return Err(AppError::bad_request(
            "Pilih minimal satu pesanan untuk dibatalkan.",
        ));
    }

    let dibatalkan = repo::batalkan_pesanan(&state.pool, &body.order_ids).await?;
    if dibatalkan == 0 {
        return Err(AppError::bad_request(
            "Pesanan terpilih tidak bisa dibatalkan: sudah ditugaskan ke pengepak atau sudah tidak baru.",
        ));
    }

    Ok(Json(BatalResult { dibatalkan }))
}

async fn get_order(
    State(state): State<AppState>,
    _user: CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    let order = repo::find_order(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::not_found("Pesanan tidak ditemukan."))?;

    Ok(Json(order))
}

// --- Pemetaan listing ke produk ---

async fn list_mappings(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(product_id): Path<Uuid>,
) -> AppResult<Json<Vec<Mapping>>> {
    user.require(&[Role::Owner])?;
    let rows = repo::list_mappings(&state.pool, product_id).await?;
    Ok(Json(rows))
}

#[derive(Debug, Deserialize)]
struct MappingRequest {
    /// Nama platform, mis. "tiktok".
    platform: String,
    external_item_id: String,
    external_sku: Option<String>,
}

async fn create_mapping(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(product_id): Path<Uuid>,
    Json(body): Json<MappingRequest>,
) -> AppResult<(axum::http::StatusCode, Json<Mapping>)> {
    user.require(&[Role::Owner])?;

    let external_item_id = body.external_item_id.trim();
    if external_item_id.is_empty() {
        return Err(AppError::bad_request("ID listing marketplace wajib diisi."));
    }

    let platform_id = repo::find_platform_id(&state.pool, body.platform.trim())
        .await?
        .ok_or_else(|| AppError::not_found("Platform tidak dikenal."))?;

    repo::upsert_mapping(
        &state.pool,
        platform_id,
        product_id,
        external_item_id,
        body.external_sku
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .await?;

    let mappings = repo::list_mappings(&state.pool, product_id).await?;
    let dibuat = mappings
        .into_iter()
        .find(|m| m.external_item_id == external_item_id)
        .ok_or_else(|| AppError::not_found("Pemetaan tidak ditemukan setelah disimpan."))?;

    Ok((axum::http::StatusCode::CREATED, Json(dibuat)))
}

async fn delete_mapping(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((product_id, mapping_id)): Path<(Uuid, Uuid)>,
) -> AppResult<axum::http::StatusCode> {
    user.require(&[Role::Owner])?;

    if !repo::delete_mapping(&state.pool, product_id, mapping_id).await? {
        return Err(AppError::not_found("Pemetaan tidak ditemukan."));
    }

    Ok(axum::http::StatusCode::NO_CONTENT)
}
