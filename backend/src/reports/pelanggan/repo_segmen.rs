//! Query RFM semua pelanggan.

use super::segmen::PelangganRfm;
use crate::error::AppResult;
use chrono::NaiveDate;
use sqlx::PgPool;

pub async fn rfm_semua(
    pool: &PgPool,
    hari_ini: NaiveDate,
    jendela_hari: i32,
) -> AppResult<Vec<PelangganRfm>> {
    let rows = sqlx::query_as!(
        PelangganRfm,
        r#"
        WITH hari AS (
            SELECT t.customer_id, (t.created_at AT TIME ZONE 'Asia/Jakarta')::date AS tgl,
                   SUM(t.subtotal - t.discount_amount) AS omzet
            FROM transactions t
            WHERE t.status = 'completed' AND t.customer_id IS NOT NULL
            GROUP BY 1, 2
        )
        SELECT c.id, c.name, c.phone, c.city, c.district, c.source,
               min(h.tgl) AS first_purchase, max(h.tgl) AS last_purchase,
               count(h.tgl) FILTER (WHERE h.tgl > $1::date - $2::int) AS "purchase_days_window!",
               count(h.tgl) AS "purchase_days_total!",
               COALESCE(SUM(h.omzet) FILTER (WHERE h.tgl > $1::date - $2::int), 0) AS "revenue_window!",
               COALESCE(SUM(h.omzet), 0) AS "revenue_total!"
        FROM customers c
        LEFT JOIN hari h ON h.customer_id = c.id
        GROUP BY c.id
        "#,
        hari_ini,
        jendela_hari
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
