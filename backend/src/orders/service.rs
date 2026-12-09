//! Pesanan Shopee dari label pengiriman: Astro membaca PDF-nya, di sini isinya diperiksa, SKU dicocokkan ke produk, lalu dicatat sebagai pesanan menunggu tiket.

use super::repo::{self, CocokSku, LabelBarisBaru, LabelBaru, VarianLabel};
use crate::error::{AppError, AppResult};
use crate::marketplace::{shopee, SlaType};
use chrono::{NaiveDate, NaiveTime, TimeZone, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PengirimanLabel {
    Instant,
    SameDay,
    Reguler,
}

impl PengirimanLabel {
    fn sla(self) -> SlaType {
        match self {
            Self::Instant => SlaType::Instant,
            Self::SameDay => SlaType::SameDay,
            Self::Reguler => SlaType::Reguler,
        }
    }

    fn kurir(self) -> &'static str {
        match self {
            Self::Instant => "SPX Instant",
            Self::SameDay => "SPX Sameday",
            Self::Reguler => "Reguler",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BarisLabel {
    pub name: String,
    pub sku: String,
    #[serde(default)]
    pub variation: Option<String>,
    pub qty: i32,
}

/// Isi satu label; nomor telepon tak ada karena Shopee menyembunyikan nomor penerima (yang tercetak milik pengirim).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct LabelShopee {
    pub order_sn: String,
    pub recipient_name: String,
    pub address: String,
    pub city: String,
    pub district: String,
    /// Isi kotak pembayaran apa adanya, mis. "CASHLESS" atau "COD".
    pub payment_label: String,
    pub is_cod: bool,
    pub shipping: PengirimanLabel,
    #[serde(default)]
    pub ship_by: Option<NaiveDate>,
    #[serde(default)]
    pub pickup_code: Option<String>,
    pub items: Vec<BarisLabel>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusLabel {
    Dibuat,
    SudahAda,
    Gagal,
}

#[derive(Debug, Serialize)]
pub struct HasilLabel {
    pub order_sn: String,
    pub status: StatusLabel,
    pub order_id: Option<Uuid>,
    pub message: Option<String>,
}

/// Label diproses satu per satu dan gagalnya satu label tak membatalkan yang lain, karena satu PDF bisa berisi puluhan label.
pub async fn catat_label(pool: &PgPool, labels: Vec<LabelShopee>) -> AppResult<Vec<HasilLabel>> {
    if labels.is_empty() {
        return Err(AppError::bad_request("Tidak ada label untuk dicatat."));
    }

    let platform_id = repo::find_platform_id(pool, shopee::NAMA_PLATFORM)
        .await?
        .ok_or_else(|| AppError::internal("Platform Shopee belum terdaftar."))?;

    let mut hasil = Vec::with_capacity(labels.len());
    for label in labels {
        let order_sn = label.order_sn.trim().to_string();

        let siap = match periksa(&label) {
            Ok(siap) => siap,
            Err(pesan) => {
                hasil.push(gagal(order_sn, pesan));
                continue;
            }
        };

        let mut baris = Vec::with_capacity(siap.items.len());
        let mut masalah = Vec::new();
        for item in &siap.items {
            let susunan = item
                .variation
                .as_deref()
                .map(susunan_variasi)
                .unwrap_or_default();
            let cocok = match repo::cari_sku_label(pool, &item.sku).await? {
                CocokSku::Langsung(id) => Ok((id, susunan.first().cloned())),
                CocokSku::Induk(varian) => pilih_dari_susunan(&item.sku, &susunan, &varian),
                CocokSku::Tidak => Err(format!(
                    "SKU {} tidak ada di produk aktif. Samakan SKU di Shopee dengan SKU di app.",
                    item.sku
                )),
            };

            match cocok {
                Ok((product_id, variation)) => baris.push(LabelBarisBaru {
                    product_id,
                    name: item.name.clone(),
                    sku: item.sku.clone(),
                    variation,
                    qty: item.qty,
                }),
                Err(pesan) => masalah.push(pesan),
            }
        }

        if !masalah.is_empty() {
            hasil.push(gagal(order_sn, masalah.join(" ")));
            continue;
        }

        let raw = serde_json::to_value(&label).map_err(|e| {
            tracing::error!(error = %e, "label tak bisa diserialisasi");
            AppError::internal("Label tidak bisa disimpan.")
        })?;

        let baru = LabelBaru {
            platform_id,
            order_sn: &siap.order_sn,
            sla_type: siap.shipping.sla().as_str(),
            sla_deadline: tenggat(siap.ship_by, siap.shipping),
            payment_label: &siap.payment_label,
            is_cod: siap.is_cod,
            shipping_carrier: siap.shipping.kurir(),
            recipient_name: &siap.recipient_name,
            address: &siap.address,
            city: &siap.city,
            district: &siap.district,
            pickup_code: siap.pickup_code.as_deref(),
            raw_payload: raw,
            items: &baris,
        };

        if crate::pos::service::nomor_sudah_dijual_kasir(pool, &siap.order_sn).await? {
            hasil.push(HasilLabel {
                order_sn: siap.order_sn,
                status: StatusLabel::SudahAda,
                order_id: None,
                message: Some("Pesanan ini sudah dicatat sebagai penjualan kasir.".into()),
            });
            continue;
        }

        hasil.push(match repo::insert_pesanan_label(pool, &baru).await? {
            Some(id) => HasilLabel {
                order_sn: siap.order_sn,
                status: StatusLabel::Dibuat,
                order_id: Some(id),
                message: None,
            },
            None => HasilLabel {
                order_sn: siap.order_sn,
                status: StatusLabel::SudahAda,
                order_id: None,
                message: Some("Pesanan ini sudah pernah dicatat.".into()),
            },
        });
    }

    Ok(hasil)
}

#[derive(Debug, Default)]
struct VariasiUrai {
    ukuran_kg: Option<Decimal>,
    /// Lebih dari satu ukuran dalam teks (mis. "2 x 500 gr"): tak ditebak mana yang berlaku.
    ukuran_ganda: bool,
    /// Kata sisa setelah ukuran dibuang (merek, grade), sudah huruf kecil.
    kata: Vec<String>,
}

fn kata_kecil(teks: &str) -> Vec<String> {
    teks.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != ',')
        .map(|k| k.trim_matches(|c| c == '.' || c == ',').to_string())
        .filter(|k| !k.is_empty())
        .collect()
}

fn ukuran_kg(angka: &str, satuan: &str) -> Option<Decimal> {
    let nilai = Decimal::from_str(&angka.replace(',', ".")).ok()?;
    match satuan {
        "kg" | "kgs" => Some(nilai),
        "g" | "gr" | "gram" => Some(nilai / Decimal::from(1000)),
        _ => None,
    }
}

/// Memisahkan ukuran ("0,6 kg", "800gr") dari sisa teks variasi Shopee.
fn urai_variasi(teks: &str) -> VariasiUrai {
    let kata = kata_kecil(teks);
    let mut hasil = VariasiUrai::default();
    let mut i = 0;

    while i < kata.len() {
        let k = &kata[i];
        let batas = k
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
            .unwrap_or(k.len());
        let (angka, menempel) = k.split_at(batas);

        let ukuran = if angka.is_empty() {
            None
        } else if !menempel.is_empty() {
            ukuran_kg(angka, menempel).map(|u| (u, 1))
        } else {
            kata.get(i + 1)
                .and_then(|s| ukuran_kg(angka, s))
                .map(|u| (u, 2))
        };

        match ukuran {
            Some((u, dipakai)) => {
                if hasil.ukuran_kg.is_some_and(|lama| lama != u) {
                    hasil.ukuran_ganda = true;
                }
                hasil.ukuran_kg = Some(u);
                i += dipakai;
            }
            None => {
                hasil.kata.push(k.clone());
                i += 1;
            }
        }
    }

    hasil
}

fn nama_varian(v: &VarianLabel) -> String {
    if let Some(seo) = v
        .seo_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return format!("\"{seo}\"");
    }
    let ukuran = v
        .variant_size
        .map(|u| format!("{} kg", u.normalize()))
        .unwrap_or_default();
    [Some(ukuran), v.brand_name.clone(), v.variant_grade.clone()]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn daftar_varian(varian: &[VarianLabel]) -> String {
    if varian.is_empty() {
        return "tidak ada varian aktif".into();
    }
    varian
        .iter()
        .map(nama_varian)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Memilih satu varian induk dari teks kolom Variasi label; ragu berarti gagal dengan daftar varian, tak pernah menebak karena salah pilih memotong stok barang lain.
fn pilih_varian(sku: &str, variasi: Option<&str>, varian: &[VarianLabel]) -> Result<Uuid, String> {
    let Some(variasi) = variasi.filter(|v| !v.trim().is_empty()) else {
        return Err(format!(
            "SKU {sku} adalah induk bervarian tapi label tak memuat variasi. Varian di app: {}.",
            daftar_varian(varian)
        ));
    };

    let gagal = |sebab: &str| {
        format!(
            "Variasi \"{variasi}\" pada SKU {sku} {sebab}. Varian di app: {}.",
            daftar_varian(varian)
        )
    };

    // Nama SEO varian adalah teks variasi Shopee, jadi dicocokkan lebih dulu sebelum menebak dari ukuran dan merek.
    let kunci = crate::catalog::variasi::kunci_variasi(variasi);
    if !kunci.is_empty() {
        let seo_cocok: Vec<&VarianLabel> = varian
            .iter()
            .filter(|v| {
                v.is_active
                    && v.seo_name
                        .as_deref()
                        .is_some_and(|s| crate::catalog::variasi::kunci_variasi(s) == kunci)
            })
            .collect();
        match seo_cocok.as_slice() {
            [satu] => return Ok(satu.id),
            [] => {}
            _ => return Err(gagal("cocok dengan lebih dari satu varian")),
        }
    }

    let urai = urai_variasi(variasi);
    if urai.ukuran_ganda {
        return Err(gagal("memuat lebih dari satu ukuran"));
    }

    let cocok: Vec<&VarianLabel> = varian
        .iter()
        .filter(|v| {
            let ciri: Vec<String> = [v.brand_name.as_deref(), v.variant_grade.as_deref()]
                .into_iter()
                .flatten()
                .flat_map(kata_kecil)
                .collect();

            match urai.ukuran_kg {
                Some(u) => v.variant_size == Some(u) && urai.kata.iter().all(|k| ciri.contains(k)),
                // Tanpa ukuran: seluruh kata harus persis ciri varian itu, karena tak ada yang membedakan selain nama.
                None => {
                    !urai.kata.is_empty()
                        && v.variant_size.is_none()
                        && urai.kata.len() == ciri.len()
                        && urai.kata.iter().all(|k| ciri.contains(k))
                }
            }
        })
        .collect();

    match cocok.as_slice() {
        [satu] => Ok(satu.id),
        [] => Err(gagal("tidak cocok dengan varian mana pun")),
        _ => Err(gagal("cocok dengan lebih dari satu varian")),
    }
}

const MAKS_SAMBUNGAN_DICOBA: usize = 4;

/// Spasi di titik pindah baris hilang dari PDF, jadi tiap sambungan dicoba dan yang pertama adalah dugaan untuk ditampilkan.
fn susunan_variasi(teks: &str) -> Vec<String> {
    let mut baris = teks
        .split('\n')
        .map(|b| b.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|b| !b.is_empty());
    let Some(awal) = baris.next() else {
        return Vec::new();
    };

    let mut hasil = vec![awal];
    for (i, b) in baris.enumerate() {
        let terpotong =
            hasil[0].ends_with(char::is_alphabetic) && b.starts_with(char::is_lowercase);
        let pemisah = if terpotong { ["", " "] } else { [" ", ""] };
        let dicoba = if i < MAKS_SAMBUNGAN_DICOBA { 2 } else { 1 };
        hasil = hasil
            .iter()
            .flat_map(|h| {
                pemisah.iter().take(dicoba).map({
                    let b = &b;
                    move |p| format!("{h}{p}{b}")
                })
            })
            .collect();
    }
    hasil
}

/// Semua susunan yang cocok harus menunjuk varian yang sama, selain itu dianggap ragu.
fn pilih_dari_susunan(
    sku: &str,
    susunan: &[String],
    varian: &[VarianLabel],
) -> Result<(Uuid, Option<String>), String> {
    let mut cocok = susunan.iter().filter_map(|teks| {
        pilih_varian(sku, Some(teks), varian)
            .ok()
            .map(|id| (id, teks))
    });

    let Some((id, teks)) = cocok.next() else {
        let dugaan = susunan.first().map(String::as_str);
        return pilih_varian(sku, dugaan, varian).map(|id| (id, dugaan.map(Into::into)));
    };
    if cocok.any(|(lain, _)| lain != id) {
        return Err(format!(
            "Variasi \"{}\" pada SKU {sku} cocok dengan lebih dari satu varian. Varian di app: {}.",
            susunan[0],
            daftar_varian(varian)
        ));
    }
    Ok((id, Some(teks.clone())))
}

fn gagal(order_sn: String, pesan: String) -> HasilLabel {
    HasilLabel {
        order_sn,
        status: StatusLabel::Gagal,
        order_id: None,
        message: Some(pesan),
    }
}

/// Batas kirim berlaku sampai akhir hari WIB; tanpa batas kirim dipakai tenggat bawaan SLA.
fn tenggat(ship_by: Option<NaiveDate>, shipping: PengirimanLabel) -> chrono::DateTime<Utc> {
    let wib = chrono::FixedOffset::east_opt(7 * 3600).expect("offset WIB sah");
    match ship_by.and_then(|d| {
        wib.from_local_datetime(&d.and_time(NaiveTime::from_hms_opt(23, 59, 59)?))
            .single()
    }) {
        Some(batas) => batas.with_timezone(&Utc),
        None => crate::marketplace::tenggat_sla(Utc::now(), shipping.sla()),
    }
}

/// Label yang sudah dirapikan; batas panjang mengikuti kolom tujuan agar galat database tak muncul sebagai 500.
#[derive(Debug)]
struct LabelSiap {
    order_sn: String,
    recipient_name: String,
    address: String,
    city: String,
    district: String,
    payment_label: String,
    is_cod: bool,
    shipping: PengirimanLabel,
    ship_by: Option<NaiveDate>,
    pickup_code: Option<String>,
    items: Vec<BarisLabel>,
}

fn teks(nilai: &str, nama: &str, maks: usize) -> Result<String, String> {
    let nilai = nilai.split_whitespace().collect::<Vec<_>>().join(" ");
    if nilai.is_empty() {
        return Err(format!("{nama} tidak terbaca dari label."));
    }
    if nilai.chars().count() > maks {
        return Err(format!("{nama} lebih dari {maks} karakter."));
    }
    Ok(nilai)
}

fn periksa(label: &LabelShopee) -> Result<LabelSiap, String> {
    let order_sn = teks(&label.order_sn, "Nomor pesanan", 100)?;
    if order_sn.contains(' ') {
        return Err("Nomor pesanan tidak boleh mengandung spasi.".into());
    }

    if label.items.is_empty() {
        return Err("Label tidak memuat barang.".into());
    }

    let mut items = Vec::with_capacity(label.items.len());
    for item in &label.items {
        let sku = teks(&item.sku, "SKU", 100)?.to_uppercase();
        if item.qty <= 0 {
            return Err(format!("Jumlah barang SKU {sku} harus lebih dari 0."));
        }
        // Baris baru dipertahankan untuk `susunan_variasi`; yang diperiksa hanya panjangnya.
        let variation = match item.variation.as_deref().filter(|v| !v.trim().is_empty()) {
            Some(v) => {
                teks(v, "Variasi", 150)?;
                Some(v.to_string())
            }
            None => None,
        };
        items.push(BarisLabel {
            name: teks(&item.name, "Nama produk", 200)?,
            sku,
            variation,
            qty: item.qty,
        });
    }

    Ok(LabelSiap {
        order_sn,
        recipient_name: teks(&label.recipient_name, "Nama penerima", 150)?,
        address: teks(&label.address, "Alamat", 500)?,
        city: teks(&label.city, "Kabupaten/kota", 100)?,
        district: teks(&label.district, "Kecamatan", 100)?,
        payment_label: teks(&label.payment_label, "Metode pembayaran", 50)?,
        is_cod: label.is_cod,
        shipping: label.shipping,
        ship_by: label.ship_by,
        pickup_code: match label
            .pickup_code
            .as_deref()
            .filter(|v| !v.trim().is_empty())
        {
            Some(v) => Some(teks(v, "Kode pengambilan", 20)?),
            None => None,
        },
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label() -> LabelShopee {
        LabelShopee {
            order_sn: " 261018059B1MPR ".into(),
            recipient_name: "Juju".into(),
            address: "Jalan Ciptoning No. 40 b,  RT.1/RW.1, DEPOK,\nKAB. SLEMAN, DI YOGYAKARTA"
                .into(),
            city: "KAB. SLEMAN".into(),
            district: "DEPOK".into(),
            payment_label: "CASHLESS".into(),
            is_cod: false,
            shipping: PengirimanLabel::SameDay,
            ship_by: NaiveDate::from_ymd_opt(2026, 10, 19),
            pickup_code: Some(" 9WPS ".into()),
            items: vec![BarisLabel {
                name: "Ceker bersih kulit ada kuku".into(),
                sku: "cbsb-afc-1".into(),
                variation: None,
                qty: 1,
            }],
        }
    }

    #[test]
    fn spasi_dirapikan_dan_sku_dibesarkan() {
        let siap = periksa(&label()).unwrap();
        assert_eq!(siap.order_sn, "261018059B1MPR");
        assert_eq!(
            siap.address,
            "Jalan Ciptoning No. 40 b, RT.1/RW.1, DEPOK, KAB. SLEMAN, DI YOGYAKARTA"
        );
        assert_eq!(siap.items[0].sku, "CBSB-AFC-1");
        assert_eq!(siap.pickup_code.as_deref(), Some("9WPS"));
    }

    #[test]
    fn label_tanpa_barang_atau_sku_ditolak() {
        let tanpa_barang = LabelShopee {
            items: vec![],
            ..label()
        };
        assert!(periksa(&tanpa_barang).is_err());

        let mut tanpa_sku = label();
        tanpa_sku.items[0].sku = "  ".into();
        assert!(periksa(&tanpa_sku).is_err());
    }

    fn varian(brand: &str, grade: Option<&str>, kg: &str) -> VarianLabel {
        VarianLabel {
            id: Uuid::new_v4(),
            brand_name: Some(brand.into()),
            variant_grade: grade.map(Into::into),
            variant_size: Some(Decimal::from_str(kg).unwrap()),
            is_active: true,
            seo_name: None,
        }
    }

    fn contoh_varian() -> Vec<VarianLabel> {
        vec![
            varian("AFCO", None, "0.6"),
            varian("AFCO", None, "0.7"),
            varian("AFCO", None, "0.8"),
            varian("BEST CHICKEN", None, "1.0"),
        ]
    }

    #[test]
    fn ukuran_dan_sisa_teks_diurai() {
        let u = urai_variasi("0,6 kg afco");
        assert_eq!(u.ukuran_kg, Some(Decimal::from_str("0.6").unwrap()));
        assert_eq!(u.kata, vec!["afco"]);

        let u = urai_variasi("1.0 kg best chicken");
        assert_eq!(u.ukuran_kg, Some(Decimal::from(1)));
        assert_eq!(u.kata, vec!["best", "chicken"]);

        let u = urai_variasi("800gr AFCO");
        assert_eq!(u.ukuran_kg, Some(Decimal::from_str("0.8").unwrap()));
        assert_eq!(u.kata, vec!["afco"]);
    }

    #[test]
    fn dua_ukuran_berbeda_ditandai_ganda() {
        assert!(urai_variasi("2 x 500 gr 1 kg").ukuran_ganda);
        assert!(!urai_variasi("500 gr 0,5 kg").ukuran_ganda);
    }

    #[test]
    fn variasi_dicocokkan_ke_varian_lewat_ukuran_dan_merek() {
        let v = contoh_varian();

        assert_eq!(pilih_varian("AYU", Some("0,7 kg afco"), &v), Ok(v[1].id));
        assert_eq!(pilih_varian("AYU", Some("800 gr AFCO"), &v), Ok(v[2].id));
        assert_eq!(
            pilih_varian("AYU", Some("1.0 kg best chicken"), &v),
            Ok(v[3].id)
        );
    }

    #[test]
    fn ukuran_saja_cukup_bila_hanya_satu_varian_berukuran_itu() {
        let v = contoh_varian();
        assert_eq!(pilih_varian("AYU", Some("1 kg"), &v), Ok(v[3].id));
    }

    #[test]
    fn ukuran_kembar_beda_merek_butuh_merek() {
        let mut v = contoh_varian();
        v.push(varian("BEST CHICKEN", None, "0.6"));

        assert!(pilih_varian("AYU", Some("0,6 kg"), &v).is_err());
        assert_eq!(pilih_varian("AYU", Some("0,6 kg afco"), &v), Ok(v[0].id));
        assert_eq!(
            pilih_varian("AYU", Some("0,6 kg best chicken"), &v),
            Ok(v[4].id)
        );
    }

    #[test]
    fn variasi_kosong_atau_tak_dikenal_gagal_dengan_daftar_varian() {
        let v = contoh_varian();

        let kosong = pilih_varian("AYU", None, &v).unwrap_err();
        assert!(kosong.contains("tak memuat variasi"));
        assert!(kosong.contains("0.6 kg AFCO"));

        assert!(pilih_varian("AYU", Some("   "), &v).is_err());
        assert!(pilih_varian("AYU", Some("0,9 kg afco"), &v).is_err());
        // Kata asing di sisa teks tak boleh diabaikan.
        assert!(pilih_varian("AYU", Some("0,6 kg afco karton"), &v).is_err());
    }

    #[test]
    fn kata_variasi_yang_terpotong_baris_tetap_cocok() {
        let v = contoh_varian();
        for teks in [
            "1.0 kg best chicke\nn",
            "1.0 kg best\nchicken",
            "1.0 k\ng best chicken",
        ] {
            let (id, tampil) = pilih_dari_susunan("AYU", &susunan_variasi(teks), &v).unwrap();
            assert_eq!(id, v[3].id);
            assert_eq!(tampil.as_deref(), Some("1.0 kg best chicken"));
        }
    }

    #[test]
    fn susunan_pertama_menebak_kata_terpotong_dari_huruf_kecil() {
        assert_eq!(susunan_variasi("best chicke\nn")[0], "best chicken");
        assert_eq!(susunan_variasi("0,6 kg\nAFCO")[0], "0,6 kg AFCO");
        assert!(susunan_variasi("  \n ").is_empty());
        assert_eq!(susunan_variasi("a\nb\nc\nd\ne\nf\ng").len(), 16);
    }

    #[test]
    fn sambungan_yang_menunjuk_dua_varian_ditolak() {
        let v = vec![varian("SUPER", None, "1"), varian("SU PER", None, "1")];
        let susunan = susunan_variasi("1 kg su\nper");
        assert!(pilih_dari_susunan("AYU", &susunan, &v).is_err());
    }

    fn varian_seo(seo: &str, kg: &str) -> VarianLabel {
        VarianLabel {
            seo_name: Some(seo.into()),
            ..varian("AFCO", None, kg)
        }
    }

    #[test]
    fn nama_seo_dicocokkan_walau_ukuran_tak_cocok() {
        let v = vec![varian_seo("0,8 kg afco", "2"), varian_seo("1 kg afco", "3")];
        assert_eq!(pilih_varian("AYU", Some("0.8 KG AFCO"), &v), Ok(v[0].id));
    }

    #[test]
    fn dua_nama_seo_sama_setelah_normalisasi_gagal() {
        let v = vec![
            varian_seo("0,8 kg afco", "0.8"),
            varian_seo("0.8 KG AFCO", "0.9"),
        ];
        let pesan = pilih_varian("AYU", Some("0,8 kg afco"), &v).unwrap_err();
        assert!(pesan.contains("lebih dari satu"));
    }

    #[test]
    fn tanpa_nama_seo_cocok_jatuh_ke_pencocokan_lama() {
        let mut v = contoh_varian();
        v.push(varian_seo("1,5 kg afco", "1.5"));
        assert_eq!(pilih_varian("AYU", Some("0,7 kg afco"), &v), Ok(v[1].id));
    }

    #[test]
    fn pesan_galat_memuat_nama_seo_dalam_kutip() {
        let v = vec![varian_seo("0,8 kg afco", "0.8")];
        let pesan = pilih_varian("AYU", Some("9 kg zzz"), &v).unwrap_err();
        assert!(pesan.contains("\"0,8 kg afco\""));
    }

    #[test]
    fn induk_tanpa_varian_aktif_gagal() {
        let pesan = pilih_varian("AYU", Some("0,6 kg afco"), &[]).unwrap_err();
        assert!(pesan.contains("tidak ada varian aktif"));
    }

    #[test]
    fn variasi_tanpa_ukuran_dicocokkan_ke_varian_tanpa_ukuran() {
        let v = vec![VarianLabel {
            id: Uuid::new_v4(),
            brand_name: Some("AFCO".into()),
            variant_grade: Some("Super Besar".into()),
            variant_size: None,
            is_active: true,
            seo_name: None,
        }];

        assert_eq!(
            pilih_varian("CKR", Some("afco super besar"), &v),
            Ok(v[0].id)
        );
        assert!(pilih_varian("CKR", Some("afco"), &v).is_err());
    }

    #[test]
    fn kode_pengambilan_kosong_tak_disimpan() {
        let kosong = LabelShopee {
            pickup_code: Some("  ".into()),
            ..label()
        };
        assert_eq!(periksa(&kosong).unwrap().pickup_code, None);
    }

    #[test]
    fn jumlah_nol_ditolak() {
        let mut nol = label();
        nol.items[0].qty = 0;
        assert!(periksa(&nol).is_err());
    }

    #[test]
    fn batas_kirim_berakhir_tengah_malam_wib() {
        let batas = tenggat(
            NaiveDate::from_ymd_opt(2026, 10, 19),
            PengirimanLabel::SameDay,
        );
        assert_eq!(batas.to_rfc3339(), "2026-10-19T16:59:59+00:00");
    }
}
