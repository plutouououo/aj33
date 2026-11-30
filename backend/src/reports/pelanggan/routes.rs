//! Endpoint analitik dan segmen pelanggan, khusus owner.

use super::repo_retensi::{self, JarakBeli, Kohort, TrenAkuisisi};
use super::repo_ringkasan::{
    self, BarisWilayah, KanalPelanggan, NilaiSeumur, ProdukFavorit, RingkasanPelanggan, SelWaktu,
};
use super::repo_segmen;
use super::segmen::{
    self, Ambang, BarisSegmen, JumlahSegmen, SaringanSegmen, Segmen, UrutanSegmen, AMBANG,
};
use super::SaringanPelanggan;
use crate::auth::{CurrentUser, Role};
use crate::error::{AppError, AppResult};
use crate::reports::rentang_kueri;
use crate::reports::repo::{hari_ini, rentang_nyata, SalesFilter};
use crate::AppState;
use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/reports/customers", get(analitik))
        .route("/reports/customers/segments", get(segmen_pelanggan))
}

const WILAYAH_BATAS: i64 = 10;
const FAVORIT_BATAS: i64 = 10;
const KOHORT_BULAN: u32 = 12;
const KOTA_MAKS: usize = 100;
const SEGMEN_LIMIT_BAKU: i64 = 25;
const SEGMEN_LIMIT_MAKS: i64 = 100;

/// Nilai `channel` yang dikunci CHECK di DB; kosong berarti semua kanal.
fn kanal(nilai: Option<String>) -> AppResult<Option<String>> {
    let Some(nilai) = nilai
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if ["toko", "shopee", "tiktok"].contains(&nilai.as_str()) {
        Ok(Some(nilai))
    } else {
        Err(AppError::bad_request(format!(
            "Kanal '{nilai}' tidak dikenal."
        )))
    }
}

fn asal(nilai: Option<String>) -> AppResult<Option<String>> {
    let Some(nilai) = nilai
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if ["walk_in", "marketplace"].contains(&nilai.as_str()) {
        Ok(Some(nilai))
    } else {
        Err(AppError::bad_request(format!(
            "Asal '{nilai}' tidak dikenal."
        )))
    }
}

fn kota(nilai: Option<String>) -> AppResult<Option<String>> {
    let Some(nilai) = nilai
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if nilai.chars().count() > KOTA_MAKS {
        return Err(AppError::bad_request(
            "Nama kota terlalu panjang (maksimal 100 karakter).",
        ));
    }
    Ok(Some(nilai))
}

#[derive(Debug, Deserialize)]
struct AnalitikQuery {
    period: Option<String>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    channel: Option<String>,
    city: Option<String>,
}

#[derive(Debug, Serialize)]
struct AnalitikPelanggan {
    from: NaiveDate,
    to: NaiveDate,
    previous_from: Option<NaiveDate>,
    previous_to: Option<NaiveDate>,
    summary: RingkasanPelanggan,
    previous_summary: Option<RingkasanPelanggan>,
    lifetime: NilaiSeumur,
    channels: Vec<KanalPelanggan>,
    time_cells: Vec<SelWaktu>,
    region_level: &'static str,
    regions: Vec<BarisWilayah>,
    region_count: i64,
    favorite_products: Vec<ProdukFavorit>,
    acquisition: TrenAkuisisi,
    gaps: JarakBeli,
    cohorts: Vec<Kohort>,
}

async fn analitik(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<AnalitikQuery>,
) -> AppResult<Json<AnalitikPelanggan>> {
    user.require(&[Role::Owner])?;

    let rentang = rentang_kueri(q.period.as_deref(), q.from, q.to)?;
    let channel = kanal(q.channel)?;
    let kota = kota(q.city)?;
    let pool = &state.pool;

    let (from, to) = rentang_nyata(
        pool,
        &SalesFilter {
            rentang: rentang.clone(),
            ..Default::default()
        },
    )
    .await?;
    let saringan = SaringanPelanggan { rentang, channel };
    let pembanding = saringan.sebelumnya();

    let summary = repo_ringkasan::ringkasan(pool, &saringan).await?;
    let (previous_from, previous_to, previous_summary) = match &pembanding {
        Some(p) => {
            let (dari, sampai) = p.jendela();
            (
                dari,
                sampai,
                Some(repo_ringkasan::ringkasan(pool, p).await?),
            )
        }
        None => (None, None, None),
    };
    let lifetime = repo_ringkasan::nilai_seumur(pool, saringan.channel.as_deref()).await?;
    let channels = repo_ringkasan::per_kanal(pool, &saringan).await?;
    let time_cells = repo_ringkasan::peta_waktu(pool, &saringan).await?;
    let (regions, region_count) =
        repo_ringkasan::wilayah(pool, &saringan, kota.as_deref(), WILAYAH_BATAS).await?;
    let favorite_products = repo_ringkasan::produk_favorit(pool, &saringan, FAVORIT_BATAS).await?;
    let acquisition = repo_retensi::akuisisi(pool, &saringan, from, to).await?;
    let gaps = repo_retensi::jarak_beli(pool, &saringan).await?;
    let cohorts =
        repo_retensi::kohort(pool, saringan.channel.as_deref(), hari_ini(), KOHORT_BULAN).await?;

    Ok(Json(AnalitikPelanggan {
        from,
        to,
        previous_from,
        previous_to,
        summary,
        previous_summary,
        lifetime,
        channels,
        time_cells,
        region_level: if kota.is_some() { "district" } else { "city" },
        regions,
        region_count,
        favorite_products,
        acquisition,
        gaps,
        cohorts,
    }))
}

#[derive(Debug, Deserialize)]
struct SegmenQuery {
    segment: Option<String>,
    source: Option<String>,
    search: Option<String>,
    sort: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct SegmenPelanggan {
    as_of: NaiveDate,
    thresholds: &'static Ambang,
    counts: Vec<JumlahSegmen>,
    data: Vec<BarisSegmen>,
    page: i64,
    limit: i64,
    total: i64,
}

async fn segmen_pelanggan(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<SegmenQuery>,
) -> AppResult<Json<SegmenPelanggan>> {
    user.require(&[Role::Owner])?;

    let segmen_pilihan = match q
        .segment
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        None => None,
        Some(s) => Some(
            Segmen::parse(s)
                .ok_or_else(|| AppError::bad_request(format!("Segmen '{s}' tidak dikenal.")))?,
        ),
    };
    let asal = asal(q.source)?;
    let urutan = match q.sort.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => UrutanSegmen::parse(Some(s))
            .ok_or_else(|| AppError::bad_request(format!("Urutan '{s}' tidak dikenal.")))?,
        _ => UrutanSegmen::Nilai,
    };
    let cari = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    let limit = q
        .limit
        .unwrap_or(SEGMEN_LIMIT_BAKU)
        .clamp(1, SEGMEN_LIMIT_MAKS);
    let page = q.page.unwrap_or(1).max(1);

    let sekarang = hari_ini();
    let rfm = repo_segmen::rfm_semua(&state.pool, sekarang, AMBANG.window_days as i32).await?;
    let baris = segmen::jadikan_baris(rfm, sekarang, &AMBANG);
    let counts = segmen::hitung_per_segmen(&baris, asal.as_deref(), cari.as_deref());
    let tersaring = segmen::saring_urut(
        baris,
        &SaringanSegmen {
            segmen: segmen_pilihan,
            asal: asal.as_deref(),
            cari: cari.as_deref(),
        },
        urutan,
    );
    let total = tersaring.len() as i64;
    let data = tersaring
        .into_iter()
        .skip(((page - 1).saturating_mul(limit)) as usize)
        .take(limit as usize)
        .collect();

    Ok(Json(SegmenPelanggan {
        as_of: sekarang,
        thresholds: &AMBANG,
        counts,
        data,
        page,
        limit,
        total,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kanal_menerima_yang_sah_dan_kosong() {
        assert_eq!(kanal(None).unwrap(), None);
        assert_eq!(kanal(Some("  ".into())).unwrap(), None);
        assert_eq!(kanal(Some("toko".into())).unwrap(), Some("toko".into()));
        assert_eq!(
            kanal(Some(" shopee ".into())).unwrap(),
            Some("shopee".into())
        );
        assert_eq!(kanal(Some("tiktok".into())).unwrap(), Some("tiktok".into()));
    }

    #[test]
    fn kanal_menolak_yang_asing() {
        let galat = kanal(Some("lazada".into())).unwrap_err();
        assert!(format!("{galat:?}").contains("Kanal 'lazada' tidak dikenal."));
    }

    #[test]
    fn asal_menerima_yang_sah_dan_menolak_yang_asing() {
        assert_eq!(asal(None).unwrap(), None);
        assert_eq!(
            asal(Some("walk_in".into())).unwrap(),
            Some("walk_in".into())
        );
        assert_eq!(
            asal(Some("marketplace".into())).unwrap(),
            Some("marketplace".into())
        );
        let galat = asal(Some("web".into())).unwrap_err();
        assert!(format!("{galat:?}").contains("Asal 'web' tidak dikenal."));
    }

    #[test]
    fn kota_dibatasi_seratus_karakter() {
        assert_eq!(kota(Some("  ".into())).unwrap(), None);
        assert!(kota(Some("a".repeat(100))).unwrap().is_some());
        assert!(kota(Some("a".repeat(101))).is_err());
    }
}
