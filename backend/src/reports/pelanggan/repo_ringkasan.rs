//! Query ringkasan, kanal, waktu, wilayah, dan produk favorit pelanggan.

use super::SaringanPelanggan;
use crate::error::AppResult;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct RingkasanPelanggan {
    pub customer_total: i64,
    pub active_customers: i64,
    pub new_customers: i64,
    pub repeat_customers: i64,
    pub transaction_count: i64,
    pub identified_transaction_count: i64,
    pub revenue: Decimal,
    pub identified_revenue: Decimal,
}

#[derive(Debug, Serialize)]
pub struct NilaiSeumur {
    pub customer_count: i64,
    pub revenue: Decimal,
    pub gross_profit: Decimal,
    pub items_without_cost: i64,
}

#[derive(Debug, Serialize)]
pub struct KanalPelanggan {
    pub channel: String,
    pub active_customers: i64,
    pub new_customers: i64,
    pub repeat_customers: i64,
    pub transaction_count: i64,
    pub identified_transaction_count: i64,
    pub revenue: Decimal,
    pub identified_revenue: Decimal,
}

#[derive(Debug, Serialize)]
pub struct SelWaktu {
    pub weekday: i32,
    pub hour: i32,
    pub transaction_count: i64,
    pub revenue: Decimal,
}

#[derive(Debug, Serialize)]
pub struct BarisWilayah {
    pub name: Option<String>,
    pub customer_count: i64,
    pub transaction_count: i64,
    pub revenue: Decimal,
}

#[derive(Debug, Serialize)]
pub struct ProdukFavorit {
    pub product_id: Option<Uuid>,
    pub name: String,
    pub customer_count: i64,
    pub qty: i64,
    pub revenue: Decimal,
}

pub async fn ringkasan(pool: &PgPool, s: &SaringanPelanggan) -> AppResult<RingkasanPelanggan> {
    let (dari, sampai) = s.jendela();
    let kanal = s.channel.as_deref();

    let customer_total = sqlx::query_scalar!(r#"SELECT COUNT(*) AS "n!" FROM customers"#)
        .fetch_one(pool)
        .await?;

    let total = sqlx::query!(
        r#"
        SELECT COUNT(*) AS "transaction_count!",
               COUNT(*) FILTER (WHERE t.customer_id IS NOT NULL) AS "identified_transaction_count!",
               COALESCE(SUM(t.subtotal - t.discount_amount), 0) AS "revenue!",
               COALESCE(SUM(t.subtotal - t.discount_amount)
                        FILTER (WHERE t.customer_id IS NOT NULL), 0) AS "identified_revenue!"
        FROM transactions t
        WHERE t.status = 'completed'
          AND ($1::date IS NULL
               OR t.created_at >= $1::date::timestamp AT TIME ZONE 'Asia/Jakarta')
          AND ($2::date IS NULL
               OR t.created_at < ($2::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
          AND ($3::text IS NULL OR t.sales_channel = $3)
        "#,
        dari,
        sampai,
        kanal
    )
    .fetch_one(pool)
    .await?;

    let orang = sqlx::query!(
        r#"
        WITH hari AS (
            SELECT t.customer_id, (t.created_at AT TIME ZONE 'Asia/Jakarta')::date AS tgl
            FROM transactions t
            WHERE t.status = 'completed' AND t.customer_id IS NOT NULL
              AND ($3::text IS NULL OR t.sales_channel = $3)
              AND ($2::date IS NULL
                   OR t.created_at < ($2::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
            GROUP BY 1, 2
        ),
        orang AS (
            SELECT customer_id, min(tgl) AS pertama, count(*) AS hari_total,
                   count(*) FILTER (WHERE $1::date IS NULL OR tgl >= $1::date) AS hari_periode
            FROM hari GROUP BY 1
        )
        SELECT count(*) FILTER (WHERE hari_periode > 0) AS "active!",
               count(*) FILTER (WHERE $1::date IS NULL OR pertama >= $1::date) AS "new!",
               count(*) FILTER (WHERE hari_periode > 0 AND hari_total >= 2) AS "repeat!"
        FROM orang
        "#,
        dari,
        sampai,
        kanal
    )
    .fetch_one(pool)
    .await?;

    Ok(RingkasanPelanggan {
        customer_total,
        active_customers: orang.active,
        new_customers: orang.new,
        repeat_customers: orang.repeat,
        transaction_count: total.transaction_count,
        identified_transaction_count: total.identified_transaction_count,
        revenue: total.revenue,
        identified_revenue: total.identified_revenue,
    })
}

pub async fn nilai_seumur(pool: &PgPool, channel: Option<&str>) -> AppResult<NilaiSeumur> {
    let jual = sqlx::query!(
        r#"
        SELECT COUNT(DISTINCT t.customer_id) AS "customer_count!",
               COALESCE(SUM(t.subtotal - t.discount_amount), 0) AS "revenue!",
               COALESCE(SUM(t.platform_fee_total), 0) AS "platform_fees!",
               COALESCE(SUM(t.shipping_subsidy), 0) AS "shipping_subsidy!"
        FROM transactions t
        WHERE t.status = 'completed' AND t.customer_id IS NOT NULL
          AND ($1::text IS NULL OR t.sales_channel = $1)
        "#,
        channel
    )
    .fetch_one(pool)
    .await?;

    let pokok = sqlx::query!(
        r#"
        SELECT COALESCE(SUM(ABS(sa.change_qty) * COALESCE(pb.purchase_price, p.cost_price, 0)), 0) AS "cogs!",
               COUNT(*) FILTER (WHERE COALESCE(pb.purchase_price, p.cost_price) IS NULL) AS "tanpa_pokok!"
        FROM stock_adjustments sa
        JOIN transactions t ON t.id = sa.reference_id
        LEFT JOIN product_batches pb ON pb.id = sa.batch_id
        LEFT JOIN products p ON p.id = sa.product_id
        WHERE sa.reason = 'sale' AND sa.change_qty < 0 AND sa.reference_type = 'transaction'
          AND t.status = 'completed' AND t.customer_id IS NOT NULL
          AND ($1::text IS NULL OR t.sales_channel = $1)
        "#,
        channel
    )
    .fetch_one(pool)
    .await?;

    Ok(NilaiSeumur {
        customer_count: jual.customer_count,
        revenue: jual.revenue,
        gross_profit: jual.revenue - pokok.cogs - jual.platform_fees - jual.shipping_subsidy,
        items_without_cost: pokok.tanpa_pokok,
    })
}

pub async fn per_kanal(pool: &PgPool, s: &SaringanPelanggan) -> AppResult<Vec<KanalPelanggan>> {
    let mut hasil = Vec::with_capacity(3);
    for kanal in ["toko", "shopee", "tiktok"] {
        let saringan = SaringanPelanggan {
            rentang: s.rentang.clone(),
            channel: Some(kanal.to_string()),
        };
        let r = ringkasan(pool, &saringan).await?;
        hasil.push(KanalPelanggan {
            channel: kanal.to_string(),
            active_customers: r.active_customers,
            new_customers: r.new_customers,
            repeat_customers: r.repeat_customers,
            transaction_count: r.transaction_count,
            identified_transaction_count: r.identified_transaction_count,
            revenue: r.revenue,
            identified_revenue: r.identified_revenue,
        });
    }
    Ok(hasil)
}

pub async fn peta_waktu(pool: &PgPool, s: &SaringanPelanggan) -> AppResult<Vec<SelWaktu>> {
    if s.channel.as_deref().is_some_and(|k| k != "toko") {
        return Ok(Vec::new());
    }
    let (dari, sampai) = s.jendela();
    let rows = sqlx::query!(
        r#"
        SELECT EXTRACT(ISODOW FROM t.created_at AT TIME ZONE 'Asia/Jakarta')::int AS "weekday!",
               EXTRACT(HOUR FROM t.created_at AT TIME ZONE 'Asia/Jakarta')::int AS "hour!",
               COUNT(*) AS "transaction_count!",
               COALESCE(SUM(t.subtotal - t.discount_amount), 0) AS "revenue!"
        FROM transactions t
        WHERE t.status = 'completed' AND t.sales_channel = 'toko'
          AND ($1::date IS NULL
               OR t.created_at >= $1::date::timestamp AT TIME ZONE 'Asia/Jakarta')
          AND ($2::date IS NULL
               OR t.created_at < ($2::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
        GROUP BY 1, 2
        ORDER BY 1, 2
        "#,
        dari,
        sampai
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| SelWaktu {
            weekday: r.weekday,
            hour: r.hour,
            transaction_count: r.transaction_count,
            revenue: r.revenue,
        })
        .collect())
}

pub async fn wilayah(
    pool: &PgPool,
    s: &SaringanPelanggan,
    kota: Option<&str>,
    batas: i64,
) -> AppResult<(Vec<BarisWilayah>, i64)> {
    let (dari, sampai) = s.jendela();
    let rows = sqlx::query!(
        r#"
        WITH kelompok AS (
            SELECT CASE WHEN $4::text IS NULL THEN NULLIF(upper(btrim(c.city)), '')
                        ELSE NULLIF(upper(btrim(c.district)), '') END AS nama,
                   COUNT(DISTINCT t.customer_id) AS pelanggan,
                   COUNT(*) AS transaksi,
                   COALESCE(SUM(t.subtotal - t.discount_amount), 0) AS omzet
            FROM transactions t
            JOIN customers c ON c.id = t.customer_id
            WHERE t.status = 'completed'
              AND ($1::date IS NULL
                   OR t.created_at >= $1::date::timestamp AT TIME ZONE 'Asia/Jakarta')
              AND ($2::date IS NULL
                   OR t.created_at < ($2::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
              AND ($3::text IS NULL OR t.sales_channel = $3)
              AND ($4::text IS NULL OR upper(btrim(c.city)) = upper(btrim($4)))
            GROUP BY 1
        )
        SELECT nama AS name,
               pelanggan AS "customer_count!",
               transaksi AS "transaction_count!",
               omzet AS "revenue!",
               COUNT(*) OVER () AS "total!"
        FROM kelompok
        ORDER BY omzet DESC, nama NULLS LAST
        LIMIT $5
        "#,
        dari,
        sampai,
        s.channel.as_deref(),
        kota,
        batas
    )
    .fetch_all(pool)
    .await?;

    let total = rows.first().map_or(0, |r| r.total);
    let baris = rows
        .into_iter()
        .map(|r| BarisWilayah {
            name: r.name,
            customer_count: r.customer_count,
            transaction_count: r.transaction_count,
            revenue: r.revenue,
        })
        .collect();
    Ok((baris, total))
}

pub async fn produk_favorit(
    pool: &PgPool,
    s: &SaringanPelanggan,
    batas: i64,
) -> AppResult<Vec<ProdukFavorit>> {
    let (dari, sampai) = s.jendela();
    let rows = sqlx::query!(
        r#"
        SELECT ti.product_id AS product_id,
               max(ti.product_name_snapshot) AS "name!",
               COUNT(DISTINCT t.customer_id) AS "customer_count!",
               SUM(ti.qty)::bigint AS "qty!",
               COALESCE(SUM(ti.subtotal), 0) AS "revenue!"
        FROM transaction_items ti
        JOIN transactions t ON t.id = ti.transaction_id
        WHERE t.status = 'completed' AND t.customer_id IS NOT NULL
          AND ($1::date IS NULL
               OR t.created_at >= $1::date::timestamp AT TIME ZONE 'Asia/Jakarta')
          AND ($2::date IS NULL
               OR t.created_at < ($2::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
          AND ($3::text IS NULL OR t.sales_channel = $3)
        GROUP BY ti.product_id, CASE WHEN ti.product_id IS NULL THEN ti.product_name_snapshot END
        ORDER BY "customer_count!" DESC, "revenue!" DESC
        LIMIT $4
        "#,
        dari,
        sampai,
        s.channel.as_deref(),
        batas
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|r| ProdukFavorit {
            product_id: r.product_id,
            name: r.name,
            customer_count: r.customer_count,
            qty: r.qty,
            revenue: r.revenue,
        })
        .collect())
}
