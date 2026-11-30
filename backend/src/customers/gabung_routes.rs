//! Endpoint penggabungan pelanggan duplikat, khusus owner.

use super::gabung::{self, HasilIsian};
use super::gabung_repo::{self, Harapan};
use super::repo::{find_by_id, Customer};
use crate::auth::{CurrentUser, Role};
use crate::error::{AppError, AppResult};
use crate::AppState;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/customers/{id}/merge-preview", get(pratinjau))
        .route("/customers/{id}/merge", post(gabungkan))
        .route("/customers/{id}/duplicate-candidates", get(calon))
}

const KANDIDAT_BATAS: i64 = 10;

#[derive(Debug, Deserialize)]
struct PratinjauQuery {
    duplicate: Option<String>,
}

#[derive(Debug, Serialize)]
struct Sesudah {
    purchase_count: i64,
    total_spent: Decimal,
}

#[derive(Debug, Serialize)]
struct Pratinjau {
    kept: Customer,
    duplicate: Customer,
    result: HasilIsian,
    warnings: Vec<String>,
    moves: gabung_repo::Pindahan,
    after: Sesudah,
}

async fn pratinjau(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<PratinjauQuery>,
) -> AppResult<Json<Pratinjau>> {
    user.require(&[Role::Owner])?;

    let duplikat_id = match q
        .duplicate
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        None => return Err(AppError::bad_request("Pilih pelanggan duplikat dulu.")),
        Some(raw) => Uuid::parse_str(raw)
            .map_err(|_| AppError::bad_request("Pelanggan duplikat tidak valid."))?,
    };
    gabung::periksa_pasangan(id, duplikat_id)?;

    let pool = &state.pool;
    let kept = find_by_id(pool, id)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan utama tidak ditemukan."))?;
    let duplicate = find_by_id(pool, duplikat_id)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan duplikat tidak ditemukan."))?;
    let data_utama = gabung_repo::ambil_data(pool, id)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan utama tidak ditemukan."))?;
    let data_duplikat = gabung_repo::ambil_data(pool, duplikat_id)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan duplikat tidak ditemukan."))?;

    let (result, warnings) = gabung::rencana(&data_utama, &data_duplikat);
    let moves = gabung_repo::hitung_pindahan(pool, duplikat_id).await?;
    let after = Sesudah {
        purchase_count: kept.purchase_count + duplicate.purchase_count,
        total_spent: kept.total_spent + duplicate.total_spent,
    };

    Ok(Json(Pratinjau {
        kept,
        duplicate,
        result,
        warnings,
        moves,
        after,
    }))
}

#[derive(Debug, Deserialize)]
struct GabungBody {
    duplicate_id: Uuid,
    expected_transactions: i64,
    expected_orders: i64,
}

#[derive(Debug, Serialize)]
struct HasilGabungRespons {
    customer: Customer,
    moved_transactions: i64,
    moved_orders: i64,
}

async fn gabungkan(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<GabungBody>,
) -> AppResult<Json<HasilGabungRespons>> {
    user.require(&[Role::Owner])?;

    gabung::periksa_pasangan(id, body.duplicate_id)?;
    let hasil = gabung_repo::gabungkan(
        &state.pool,
        id,
        body.duplicate_id,
        user.id,
        Harapan {
            transactions: body.expected_transactions,
            orders: body.expected_orders,
        },
    )
    .await?;
    let customer = find_by_id(&state.pool, id)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan utama tidak ditemukan."))?;

    Ok(Json(HasilGabungRespons {
        customer,
        moved_transactions: hasil.moved_transactions,
        moved_orders: hasil.moved_orders,
    }))
}

#[derive(Debug, Serialize)]
struct CalonDuplikat {
    #[serde(flatten)]
    customer: Customer,
    reasons: Vec<String>,
}

#[derive(Debug, Serialize)]
struct DaftarCalon {
    data: Vec<CalonDuplikat>,
}

async fn calon(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<DaftarCalon>> {
    user.require(&[Role::Owner])?;

    let pool = &state.pool;
    find_by_id(pool, id)
        .await?
        .ok_or_else(|| AppError::not_found("Pelanggan tidak ditemukan."))?;

    let mut data = Vec::new();
    for k in gabung_repo::kandidat(pool, id, KANDIDAT_BATAS).await? {
        if let Some(customer) = find_by_id(pool, k.id).await? {
            data.push(CalonDuplikat {
                customer,
                reasons: k.reasons,
            });
        }
    }

    Ok(Json(DaftarCalon { data }))
}
