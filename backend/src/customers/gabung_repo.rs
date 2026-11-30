//! SQL penggabungan pelanggan duplikat: data, pratinjau pindahan, penggabungan, dan calon duplikat.

use super::gabung::{self, DataPelanggan};
use crate::error::{AppError, AppResult};
use serde::Serialize;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq, Eq)]
pub struct Pindahan {
    pub transactions: i64,
    pub voided_transactions: i64,
    pub orders: i64,
    pub aliases: i64,
}

#[derive(Debug, Clone, Copy)]
pub struct Harapan {
    pub transactions: i64,
    pub orders: i64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct HasilGabung {
    pub moved_transactions: i64,
    pub moved_orders: i64,
}

#[derive(Debug, Serialize)]
pub struct Kandidat {
    pub id: Uuid,
    pub reasons: Vec<String>,
}

pub async fn ambil_data(pool: &PgPool, id: Uuid) -> AppResult<Option<DataPelanggan>> {
    let data = sqlx::query_as!(
        DataPelanggan,
        r#"
        SELECT id, name, phone, email, address, city, district,
               external_username, external_customer_ref, source, created_at
        FROM customers
        WHERE id = $1
        "#,
        id
    )
    .fetch_optional(pool)
    .await?;
    Ok(data)
}

pub async fn hitung_pindahan(pool: &PgPool, duplikat: Uuid) -> AppResult<Pindahan> {
    let baris = sqlx::query!(
        r#"
        SELECT
            (SELECT count(*) FROM transactions WHERE customer_id = $1 AND status = 'completed') AS "transactions!",
            (SELECT count(*) FROM transactions WHERE customer_id = $1 AND status = 'voided') AS "voided_transactions!",
            (SELECT count(*) FROM external_orders WHERE customer_id = $1) AS "orders!",
            (SELECT count(*) FROM customer_aliases WHERE customer_id = $1) AS "aliases!"
        "#,
        duplikat
    )
    .fetch_one(pool)
    .await?;
    Ok(Pindahan {
        transactions: baris.transactions,
        voided_transactions: baris.voided_transactions,
        orders: baris.orders,
        aliases: baris.aliases,
    })
}

pub async fn gabungkan(
    pool: &PgPool,
    utama: Uuid,
    duplikat: Uuid,
    oleh: Uuid,
    harapan: Harapan,
) -> AppResult<HasilGabung> {
    gabung::periksa_pasangan(utama, duplikat)?;

    let mut tx = pool.begin().await?;

    // Urutan id tetap mencegah deadlock dua penggabungan yang bersilang.
    let kunci = sqlx::query_as!(
        DataPelanggan,
        r#"
        SELECT id, name, phone, email, address, city, district,
               external_username, external_customer_ref, source, created_at
        FROM customers
        WHERE id = ANY($1)
        ORDER BY id
        FOR UPDATE
        "#,
        &[utama, duplikat][..]
    )
    .fetch_all(&mut *tx)
    .await?;
    let data_utama = kunci
        .iter()
        .find(|d| d.id == utama)
        .ok_or_else(|| AppError::not_found("Pelanggan utama tidak ditemukan."))?;
    let data_duplikat = kunci
        .iter()
        .find(|d| d.id == duplikat)
        .ok_or_else(|| AppError::not_found("Pelanggan duplikat tidak ditemukan."))?;

    let jumlah = sqlx::query!(
        r#"
        SELECT
            (SELECT count(*) FROM transactions WHERE customer_id = $1) AS "transactions!",
            (SELECT count(*) FROM external_orders WHERE customer_id = $1) AS "orders!"
        "#,
        duplikat
    )
    .fetch_one(&mut *tx)
    .await?;
    if jumlah.transactions != harapan.transactions || jumlah.orders != harapan.orders {
        return Err(AppError::conflict(
            "Riwayat pelanggan duplikat berubah sejak pratinjau dibuka; periksa pratinjaunya lagi.",
        ));
    }

    let (isian, _) = gabung::rencana(data_utama, data_duplikat);
    let alias = gabung::alias_dari(data_duplikat);
    let jejak = gabung::snapshot(data_duplikat);

    let moved_transactions = sqlx::query!(
        "UPDATE transactions SET customer_id = $1 WHERE customer_id = $2",
        utama,
        duplikat
    )
    .execute(&mut *tx)
    .await?
    .rows_affected() as i64;

    let moved_orders = sqlx::query!(
        "UPDATE external_orders SET customer_id = $1, updated_at = now() WHERE customer_id = $2",
        utama,
        duplikat
    )
    .execute(&mut *tx)
    .await?
    .rows_affected() as i64;

    sqlx::query!(
        r#"
        UPDATE customers
        SET name = $2, phone = $3, email = $4, address = $5, city = $6, district = $7,
            external_username = $8, external_customer_ref = $9, source = $10,
            created_at = $11, updated_at = now()
        WHERE id = $1
        "#,
        utama,
        isian.name,
        isian.phone,
        isian.email,
        isian.address,
        isian.city,
        isian.district,
        isian.external_username,
        isian.external_customer_ref,
        isian.source,
        isian.created_at
    )
    .execute(&mut *tx)
    .await?;

    // Wajib sebelum DELETE karena customer_aliases memakai ON DELETE CASCADE.
    sqlx::query!(
        "UPDATE customer_aliases SET customer_id = $1 WHERE customer_id = $2",
        utama,
        duplikat
    )
    .execute(&mut *tx)
    .await?;

    if let Some((nama, alamat)) = alias {
        sqlx::query!(
            r#"
            INSERT INTO customer_aliases (customer_id, name, address)
            VALUES ($1, $2, $3)
            ON CONFLICT (name, address) DO UPDATE SET customer_id = EXCLUDED.customer_id
            "#,
            utama,
            nama,
            alamat
        )
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query!(
        r#"
        INSERT INTO customer_merges
            (kept_customer_id, merged_customer_id, merged_snapshot, moved_transactions, moved_orders, merged_by)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
        utama,
        duplikat,
        jejak,
        moved_transactions as i32,
        moved_orders as i32,
        oleh
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query!("DELETE FROM customers WHERE id = $1", duplikat)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(HasilGabung {
        moved_transactions,
        moved_orders,
    })
}

pub async fn kandidat(pool: &PgPool, id: Uuid, batas: i64) -> AppResult<Vec<Kandidat>> {
    let baris = sqlx::query!(
        r#"
        WITH norm AS (
            SELECT c.id, c.name, c.city, c.district,
                   NULLIF(btrim(c.address), '') AS alamat,
                   NULLIF(lower(btrim(c.name)), '') AS nama_norm,
                   NULLIF(regexp_replace(regexp_replace(COALESCE(c.phone, ''), '\D', '', 'g'), '^62', '0'), '') AS telp
            FROM customers c
        ),
        cek AS (
            SELECT o.id,
                   (o.telp IS NOT NULL AND o.telp = me.telp) AS telepon_sama,
                   (o.nama_norm IS NOT NULL AND o.nama_norm = me.nama_norm) AS nama_sama,
                   (o.nama_norm IS DISTINCT FROM me.nama_norm
                    AND o.name IS NOT NULL AND me.name IS NOT NULL
                    AND similarity(o.name, me.name) >= 0.5
                    AND ((o.city IS NOT NULL AND lower(btrim(o.city)) = lower(btrim(me.city)))
                         OR (o.district IS NOT NULL AND lower(btrim(o.district)) = lower(btrim(me.district)))
                         OR (o.alamat IS NOT NULL AND o.alamat = me.alamat))) AS nama_mirip,
                   (o.alamat IS NOT NULL AND o.alamat = me.alamat) AS alamat_sama,
                   COALESCE(similarity(o.name, me.name), 0) AS kemiripan
            FROM norm o
            CROSS JOIN (SELECT * FROM norm WHERE id = $1) me
            WHERE o.id <> $1
        )
        SELECT id AS "id!",
               COALESCE(telepon_sama, false) AS "telepon_sama!",
               COALESCE(nama_sama, false) AS "nama_sama!",
               COALESCE(nama_mirip, false) AS "nama_mirip!",
               COALESCE(alamat_sama, false) AS "alamat_sama!"
        FROM cek
        WHERE telepon_sama OR nama_sama OR nama_mirip OR alamat_sama
        ORDER BY telepon_sama DESC,
                 (telepon_sama::int + nama_sama::int + nama_mirip::int + alamat_sama::int) DESC,
                 kemiripan DESC, id
        LIMIT $2
        "#,
        id,
        batas
    )
    .fetch_all(pool)
    .await?;

    Ok(baris
        .into_iter()
        .map(|b| {
            let mut reasons = Vec::new();
            if b.telepon_sama {
                reasons.push("telepon_sama".to_string());
            }
            if b.nama_sama {
                reasons.push("nama_sama".to_string());
            }
            if b.nama_mirip {
                reasons.push("nama_mirip".to_string());
            }
            if b.alamat_sama {
                reasons.push("alamat_sama".to_string());
            }
            Kandidat { id: b.id, reasons }
        })
        .collect())
}
