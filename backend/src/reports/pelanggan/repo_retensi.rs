//! Query akuisisi, kohort bulanan, dan jarak antar-pembelian.

use super::SaringanPelanggan;
use crate::error::AppResult;
use crate::reports::repo::Butir;
use chrono::{Datelike, Months, NaiveDate, NaiveDateTime};
use serde::Serialize;
use sqlx::PgPool;

#[derive(Debug, Serialize)]
pub struct TitikAkuisisi {
    pub start: NaiveDateTime,
    pub new_customers: i64,
    pub returning_customers: i64,
}

#[derive(Debug, Serialize)]
pub struct TrenAkuisisi {
    pub granularity: Butir,
    pub points: Vec<TitikAkuisisi>,
}

#[derive(Debug, Serialize)]
pub struct Kohort {
    pub month: NaiveDate,
    pub size: i64,
    pub retained: Vec<i64>,
}

#[derive(Debug, Serialize)]
pub struct KeranjangJarak {
    pub min_days: i32,
    pub max_days: Option<i32>,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct JarakBeli {
    pub median_days: Option<f64>,
    pub sample: i64,
    pub buckets: Vec<KeranjangJarak>,
}

/// Butir akuisisi memakai butir laporan penjualan, tetapi tanpa jam karena hari belanja tak punya jam.
pub fn butir_pelanggan(dari: NaiveDate, sampai: NaiveDate) -> Butir {
    match Butir::untuk(dari, sampai) {
        Butir::Jam => Butir::Hari,
        lain => lain,
    }
}

pub async fn akuisisi(
    pool: &PgPool,
    s: &SaringanPelanggan,
    dari: NaiveDate,
    sampai: NaiveDate,
) -> AppResult<TrenAkuisisi> {
    let butir = butir_pelanggan(dari, sampai);
    let (awal, akhir) = butir.deret(dari, sampai);
    let rows = sqlx::query!(
        r#"
        WITH hari AS (
            SELECT t.customer_id, (t.created_at AT TIME ZONE 'Asia/Jakarta')::date AS tgl
            FROM transactions t
            WHERE t.status = 'completed' AND t.customer_id IS NOT NULL
              AND ($1::text IS NULL OR t.sales_channel = $1)
              AND t.created_at < ($3::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta'
            GROUP BY 1, 2
        ),
        pertama AS (SELECT customer_id, min(tgl) AS tgl FROM hari GROUP BY 1),
        deret AS (
            SELECT generate_series($4::timestamp, $5::timestamp, ('1 ' || $6)::interval) AS awal
        ),
        agregat AS (
            SELECT date_trunc($6, h.tgl::timestamp) AS awal,
                   count(DISTINCT h.customer_id) FILTER (WHERE p.tgl = h.tgl) AS baru,
                   count(DISTINCT h.customer_id) FILTER (
                       WHERE p.tgl < GREATEST(date_trunc($6, h.tgl::timestamp)::date, $2::date)
                   ) AS kembali
            FROM hari h JOIN pertama p ON p.customer_id = h.customer_id
            WHERE h.tgl >= $2::date
            GROUP BY 1
        )
        SELECT d.awal AS "awal!",
               COALESCE(a.baru, 0)    AS "baru!",
               COALESCE(a.kembali, 0) AS "kembali!"
        FROM deret d LEFT JOIN agregat a ON a.awal = d.awal
        ORDER BY d.awal
        "#,
        s.channel.as_deref(),
        dari,
        sampai,
        awal,
        akhir,
        butir.sql(),
    )
    .fetch_all(pool)
    .await?;

    Ok(TrenAkuisisi {
        granularity: butir,
        points: rows
            .into_iter()
            .map(|r| TitikAkuisisi {
                start: r.awal,
                new_customers: r.baru,
                returning_customers: r.kembali,
            })
            .collect(),
    })
}

pub async fn kohort(
    pool: &PgPool,
    channel: Option<&str>,
    hari_ini: NaiveDate,
    bulan: u32,
) -> AppResult<Vec<Kohort>> {
    let awal = awal_kohort(hari_ini, bulan);
    let rows = sqlx::query!(
        r#"
        WITH aktif AS (
            SELECT DISTINCT t.customer_id,
                   date_trunc('month', t.created_at AT TIME ZONE 'Asia/Jakarta')::date AS bln
            FROM transactions t
            WHERE t.status = 'completed' AND t.customer_id IS NOT NULL
              AND ($1::text IS NULL OR t.sales_channel = $1)
        ),
        pertama AS (SELECT customer_id, min(bln) AS kohort FROM aktif GROUP BY 1)
        SELECT p.kohort AS "kohort!",
               ((extract(year FROM a.bln) - extract(year FROM p.kohort)) * 12
                 + extract(month FROM a.bln) - extract(month FROM p.kohort))::int AS "selisih!",
               count(*) AS "jumlah!"
        FROM aktif a JOIN pertama p ON p.customer_id = a.customer_id
        WHERE p.kohort >= $2::date
        GROUP BY 1, 2
        "#,
        channel,
        awal,
    )
    .fetch_all(pool)
    .await?;

    let baris: Vec<(NaiveDate, i32, i64)> = rows
        .into_iter()
        .map(|r| (r.kohort, r.selisih, r.jumlah))
        .collect();
    Ok(susun_kohort(&baris, awal, bulan))
}

fn awal_kohort(hari_ini: NaiveDate, bulan: u32) -> NaiveDate {
    let tanggal_satu = hari_ini.with_day(1).expect("tanggal 1 selalu ada");
    tanggal_satu
        .checked_sub_months(Months::new(bulan.saturating_sub(1)))
        .expect("bulan kohort dalam jangkauan tanggal")
}

pub fn susun_kohort(baris: &[(NaiveDate, i32, i64)], awal: NaiveDate, bulan: u32) -> Vec<Kohort> {
    (0..bulan)
        .map(|i| {
            let month = awal
                .checked_add_months(Months::new(i))
                .expect("bulan kohort dalam jangkauan tanggal");
            let mut retained = vec![0i64; (bulan - i) as usize];
            for &(kohort, selisih, jumlah) in baris {
                if kohort == month && selisih >= 0 && (selisih as usize) < retained.len() {
                    retained[selisih as usize] += jumlah;
                }
            }
            Kohort {
                month,
                size: retained[0],
                retained,
            }
        })
        .collect()
}

pub async fn jarak_beli(pool: &PgPool, s: &SaringanPelanggan) -> AppResult<JarakBeli> {
    let (dari, sampai) = s.jendela();
    let r = sqlx::query!(
        r#"
        WITH hari AS (
            SELECT t.customer_id, (t.created_at AT TIME ZONE 'Asia/Jakarta')::date AS tgl
            FROM transactions t
            WHERE t.status = 'completed' AND t.customer_id IS NOT NULL
              AND ($1::text IS NULL OR t.sales_channel = $1)
              AND ($3::date IS NULL OR t.created_at < ($3::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
            GROUP BY 1, 2
        ),
        jeda AS (
            SELECT tgl, tgl - lag(tgl) OVER (PARTITION BY customer_id ORDER BY tgl) AS hari_jeda
            FROM hari
        ),
        terpilih AS (
            SELECT hari_jeda FROM jeda
            WHERE hari_jeda IS NOT NULL AND ($2::date IS NULL OR tgl >= $2::date)
        )
        SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY hari_jeda::float8) AS median,
               count(*) AS "sampel!",
               count(*) FILTER (WHERE hari_jeda BETWEEN 1 AND 7)   AS "k1!",
               count(*) FILTER (WHERE hari_jeda BETWEEN 8 AND 14)  AS "k2!",
               count(*) FILTER (WHERE hari_jeda BETWEEN 15 AND 30) AS "k3!",
               count(*) FILTER (WHERE hari_jeda BETWEEN 31 AND 60) AS "k4!",
               count(*) FILTER (WHERE hari_jeda BETWEEN 61 AND 90) AS "k5!",
               count(*) FILTER (WHERE hari_jeda >= 91)             AS "k6!"
        FROM terpilih
        "#,
        s.channel.as_deref(),
        dari,
        sampai,
    )
    .fetch_one(pool)
    .await?;

    let jumlah = [r.k1, r.k2, r.k3, r.k4, r.k5, r.k6];
    let batas: [(i32, Option<i32>); 6] = [
        (1, Some(7)),
        (8, Some(14)),
        (15, Some(30)),
        (31, Some(60)),
        (61, Some(90)),
        (91, None),
    ];
    Ok(JarakBeli {
        median_days: r.median,
        sample: r.sampel,
        buckets: batas
            .into_iter()
            .zip(jumlah)
            .map(|((min_days, max_days), count)| KeranjangJarak {
                min_days,
                max_days,
                count,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tgl(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn butir_pelanggan_mengganti_jam_dengan_hari() {
        let d = tgl(2026, 11, 5);
        assert_eq!(butir_pelanggan(d, d), Butir::Hari);
    }

    #[test]
    fn butir_pelanggan_hari_dan_bulan() {
        assert_eq!(
            butir_pelanggan(tgl(2026, 11, 1), tgl(2026, 11, 30)),
            Butir::Hari
        );
        assert_eq!(
            butir_pelanggan(tgl(2026, 1, 1), tgl(2026, 11, 30)),
            Butir::Bulan
        );
    }

    #[test]
    fn awal_kohort_mundur_sebelas_bulan() {
        assert_eq!(awal_kohort(tgl(2026, 11, 30), 12), tgl(2025, 12, 1));
        assert_eq!(awal_kohort(tgl(2026, 3, 9), 12), tgl(2025, 4, 1));
    }

    #[test]
    fn susun_kohort_panjang_larik_dan_awal_sama_dengan_ukuran() {
        let awal = tgl(2025, 12, 1);
        let baris = [
            (tgl(2025, 12, 1), 0, 5),
            (tgl(2025, 12, 1), 3, 2),
            (tgl(2026, 11, 1), 0, 4),
        ];
        let hasil = susun_kohort(&baris, awal, 12);
        assert_eq!(hasil.len(), 12);
        for (i, k) in hasil.iter().enumerate() {
            assert_eq!(k.retained.len(), 12 - i);
            assert_eq!(k.retained[0], k.size);
        }
        assert_eq!(hasil[0].month, tgl(2025, 12, 1));
        assert_eq!(hasil[0].retained[..4], [5, 0, 0, 2]);
        assert_eq!(hasil[11].month, tgl(2026, 11, 1));
        assert_eq!(hasil[11].retained, vec![4]);
    }

    #[test]
    fn susun_kohort_kohort_kosong_tetap_ada_dengan_nol() {
        let hasil = susun_kohort(&[], tgl(2025, 12, 1), 12);
        assert_eq!(hasil.len(), 12);
        assert!(hasil
            .iter()
            .all(|k| k.size == 0 && k.retained.iter().all(|&n| n == 0)));
    }

    #[test]
    fn susun_kohort_abaikan_selisih_di_luar_panjang_dan_kohort_asing() {
        let awal = tgl(2025, 12, 1);
        let baris = [
            (tgl(2026, 11, 1), 1, 9),
            (tgl(2025, 11, 1), 0, 9),
            (tgl(2025, 12, 1), -1, 9),
        ];
        let hasil = susun_kohort(&baris, awal, 12);
        assert!(hasil.iter().all(|k| k.size == 0));
        assert_eq!(hasil[11].retained, vec![0]);
    }
}
