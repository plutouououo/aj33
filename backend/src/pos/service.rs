//! Checkout POS; dua risiko utama: request terkirim dua kali (dijaga `Idempotency-Key` + sidik jari isi) dan barang sama dipindai dua kali (digabung sebelum cek stok di `stock.rs`).

use super::repo::{self, NewTransaction, NewTransactionItem, Transaction as TxRow};
use crate::error::{AppError, AppResult};
use crate::marketplace::normalkan_nomor_pesanan;
use crate::settings;
use crate::stock::{self, StockLine, StockReason};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentMethod {
    Cash,
    Transfer,
    Qris,
    Ewallet,
}

impl PaymentMethod {
    fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Transfer => "transfer",
            Self::Qris => "qris",
            Self::Ewallet => "ewallet",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransactionType {
    WalkIn,
    PreOrder,
}

impl TransactionType {
    fn as_str(self) -> &'static str {
        match self {
            Self::WalkIn => "walk_in",
            Self::PreOrder => "pre_order",
        }
    }
}

/// Kanal penjualan menentukan daftar harga (Shopee/Tokopedia dicatat manual di kasir, tanpa kanal selisih harga jadi laba palsu); `Tiktok` mencakup Tokopedia mengikuti `products.price_tiktok`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SalesChannel {
    Toko,
    Shopee,
    Tiktok,
}

impl SalesChannel {
    fn as_str(self) -> &'static str {
        match self {
            Self::Toko => "toko",
            Self::Shopee => "shopee",
            Self::Tiktok => "tiktok",
        }
    }

    /// Shopee dan Tokopedia dicatat sebagai pesanan yang uangnya sudah diterima lewat e-wallet marketplace, dan ongkirnya urusan marketplace.
    fn marketplace(self) -> bool {
        !matches!(self, Self::Toko)
    }

    /// Grosir bila qty pack LEBIH dari batas produk di kanal itu, atau batas bawaan bila produk tak mengaturnya (tepat di batas masih ecer); grosir kanal yang kosong berarti ecer kanal itu, dan ecer marketplace yang kosong jatuh ke ecer toko, bukan nol (migrasi 0005, 0031, 0033, 0036).
    fn harga(self, produk: &stock::LockedProduct, qty: i32, batas_bawaan: i32) -> Decimal {
        let (ecer, grosir, batas_produk) = match self {
            Self::Toko => (
                produk.price,
                produk.price_wholesale,
                produk.wholesale_threshold_qty,
            ),
            Self::Shopee => (
                produk.price_shopee.unwrap_or(produk.price),
                produk.price_shopee_wholesale,
                produk.wholesale_threshold_qty_shopee,
            ),
            Self::Tiktok => (
                produk.price_tiktok.unwrap_or(produk.price),
                produk.price_tiktok_wholesale,
                produk.wholesale_threshold_qty_tiktok,
            ),
        };
        match grosir {
            Some(grosir) if qty > batas_produk.unwrap_or(batas_bawaan) => grosir,
            _ => ecer,
        }
    }
}

/// Tarif PPh dan biaya proses mengikuti `get_escrow_detail` Shopee (migrasi 0018) dan sama di Tokopedia/TikTok (migrasi 0038); persen lainnya diatur owner di `pricing_settings`; fungsi karena `Decimal::new` bukan `const fn`.
pub fn pph_umkm_persen() -> Decimal {
    Decimal::new(5, 3) // 0,5%
}
pub fn biaya_proses_pesanan() -> Decimal {
    Decimal::new(1250, 0)
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct CheckoutItem {
    pub product_id: Uuid,
    pub qty: i32,
    /// Batch yang dipilih kasir; tak disebut berarti FEFO (kedaluwarsa terdekat dulu).
    #[serde(default)]
    pub batch_id: Option<Uuid>,
}

#[derive(Debug)]
pub struct CheckoutInput {
    pub idempotency_key: String,
    pub transaction_type: TransactionType,
    pub customer_id: Option<Uuid>,
    pub payment_method: PaymentMethod,
    /// Daftar harga yang dipakai. Menentukan `unit_price` tiap baris struk.
    pub sales_channel: SalesChannel,
    /// Nomor pesanan marketplace; wajib untuk kanal marketplace, diabaikan untuk kanal toko.
    pub marketplace_order_no: Option<String>,
    pub amount_paid: Option<Decimal>,
    /// Ongkos kirim; `None` berarti nol, diabaikan untuk `SalesChannel::Shopee` (lihat `checkout`).
    pub shipping_cost: Option<Decimal>,
    /// Diskon ongkir: toko menanggung seluruh ongkir (jadi beban toko, pembeli tak membayarnya); tanpa ini ongkir ditagih ke pembeli. Diabaikan bila ongkir nol (migrasi 0023).
    pub shipping_borne_by_store: bool,
    /// Persentase `commission_fee` Shopee sebagai pecahan, hanya `SalesChannel::Shopee`; `None` jatuh ke komisi di `pricing_settings` (Tokopedia selalu dari pengaturan).
    pub platform_commission_fee_percent: Option<Decimal>,
    /// Persentase `service_fee` Shopee (opsional); `None` jatuh ke biaya layanan di `pricing_settings`.
    pub platform_service_fee_percent: Option<Decimal>,
    pub items: Vec<CheckoutItem>,
    pub cashier_user_id: Uuid,
}

/// Uang dibulatkan 2 desimal sebelum disimpan agar angka struk tak meleset sen dari yang tercatat.
fn uang(nilai: Decimal) -> Decimal {
    nilai.round_dp(2)
}

/// Biaya Shopee dibulatkan ke rupiah penuh dengan `MidpointAwayFromZero` agar sama dengan `Math.round` di kasir.astro (,50 ke atas), bukan default `round_dp` ke genap.
fn rupiah_bulat(nilai: Decimal) -> Decimal {
    nilai.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero)
}

/// Nominal uang untuk sidik jari selalu dua desimal: `70000` (JSON) dan `70000.00` (NUMERIC) sama untuk `Decimal` tapi beda teks, dan tanpa penyeragaman kirim ulang sah ditolak sebagai "isi berbeda".
fn sidik_uang(nilai: Option<Decimal>) -> String {
    nilai
        .map(|v| format!("{v:.2}"))
        .unwrap_or_else(|| "null".into())
}

/// Seperti `sidik_uang` tapi persentase dengan 4 desimal (0,1725), untuk `platform_commission_fee_percent`/`platform_service_fee_percent`.
fn sidik_persen(nilai: Decimal) -> String {
    format!("{nilai:.4}")
}

/// Pecahan potongan platform yang berlaku pada satu transaksi; nol untuk komponen yang tak dikenal kanalnya (migrasi 0018, 0038).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Persen {
    /// `commission_fee` Shopee atau "Biaya komisi platform" Tokopedia.
    komisi: Decimal,
    /// `service_fee` Shopee, nol di Tokopedia.
    layanan: Decimal,
    /// "Komisi dinamis" Tokopedia, nol di Shopee.
    komisi_dinamis: Decimal,
}

/// Potongan platform dalam rupiah penuh, tiap komponen dibulatkan sendiri seperti rincian penyelesaian marketplace.
#[derive(Debug, PartialEq)]
struct Potongan {
    komisi: Decimal,
    layanan: Decimal,
    komisi_dinamis: Decimal,
    logistik: Decimal,
    pph: Decimal,
    proses: Decimal,
}

impl Potongan {
    /// Persen toko nol dan biaya proses hanya marketplace, jadi kanal toko menghasilkan PPh saja (lihat `memotong_tagihan`); logistik rupiah tetap per transaksi, bukan persen omzet.
    fn hitung(kanal: SalesChannel, basis: Decimal, persen: &Persen, logistik: Decimal) -> Self {
        Self {
            komisi: rupiah_bulat(basis * persen.komisi),
            layanan: rupiah_bulat(basis * persen.layanan),
            komisi_dinamis: rupiah_bulat(basis * persen.komisi_dinamis),
            logistik: rupiah_bulat(logistik),
            pph: rupiah_bulat(basis * pph_umkm_persen()),
            proses: if kanal.marketplace() {
                biaya_proses_pesanan()
            } else {
                Decimal::ZERO
            },
        }
    }

    /// Yang dikurangkan dari `total_amount`: seluruh potongan marketplace, tapi PPh kanal toko tidak karena pembeli membayar penuh.
    fn memotong_tagihan(&self, kanal: SalesChannel) -> Decimal {
        let pph = if kanal.marketplace() {
            self.pph
        } else {
            Decimal::ZERO
        };
        self.komisi + self.layanan + self.komisi_dinamis + self.logistik + self.proses + pph
    }
}

/// Bahan sidik jari berupa struct, bukan argumen, karena delapan isinya setengah bertipe sama dan pertukaran di satu pemanggil akan menolak kirim ulang sah.
struct Bahan<'a> {
    /// Ikut sidik jari agar kirim ulang dengan nomor lain ditolak sebagai isi berbeda.
    nomor_marketplace: Option<&'a str>,
    transaction_type: TransactionType,
    sales_channel: SalesChannel,
    customer_id: Option<Uuid>,
    payment_method: PaymentMethod,
    amount_paid: Option<Decimal>,
    shipping_cost: Decimal,
    shipping_borne_by_store: bool,
    /// Nol di kanal toko; diikutkan karena persen berbeda berarti biaya tersimpan berbeda (migrasi 0018, 0038).
    persen: Persen,
    /// Rupiah tetap per transaksi, nol di luar Tokopedia.
    logistik: Decimal,
    items: &'a [(Uuid, i32)],
}

/// Sidik jari isi transaksi untuk mendeteksi `Idempotency-Key` dipakai ulang dengan isi berbeda; bahannya hanya yang tersimpan di DB agar bisa dihitung ulang dari baris lama, dan item diurutkan.
fn sidik_jari(bahan: &Bahan<'_>) -> String {
    let mut urut: Vec<(Uuid, i32)> = bahan.items.to_vec();
    urut.sort_unstable();

    let mut hasher = Sha256::new();
    hasher.update(bahan.transaction_type.as_str().as_bytes());
    hasher.update(b"|");
    // Kanal wajib ikut karena menentukan daftar harga: keranjang sama di kanal berbeda adalah tagihan berbeda.
    hasher.update(bahan.sales_channel.as_str().as_bytes());
    hasher.update(b"|");
    hasher.update(
        bahan
            .customer_id
            .map(|c| c.to_string())
            .unwrap_or_else(|| "null".into())
            .as_bytes(),
    );
    hasher.update(b"|");
    hasher.update(bahan.payment_method.as_str().as_bytes());
    hasher.update(b"|");
    hasher.update(sidik_uang(bahan.amount_paid).as_bytes());
    hasher.update(b"|");
    // Ongkir wajib ikut; tanpanya kirim ulang dengan ongkir baru dianggap kembar dan layar menampilkan struk kurang ongkir tanpa galat.
    hasher.update(sidik_uang(Some(bahan.shipping_cost)).as_bytes());
    hasher.update(b"|");
    // Siapa penanggung ongkir wajib ikut: tanpanya kirim ulang setelah diskon ongkir diberikan dijawab struk lama yang masih menagih ongkir ke pembeli.
    hasher.update(if bahan.shipping_borne_by_store {
        b"1"
    } else {
        b"0"
    });
    hasher.update(b"|");
    hasher.update(sidik_persen(bahan.persen.komisi).as_bytes());
    hasher.update(b"|");
    hasher.update(sidik_persen(bahan.persen.layanan).as_bytes());
    hasher.update(b"|");
    hasher.update(sidik_persen(bahan.persen.komisi_dinamis).as_bytes());
    hasher.update(b"|");
    hasher.update(sidik_uang(Some(bahan.logistik)).as_bytes());
    hasher.update(b"|");
    hasher.update(bahan.nomor_marketplace.unwrap_or("null").as_bytes());
    for (product_id, qty) in urut {
        hasher.update(b"|");
        hasher.update(product_id.as_bytes());
        hasher.update(b":");
        hasher.update(qty.to_string().as_bytes());
    }

    hex::encode(hasher.finalize())
}

/// Isi transaksi yang sudah dinormalkan persis seperti akan tersimpan, karena sidik jari dan tulisan harus berbahan sama.
struct Rencana {
    nomor_marketplace: Option<String>,
    ongkir: Decimal,
    ongkir_ditanggung_toko: bool,
    persen: Persen,
    logistik: Decimal,
    lines: Vec<StockLine>,
    per_produk: Vec<(Uuid, i32)>,
    amount_paid_tersimpan: Option<Decimal>,
}

async fn rencanakan(pool: &PgPool, input: &CheckoutInput) -> AppResult<Rencana> {
    if input.items.is_empty() {
        return Err(AppError::bad_request(
            "Transaksi harus punya minimal 1 item.",
        ));
    }
    if input.items.iter().any(|i| i.qty <= 0) {
        return Err(AppError::bad_request("Jumlah item harus lebih dari 0."));
    }

    // Transaksi marketplace dicatat sebagai uang yang pasti diterima lewat e-wallet, bukan tunai berkembalian (untuk Shopee `total_amount` juga sudah bersih dari potongan).
    if input.sales_channel.marketplace() && input.payment_method == PaymentMethod::Cash {
        return Err(AppError::bad_request(
            "Transaksi marketplace tidak bisa dicatat sebagai tunai -- uangnya diterima lewat e-wallet.",
        ));
    }

    // Dinormalkan di satu tempat (`normalkan_nomor_pesanan`) agar cocok dengan nomor dari label dan sinkron.
    let nomor_marketplace = if input.sales_channel.marketplace() {
        let nomor = input
            .marketplace_order_no
            .as_deref()
            .map(normalkan_nomor_pesanan)
            .filter(|n| !n.is_empty());
        Some(nomor.ok_or_else(|| {
            AppError::bad_request(
                "Nomor pesanan marketplace wajib diisi untuk penjualan Shopee atau Tokopedia / TikTok.",
            )
        })?)
    } else {
        None
    };

    // Ongkir tak berlaku untuk marketplace: nilai terkirim diabaikan (bukan ditolak) dan dinormalkan sekali agar yang di-hash = yang tersimpan.
    let ongkir = if input.sales_channel.marketplace() {
        Decimal::ZERO
    } else {
        let nilai = uang(input.shipping_cost.unwrap_or(Decimal::ZERO));
        if nilai.is_sign_negative() {
            return Err(AppError::bad_request("Ongkos kirim tidak boleh negatif."));
        }
        nilai
    };

    // Ditanggung toko hanya bermakna bila ada ongkir; dinormalkan di sini karena yang di-hash harus yang tersimpan (marketplace sudah berongkir nol).
    let ongkir_ditanggung_toko = input.shipping_borne_by_store && ongkir > Decimal::ZERO;

    // Diselesaikan sebelum sidik jari karena persen bagian dari permintaan kasir; nol di kanal toko dan tak boleh ikut tersimpan (migrasi 0018, 0038, `transactions_platform_fee_channel_check`).
    let jepit_persen = |persen: Decimal, label: &str| -> AppResult<Decimal> {
        if persen.is_sign_negative() || persen > Decimal::ONE {
            return Err(AppError::bad_request(format!(
                "Persentase {label} harus di antara 0% dan 100%."
            )));
        }
        Ok(persen)
    };

    let (persen, logistik) = match input.sales_channel {
        SalesChannel::Shopee => {
            let bawaan = settings::repo::biaya_shopee(pool).await?;
            let persen = Persen {
                komisi: jepit_persen(
                    input
                        .platform_commission_fee_percent
                        .unwrap_or(bawaan.komisi),
                    "biaya komisi",
                )?,
                layanan: jepit_persen(
                    input.platform_service_fee_percent.unwrap_or(bawaan.layanan),
                    "biaya layanan",
                )?,
                ..Persen::default()
            };
            (persen, Decimal::ZERO)
        }
        SalesChannel::Tiktok => {
            let bawaan = settings::repo::biaya_tiktok(pool).await?;
            let persen = Persen {
                komisi: bawaan.komisi,
                komisi_dinamis: bawaan.komisi_dinamis,
                ..Persen::default()
            };
            (persen, bawaan.logistik)
        }
        SalesChannel::Toko => (Persen::default(), Decimal::ZERO),
    };

    // Digabung dulu baru disidikjari, karena yang tersimpan juga versi gabungan sehingga sidik jari request dan transaksi lama berbahan sama.
    let lines: Vec<StockLine> = stock::gabungkan_baris_kembar(
        &input
            .items
            .iter()
            .map(|i| StockLine {
                product_id: i.product_id,
                qty: i.qty,
                batch_id: i.batch_id,
            })
            .collect::<Vec<_>>(),
    );

    // Ditulis persis seperti yang akan tersimpan (non-tunai selalu null, nominal tunai dibulatkan), kalau tidak request ulang sah dianggap "isi berbeda".
    let amount_paid_tersimpan = match input.payment_method {
        PaymentMethod::Cash => input.amount_paid.map(uang),
        _ => None,
    };

    // Harga, baris struk, dan sidik jari bekerja per produk, bukan per batch (pembeli membeli barang, bukan kiriman), sehingga kirim ulang sah tetap dikenali walau batch berbeda.
    let per_produk = stock::total_per_produk(&lines);

    Ok(Rencana {
        nomor_marketplace,
        ongkir,
        ongkir_ditanggung_toko,
        persen,
        logistik,
        lines,
        per_produk,
        amount_paid_tersimpan,
    })
}

pub async fn checkout(pool: &PgPool, input: CheckoutInput) -> AppResult<TxRow> {
    let rencana = rencanakan(pool, &input).await?;
    let sidik = sidik_jari(&Bahan {
        nomor_marketplace: rencana.nomor_marketplace.as_deref(),
        transaction_type: input.transaction_type,
        sales_channel: input.sales_channel,
        customer_id: input.customer_id,
        payment_method: input.payment_method,
        amount_paid: rencana.amount_paid_tersimpan,
        shipping_cost: rencana.ongkir,
        shipping_borne_by_store: rencana.ongkir_ditanggung_toko,
        persen: rencana.persen,
        logistik: rencana.logistik,
        items: &rencana.per_produk,
    });

    // Request ulang sah: kembalikan transaksi yang ada tanpa menyentuh stok lagi.
    if let Some(existing) = repo::find_by_idempotency_key(pool, &input.idempotency_key).await? {
        return kembalikan_yang_ada(pool, existing, &sidik).await;
    }

    if let Some(nomor) = rencana.nomor_marketplace.as_deref() {
        periksa_nomor_marketplace(pool, input.sales_channel, nomor).await?;
    }

    let mut tx = pool.begin().await?;
    let transaction_id = match tulis(&mut tx, &input, &rencana).await {
        Ok(id) => id,
        // Checkout bersamaan dengan kunci sama: yang kalah menabrak indeks unik, dijawab seperti kirim ulang biasa.
        Err(err) if adalah_bentrok_idempotensi(&err) => {
            drop(tx);
            let existing = repo::find_by_idempotency_key(pool, &input.idempotency_key)
                .await?
                .ok_or(err)?;
            return kembalikan_yang_ada(pool, existing, &sidik).await;
        }
        Err(err) if adalah_pelanggaran_unik(&err, NAMA_INDEKS_NOMOR_MARKETPLACE) => {
            return Err(AppError::conflict(
                "Nomor pesanan marketplace ini baru saja dicatat di transaksi kasir lain.",
            ));
        }
        Err(err) => return Err(err),
    };
    tx.commit().await?;

    repo::find_by_id(pool, transaction_id)
        .await?
        .ok_or_else(|| AppError::not_found("Transaksi tidak ditemukan."))
}

async fn kembalikan_yang_ada(pool: &PgPool, existing: TxRow, sidik: &str) -> AppResult<TxRow> {
    let items_lama = repo::item_bahan_sidik_jari(pool, existing.id).await?;
    let sidik_lama = sidik_jari(&Bahan {
        nomor_marketplace: existing.marketplace_order_no.as_deref(),
        transaction_type: parse_type(&existing.transaction_type)?,
        sales_channel: parse_channel(&existing.sales_channel)?,
        customer_id: existing.customer_id,
        payment_method: parse_payment(&existing.payment_method)?,
        amount_paid: existing.amount_paid,
        shipping_cost: existing.shipping_cost,
        shipping_borne_by_store: existing.shipping_borne_by_store,
        persen: Persen {
            komisi: existing.platform_commission_fee_percent,
            layanan: existing.platform_service_fee_percent,
            komisi_dinamis: existing.platform_dynamic_commission_fee_percent,
        },
        logistik: existing.platform_logistics_fee,
        items: &items_lama,
    });

    if sidik_lama == sidik {
        return Ok(existing);
    }

    Err(AppError::conflict(
        "Idempotency-Key ini sudah dipakai untuk transaksi dengan isi berbeda.",
    ))
}

const NAMA_INDEKS_NOMOR_MARKETPLACE: &str = "transactions_nomor_marketplace_aktif_key";

/// Hanya pelanggaran indeks unik kunci idempotensi yang dikenali; galat lain tetap jatuh ke pemetaan 500 biasa.
fn adalah_bentrok_idempotensi(err: &AppError) -> bool {
    adalah_pelanggaran_unik(err, "transactions_idempotency_key_key")
}

fn adalah_pelanggaran_unik(err: &AppError, indeks: &str) -> bool {
    std::error::Error::source(err)
        .and_then(|sumber| sumber.downcast_ref::<sqlx::Error>())
        .and_then(|e| e.as_database_error())
        .is_some_and(|db| db.is_unique_violation() && db.constraint() == Some(indeks))
}

/// Nomor yang sudah jadi pesanan marketplace (label atau sinkron) atau penjualan kasir lain yang belum di-void tak boleh dicatat lagi.
async fn periksa_nomor_marketplace(
    pool: &PgPool,
    kanal: SalesChannel,
    nomor: &str,
) -> AppResult<()> {
    let platform = match kanal {
        SalesChannel::Shopee => vec!["shopee"],
        SalesChannel::Tiktok => vec!["tiktok", "tokopedia"],
        SalesChannel::Toko => return Ok(()),
    };

    if repo::nomor_dipakai_pesanan(pool, platform, nomor).await? {
        return Err(AppError::conflict(format!(
            "Pesanan {nomor} sudah tercatat dari label atau sinkron marketplace. Proses lewat tugas packing, jangan dicatat sebagai penjualan kasir."
        )));
    }
    if repo::nomor_dipakai_transaksi(pool, nomor).await? {
        return Err(AppError::conflict(format!(
            "Pesanan {nomor} sudah dicatat di transaksi kasir yang belum dibatalkan."
        )));
    }

    Ok(())
}

/// Dipakai label dan sinkron: nomor yang sudah dicatat kasir (dan belum di-void) tak boleh masuk lagi sebagai pesanan.
pub async fn nomor_sudah_dijual_kasir(pool: &PgPool, nomor: &str) -> AppResult<bool> {
    repo::nomor_dipakai_transaksi(pool, &normalkan_nomor_pesanan(nomor)).await
}

/// Penjualan pesanan marketplace yang tiketnya selesai; ditulis di transaksi database tiket agar status tiket, transaksi, dan stok berubah bersama atau tidak sama sekali.
pub async fn catat_dari_pesanan(
    pool: &PgPool,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &CheckoutInput,
) -> AppResult<Uuid> {
    let rencana = rencanakan(pool, input).await?;
    tulis(tx, input, &rencana).await
}

async fn tulis(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &CheckoutInput,
    rencana: &Rencana,
) -> AppResult<Uuid> {
    let Rencana {
        ongkir,
        ongkir_ditanggung_toko,
        persen,
        logistik,
        ref lines,
        ref per_produk,
        amount_paid_tersimpan,
        ref nomor_marketplace,
    } = *rencana;

    let ids: Vec<Uuid> = lines.iter().map(|l| l.product_id).collect();
    let terkunci = stock::kunci_produk(tx, &ids).await?;
    let batas_grosir_qty = settings::repo::batas_grosir_qty(&mut **tx).await?;

    let mut items = Vec::with_capacity(per_produk.len());
    let mut subtotal = Decimal::ZERO;

    for (product_id, qty) in per_produk.iter().copied() {
        let product = terkunci
            .get(&product_id)
            .ok_or_else(|| AppError::not_found("Produk tidak ditemukan."))?;

        // Harga diambil dari database, bukan request (kalau client menentukan harga, siapa pun bisa membeli seharga nol); dari request hanya kanal dan jumlah.
        let unit_price = uang(input.sales_channel.harga(product, qty, batas_grosir_qty));
        let baris_subtotal = uang(unit_price * Decimal::from(qty));
        subtotal += baris_subtotal;

        items.push(NewTransactionItem {
            product_id: product.id,
            product_name_snapshot: product.name.clone(),
            qty,
            unit_price,
            subtotal: baris_subtotal,
        });
    }

    let subtotal = uang(subtotal);

    // Marketplace: komisi, biaya layanan/komisi dinamis/logistik (sesuai kanal), PPh 0,5% dari omzet barang, dan Rp1.250 per transaksi, semuanya memotong `total_amount`; toko: hanya PPh 0,5% sebagai beban yang tidak memotong tagihan pembeli; `rupiah_bulat` sama strateginya dengan `Math.round` di kasir.
    let potongan = Potongan::hitung(input.sales_channel, subtotal, &persen, logistik);

    // Ongkir hanya menambah tagihan bila pembeli yang menanggung; bila toko, ongkir tak masuk `total_amount` dan dicatat sebagai beban (`shipping_subsidy`). Untuk Shopee dan Tokopedia `total_amount` adalah uang yang cair ke toko.
    let ongkir_ditagih = if ongkir_ditanggung_toko {
        Decimal::ZERO
    } else {
        ongkir
    };
    let total_amount =
        uang(subtotal + ongkir_ditagih - potongan.memotong_tagihan(input.sales_channel));

    // Potongan tetap (logistik, biaya proses) bisa melebihi omzet pesanan kecil; penghasilan negatif tak bisa dicatat sebagai uang yang cair.
    if total_amount.is_sign_negative() {
        return Err(AppError::bad_request(
            "Potongan marketplace melebihi nilai barang; periksa isi keranjang.",
        ));
    }

    if input.payment_method == PaymentMethod::Cash {
        let dibayar = amount_paid_tersimpan
            .ok_or_else(|| AppError::bad_request("Nominal pembayaran tunai wajib diisi."))?;
        if dibayar < total_amount {
            return Err(AppError::bad_request(
                "Nominal pembayaran kurang dari total belanja.",
            ));
        }
    }

    let change_amount = amount_paid_tersimpan.map(|dibayar| uang(dibayar - total_amount));

    let transaction_id = repo::insert_transaction(
        tx,
        &NewTransaction {
            idempotency_key: input.idempotency_key.clone(),
            transaction_type: input.transaction_type.as_str().to_string(),
            customer_id: input.customer_id,
            cashier_user_id: input.cashier_user_id,
            payment_method: input.payment_method.as_str().to_string(),
            sales_channel: input.sales_channel.as_str().to_string(),
            marketplace_order_no: nomor_marketplace.clone(),
            subtotal,
            shipping_borne_by_store: ongkir_ditanggung_toko,
            shipping_cost: ongkir,
            total_amount,
            platform_commission_fee_percent: persen.komisi,
            platform_commission_fee: potongan.komisi,
            platform_service_fee_percent: persen.layanan,
            platform_service_fee: potongan.layanan,
            platform_dynamic_commission_fee_percent: persen.komisi_dinamis,
            platform_dynamic_commission_fee: potongan.komisi_dinamis,
            platform_logistics_fee_percent: Decimal::ZERO,
            platform_logistics_fee: potongan.logistik,
            platform_withholding_tax: potongan.pph,
            platform_order_processing_fee: potongan.proses,
            amount_paid: amount_paid_tersimpan,
            change_amount,
        },
        &items,
    )
    .await?;

    // Baris produk sudah terkunci di transaksi ini, jadi penguncian di `kurangi` tak menunggu siapa pun; pemeriksaan stok tetap satu-satunya tempat stok berubah.
    stock::kurangi(
        tx,
        lines,
        StockReason::Sale,
        transaction_id,
        Some(input.cashier_user_id),
    )
    .await?;

    Ok(transaction_id)
}

/// Membatalkan transaksi: stok kembali persis ke batch asal, tiket packing tertaut (jika ada) kembali ke antrean, lalu ditandai `voided`; laporan omzet dan riwayat pelanggan sudah menyaring `status = 'completed'` sehingga tak perlu langkah tambahan.
pub async fn void_transaction(
    pool: &PgPool,
    transaction_id: Uuid,
    voided_by: Uuid,
    reason: &str,
) -> AppResult<()> {
    let mut tx = pool.begin().await?;

    let t = repo::kunci_transaksi(&mut tx, transaction_id)
        .await?
        .ok_or_else(|| AppError::not_found("Transaksi tidak ditemukan."))?;
    if t.status != "completed" {
        return Err(AppError::conflict("Transaksi ini sudah dibatalkan."));
    }

    let pembalikan = repo::penyesuaian_penjualan(&mut tx, transaction_id).await?;
    if !pembalikan.is_empty() {
        stock::tambah(
            &mut tx,
            &pembalikan,
            StockReason::VoidReversal,
            transaction_id,
            Some(voided_by),
        )
        .await?;
    }

    repo::set_voided(&mut tx, transaction_id, voided_by, reason).await?;
    crate::tickets::pulihkan_dari_void(&mut tx, transaction_id).await?;

    tx.commit().await?;
    Ok(())
}

fn parse_type(raw: &str) -> AppResult<TransactionType> {
    match raw {
        "walk_in" => Ok(TransactionType::WalkIn),
        "pre_order" => Ok(TransactionType::PreOrder),
        _ => Err(AppError::conflict("Tipe transaksi lama tidak dikenal.")),
    }
}

fn parse_channel(raw: &str) -> AppResult<SalesChannel> {
    match raw {
        "toko" => Ok(SalesChannel::Toko),
        "shopee" => Ok(SalesChannel::Shopee),
        "tiktok" => Ok(SalesChannel::Tiktok),
        _ => Err(AppError::conflict("Kanal penjualan lama tidak dikenal.")),
    }
}

fn parse_payment(raw: &str) -> AppResult<PaymentMethod> {
    match raw {
        "cash" => Ok(PaymentMethod::Cash),
        "transfer" => Ok(PaymentMethod::Transfer),
        "qris" => Ok(PaymentMethod::Qris),
        "ewallet" => Ok(PaymentMethod::Ewallet),
        _ => Err(AppError::conflict("Metode pembayaran lama tidak dikenal.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct GalatUnik(&'static str);

    impl std::fmt::Display for GalatUnik {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "duplicate key value")
        }
    }

    impl std::error::Error for GalatUnik {}

    impl sqlx::error::DatabaseError for GalatUnik {
        fn message(&self) -> &str {
            "duplicate key value violates unique constraint"
        }

        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }

        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }

        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::UniqueViolation
        }

        fn constraint(&self) -> Option<&str> {
            Some(self.0)
        }
    }

    fn galat_db(constraint: &'static str) -> AppError {
        AppError::from(sqlx::Error::Database(Box::new(GalatUnik(constraint))))
    }

    #[test]
    fn bentrok_kunci_idempotensi_dikenali_dan_galat_lain_tidak() {
        assert!(adalah_bentrok_idempotensi(&galat_db(
            "transactions_idempotency_key_key"
        )));
        assert!(!adalah_bentrok_idempotensi(&galat_db("transactions_pkey")));
        assert!(!adalah_bentrok_idempotensi(&AppError::conflict(
            "Stok tidak cukup."
        )));
    }

    fn produk(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// Bahan sidik jari paling biasa; tiap pengujian mengubah satu hal agar yang diuji benar-benar hal itu.
    fn bahan(items: &[(Uuid, i32)]) -> Bahan<'_> {
        Bahan {
            nomor_marketplace: None,
            transaction_type: TransactionType::WalkIn,
            sales_channel: SalesChannel::Toko,
            customer_id: None,
            payment_method: PaymentMethod::Cash,
            amount_paid: Some(Decimal::new(10000, 0)),
            shipping_cost: Decimal::ZERO,
            shipping_borne_by_store: false,
            persen: Persen::default(),
            logistik: Decimal::ZERO,
            items,
        }
    }

    #[test]
    fn nomor_marketplace_berbeda_menghasilkan_sidik_jari_berbeda() {
        let items = [(produk(1), 2)];
        let a = Bahan {
            nomor_marketplace: Some("SP001"),
            ..bahan(&items)
        };
        let b = Bahan {
            nomor_marketplace: Some("SP002"),
            ..bahan(&items)
        };

        assert_ne!(sidik_jari(&a), sidik_jari(&b));
    }

    #[test]
    fn urutan_item_tidak_mengubah_sidik_jari() {
        let maju = [(produk(1), 2), (produk(2), 1)];
        let mundur = [(produk(2), 1), (produk(1), 2)];

        assert_eq!(sidik_jari(&bahan(&maju)), sidik_jari(&bahan(&mundur)));
    }

    #[test]
    fn isi_yang_berbeda_menghasilkan_sidik_jari_berbeda() {
        let items = [(produk(1), 2)];
        let lebih_banyak = [(produk(1), 3)];
        let dasar = sidik_jari(&bahan(&items));

        assert_ne!(dasar, sidik_jari(&bahan(&lebih_banyak)));

        let bayar_beda = Bahan {
            amount_paid: Some(Decimal::new(20000, 0)),
            ..bahan(&items)
        };
        assert_ne!(dasar, sidik_jari(&bayar_beda));

        let metode_beda = Bahan {
            payment_method: PaymentMethod::Transfer,
            ..bahan(&items)
        };
        assert_ne!(dasar, sidik_jari(&metode_beda));
    }

    #[test]
    fn pembulatan_uang_konsisten_dua_desimal() {
        assert_eq!(uang(Decimal::new(1005, 3)), Decimal::new(100, 2));
        assert_eq!(uang(Decimal::new(70000, 0)), Decimal::new(70000, 0));
    }

    #[test]
    fn biaya_platform_dibulatkan_ke_rupiah_penuh_bukan_genap_terdekat() {
        // Rp45.000 × 17,25% = Rp7.762,50 tepat di tengah; `round_dp` default membulatkan ke genap (7762) sedangkan `Math.round` ke atas (7763), jadi uji ini mengunci arahnya.
        let basis = Decimal::new(45000, 0);
        let persen = Decimal::new(1725, 4); // 17,25%
        assert_eq!(rupiah_bulat(basis * persen), Decimal::new(7763, 0));

        // Kasus non-tengah tetap harus membulatkan seperti biasa.
        assert_eq!(rupiah_bulat(Decimal::new(72249, 2)), Decimal::new(722, 0));
    }

    #[test]
    fn skala_desimal_tidak_mengubah_sidik_jari() {
        // Nominal sama bisa tiba berskala beda (`70000` JSON vs `70000.00` NUMERIC); bila sidik jari berbeda, kirim ulang sah dijawab "isi berbeda".
        let items = [(produk(1), 1)];
        let dari_request = Bahan {
            amount_paid: Some(Decimal::new(70000, 0)),
            ..bahan(&items)
        };
        let dari_database = Bahan {
            amount_paid: Some(Decimal::new(7000000, 2)),
            ..bahan(&items)
        };

        assert_eq!(sidik_jari(&dari_request), sidik_jari(&dari_database));
    }

    #[test]
    fn ongkir_berbeda_menghasilkan_sidik_jari_berbeda() {
        // Keranjang sama dengan ongkir berbeda adalah transaksi berbeda; bila sidik jari sama, kirim ulang setelah ongkir diperbaiki mengembalikan transaksi lama yang kurang nilainya.
        let items = [(produk(1), 1)];
        let dengan_ongkir = Bahan {
            shipping_cost: Decimal::new(20000, 0),
            ..bahan(&items)
        };

        assert_ne!(sidik_jari(&bahan(&items)), sidik_jari(&dengan_ongkir));
    }

    #[test]
    fn penanggung_ongkir_berbeda_menghasilkan_sidik_jari_berbeda() {
        // Keranjang dan ongkir sama tapi penanggungnya beda adalah tagihan berbeda; tanpa ini kirim ulang setelah diskon ongkir dijawab struk lama yang menagih ongkir.
        let items = [(produk(1), 1)];
        let ditanggung_toko = Bahan {
            shipping_cost: Decimal::new(20000, 0),
            shipping_borne_by_store: true,
            ..bahan(&items)
        };
        let ditanggung_pembeli = Bahan {
            shipping_cost: Decimal::new(20000, 0),
            ..bahan(&items)
        };

        assert_ne!(
            sidik_jari(&ditanggung_pembeli),
            sidik_jari(&ditanggung_toko)
        );
    }

    #[test]
    fn persen_komisi_shopee_berbeda_menghasilkan_sidik_jari_berbeda() {
        // Kasir bisa mengedit persen commission_fee per transaksi; tanpa ini di sidik jari, koreksi persen lalu kirim ulang dijawab transaksi lama berbiaya salah.
        let items = [(produk(1), 1)];
        let persen_beda = Bahan {
            persen: Persen {
                komisi: Decimal::new(20, 2), // 20%
                ..Persen::default()
            },
            ..bahan(&items)
        };

        assert_ne!(sidik_jari(&bahan(&items)), sidik_jari(&persen_beda));
    }

    #[test]
    fn persen_layanan_shopee_berbeda_menghasilkan_sidik_jari_berbeda() {
        // Seperti komisi, untuk service_fee (program opsional yang persennya juga bisa diedit).
        let items = [(produk(1), 1)];
        let persen_beda = Bahan {
            persen: Persen {
                layanan: Decimal::new(5, 2), // 5%
                ..Persen::default()
            },
            ..bahan(&items)
        };

        assert_ne!(sidik_jari(&bahan(&items)), sidik_jari(&persen_beda));
    }

    /// Persen bawaan Tokopedia dari contoh pesanan Rp60.000 yang cair Rp46.870.
    fn persen_tiktok() -> Persen {
        Persen {
            komisi: Decimal::new(775, 4),
            komisi_dinamis: Decimal::new(65, 3),
            ..Persen::default()
        }
    }

    fn logistik_tiktok() -> Decimal {
        Decimal::new(3030, 0)
    }

    #[test]
    fn potongan_tiktok_cocok_dengan_rincian_penyelesaian_marketplace() {
        let basis = Decimal::new(60000, 0);
        let potongan = Potongan::hitung(
            SalesChannel::Tiktok,
            basis,
            &persen_tiktok(),
            logistik_tiktok(),
        );

        assert_eq!(potongan.komisi, Decimal::new(4650, 0));
        assert_eq!(potongan.komisi_dinamis, Decimal::new(3900, 0));
        assert_eq!(potongan.logistik, Decimal::new(3030, 0));
        assert_eq!(potongan.pph, Decimal::new(300, 0));
        assert_eq!(potongan.proses, Decimal::new(1250, 0));
        assert_eq!(
            basis - potongan.memotong_tagihan(SalesChannel::Tiktok),
            Decimal::new(46870, 0)
        );
    }

    #[test]
    fn logistik_tiktok_tetap_per_transaksi_berapa_pun_omzet_barang() {
        for basis in [Decimal::new(20000, 0), Decimal::new(600000, 0)] {
            let potongan = Potongan::hitung(
                SalesChannel::Tiktok,
                basis,
                &persen_tiktok(),
                logistik_tiktok(),
            );
            assert_eq!(potongan.logistik, Decimal::new(3030, 0));
        }
    }

    #[test]
    fn kanal_toko_hanya_kena_pph_dan_tak_memotong_tagihan() {
        let potongan = Potongan::hitung(
            SalesChannel::Toko,
            Decimal::new(60000, 0),
            &Persen::default(),
            Decimal::ZERO,
        );

        assert_eq!(potongan.pph, Decimal::new(300, 0));
        assert_eq!(potongan.proses, Decimal::ZERO);
        assert_eq!(potongan.memotong_tagihan(SalesChannel::Toko), Decimal::ZERO);
    }

    #[test]
    fn persen_tiktok_berbeda_menghasilkan_sidik_jari_berbeda() {
        let items = [(produk(1), 1)];
        let tiktok = Bahan {
            sales_channel: SalesChannel::Tiktok,
            persen: persen_tiktok(),
            logistik: logistik_tiktok(),
            ..bahan(&items)
        };
        let logistik_beda = Bahan {
            sales_channel: SalesChannel::Tiktok,
            persen: persen_tiktok(),
            logistik: Decimal::new(4000, 0),
            ..bahan(&items)
        };
        let dinamis_beda = Bahan {
            persen: Persen {
                komisi_dinamis: Decimal::new(7, 2),
                ..persen_tiktok()
            },
            sales_channel: SalesChannel::Tiktok,
            logistik: logistik_tiktok(),
            ..bahan(&items)
        };

        assert_ne!(sidik_jari(&tiktok), sidik_jari(&dinamis_beda));
        assert_ne!(sidik_jari(&tiktok), sidik_jari(&logistik_beda));
    }

    #[test]
    fn kanal_berbeda_menghasilkan_sidik_jari_berbeda() {
        // Kanal berbeda memakai daftar harga berbeda sehingga tagihannya berbeda; tanpa kanal di sidik jari, membetulkan kanal lalu kirim ulang dijawab transaksi lama berharga salah.
        let items = [(produk(1), 1)];
        let shopee = Bahan {
            sales_channel: SalesChannel::Shopee,
            ..bahan(&items)
        };

        assert_ne!(sidik_jari(&bahan(&items)), sidik_jari(&shopee));
    }

    /// Produk tanpa batas sendiri: toko ecer Rp25.000 grosir Rp22.000, Shopee ecer Rp28.000 grosir Rp26.000, Tokopedia belum diatur; tiap pengujian mengubah satu hal.
    fn produk_contoh() -> stock::LockedProduct {
        stock::LockedProduct {
            id: produk(1),
            name: "Ceker Bersih".into(),
            price: Decimal::new(25000, 0),
            price_wholesale: Some(Decimal::new(22000, 0)),
            price_shopee: Some(Decimal::new(28000, 0)),
            price_tiktok: None,
            price_shopee_wholesale: Some(Decimal::new(26000, 0)),
            price_tiktok_wholesale: None,
            wholesale_threshold_qty: None,
            wholesale_threshold_qty_shopee: None,
            wholesale_threshold_qty_tiktok: None,
            stock_qty: 100,
        }
    }

    /// Batas bawaan di pengaturan; produk yang tak mengatur batasnya sendiri memakai angka ini.
    fn batas() -> i32 {
        10
    }

    #[test]
    fn harga_kanal_jatuh_ke_harga_ecer_saat_belum_diatur() {
        // `None` berarti "belum diatur", bukan "gratis"; harga marketplace yang belum diisi adalah keadaan biasa dan menjual seharga nol adalah kerugian.
        let produk = produk_contoh();

        assert_eq!(
            SalesChannel::Toko.harga(&produk, 1, batas()),
            Decimal::new(25000, 0)
        );
        assert_eq!(
            SalesChannel::Shopee.harga(&produk, 1, batas()),
            Decimal::new(28000, 0)
        );
        assert_eq!(
            SalesChannel::Tiktok.harga(&produk, 1, batas()),
            Decimal::new(25000, 0)
        );
    }

    #[test]
    fn tepat_di_batas_masih_ecer_dan_melewatinya_grosir() {
        // Batas bawaan 10 pack: 10 pack tepat di batas (ecer), 11 pack grosir; batasnya "lebih dari", bukan "sama dengan atau lebih".
        let produk = produk_contoh();

        assert_eq!(
            SalesChannel::Toko.harga(&produk, 10, batas()),
            Decimal::new(25000, 0)
        );
        assert_eq!(
            SalesChannel::Toko.harga(&produk, 11, batas()),
            Decimal::new(22000, 0)
        );
    }

    #[test]
    fn tanpa_harga_grosir_selalu_ecer() {
        // Produk yang belum punya grosir jatuh ke ecer, bukan gratis dan bukan galat yang menahan penjualan.
        let tanpa_grosir = stock::LockedProduct {
            price_wholesale: None,
            ..produk_contoh()
        };

        assert_eq!(
            SalesChannel::Toko.harga(&tanpa_grosir, 50, batas()),
            Decimal::new(25000, 0)
        );
    }

    #[test]
    fn batas_produk_berlaku_per_kanal_dan_menggantikan_batas_bawaan() {
        // Walk in 5 pack, Shopee 4 pack, Tokopedia kosong (bawaan 10 pack).
        let produk = stock::LockedProduct {
            wholesale_threshold_qty: Some(5),
            wholesale_threshold_qty_shopee: Some(4),
            price_tiktok: Some(Decimal::new(27000, 0)),
            price_tiktok_wholesale: Some(Decimal::new(24000, 0)),
            ..produk_contoh()
        };

        // Walk in: tepat di batas masih ecer, melewatinya grosir.
        assert_eq!(
            SalesChannel::Toko.harga(&produk, 5, batas()),
            Decimal::new(25000, 0)
        );
        assert_eq!(
            SalesChannel::Toko.harga(&produk, 6, batas()),
            Decimal::new(22000, 0)
        );
        // Shopee: 4 pack tepat di batas, 5 pack sudah grosir padahal walk in belum.
        assert_eq!(
            SalesChannel::Shopee.harga(&produk, 4, batas()),
            Decimal::new(28000, 0)
        );
        assert_eq!(
            SalesChannel::Shopee.harga(&produk, 5, batas()),
            Decimal::new(26000, 0)
        );
        // Tokopedia tak punya batas sendiri: batas walk in tidak ikut, jatuh ke bawaan 10 pack.
        assert_eq!(
            SalesChannel::Tiktok.harga(&produk, 10, batas()),
            Decimal::new(27000, 0)
        );
        assert_eq!(
            SalesChannel::Tiktok.harga(&produk, 11, batas()),
            Decimal::new(24000, 0)
        );
    }

    #[test]
    fn grosir_marketplace_kosong_tidak_memakai_grosir_toko() {
        // Grosir toko bukan rujukan marketplace: harga kanal yang belum diatur tetap ecer kanal itu, berapa pun jumlahnya.
        let produk = produk_contoh();

        assert_eq!(
            SalesChannel::Tiktok.harga(&produk, 50, batas()),
            Decimal::new(25000, 0)
        );

        let tiktok_diatur = stock::LockedProduct {
            price_tiktok: Some(Decimal::new(27000, 0)),
            price_tiktok_wholesale: Some(Decimal::new(24000, 0)),
            ..produk_contoh()
        };
        // 10 pack tepat di batas bawaan; 11 pack melewatinya.
        assert_eq!(
            SalesChannel::Tiktok.harga(&tiktok_diatur, 10, batas()),
            Decimal::new(27000, 0)
        );
        assert_eq!(
            SalesChannel::Tiktok.harga(&tiktok_diatur, 11, batas()),
            Decimal::new(24000, 0)
        );
    }
}
