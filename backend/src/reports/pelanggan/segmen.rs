//! Logika murni segmen RFM pelanggan.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;
use std::cmp::{Ordering, Reverse};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Segmen {
    Juara,
    Setia,
    Baru,
    Sesekali,
    Berisiko,
    SekaliBeli,
    Pasif,
    BelumBelanja,
}

impl Segmen {
    pub const SEMUA: [Segmen; 8] = [
        Segmen::Juara,
        Segmen::Setia,
        Segmen::Baru,
        Segmen::Sesekali,
        Segmen::Berisiko,
        Segmen::SekaliBeli,
        Segmen::Pasif,
        Segmen::BelumBelanja,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Self::SEMUA.into_iter().find(|g| g.as_str() == s)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Segmen::Juara => "juara",
            Segmen::Setia => "setia",
            Segmen::Baru => "baru",
            Segmen::Sesekali => "sesekali",
            Segmen::Berisiko => "berisiko",
            Segmen::SekaliBeli => "sekali_beli",
            Segmen::Pasif => "pasif",
            Segmen::BelumBelanja => "belum_belanja",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Ambang {
    pub window_days: i64,
    pub champion_recency_days: i64,
    pub champion_min_days: i64,
    pub new_age_days: i64,
    pub loyal_recency_days: i64,
    pub loyal_min_days: i64,
    pub at_risk_recency_days: i64,
}

pub const AMBANG: Ambang = Ambang {
    window_days: 90,
    champion_recency_days: 14,
    champion_min_days: 4,
    new_age_days: 30,
    loyal_recency_days: 30,
    loyal_min_days: 2,
    at_risk_recency_days: 90,
};

#[derive(Debug, Clone, Serialize)]
pub struct PelangganRfm {
    pub id: Uuid,
    pub name: Option<String>,
    pub phone: Option<String>,
    pub city: Option<String>,
    pub district: Option<String>,
    pub source: String,
    pub first_purchase: Option<NaiveDate>,
    pub last_purchase: Option<NaiveDate>,
    pub purchase_days_window: i64,
    pub purchase_days_total: i64,
    pub revenue_window: Decimal,
    pub revenue_total: Decimal,
}

#[derive(Debug, Serialize)]
pub struct BarisSegmen {
    #[serde(flatten)]
    pub pelanggan: PelangganRfm,
    pub segment: Segmen,
    pub days_since_last: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct JumlahSegmen {
    pub segment: Segmen,
    pub customer_count: i64,
    pub revenue_window: Decimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrutanSegmen {
    Nilai,
    Terakhir,
    Lama,
    Nama,
}

impl UrutanSegmen {
    pub fn parse(raw: Option<&str>) -> Option<Self> {
        match raw {
            None | Some("") | Some("nilai") => Some(Self::Nilai),
            Some("terakhir") => Some(Self::Terakhir),
            Some("lama") => Some(Self::Lama),
            Some("nama") => Some(Self::Nama),
            Some(_) => None,
        }
    }
}

pub struct SaringanSegmen<'a> {
    pub segmen: Option<Segmen>,
    pub asal: Option<&'a str>,
    pub cari: Option<&'a str>,
}

pub fn klasifikasi(p: &PelangganRfm, hari_ini: NaiveDate, a: &Ambang) -> Segmen {
    let (Some(terakhir), Some(pertama)) = (p.last_purchase, p.first_purchase) else {
        return Segmen::BelumBelanja;
    };
    if p.purchase_days_total == 0 {
        return Segmen::BelumBelanja;
    }
    let r = (hari_ini - terakhir).num_days();
    let umur = (hari_ini - pertama).num_days();
    let f90 = p.purchase_days_window;
    if r <= a.champion_recency_days && f90 >= a.champion_min_days {
        Segmen::Juara
    } else if umur <= a.new_age_days {
        Segmen::Baru
    } else if r <= a.loyal_recency_days && f90 >= a.loyal_min_days {
        Segmen::Setia
    } else if r <= a.loyal_recency_days {
        Segmen::Sesekali
    } else if r <= a.at_risk_recency_days && p.purchase_days_total >= 2 {
        Segmen::Berisiko
    } else if r <= a.at_risk_recency_days {
        Segmen::SekaliBeli
    } else {
        Segmen::Pasif
    }
}

pub fn jadikan_baris(rows: Vec<PelangganRfm>, hari_ini: NaiveDate, a: &Ambang) -> Vec<BarisSegmen> {
    rows.into_iter()
        .map(|p| {
            let segment = klasifikasi(&p, hari_ini, a);
            let days_since_last = p.last_purchase.map(|d| (hari_ini - d).num_days());
            BarisSegmen {
                pelanggan: p,
                segment,
                days_since_last,
            }
        })
        .collect()
}

fn pecah_kata(cari: Option<&str>) -> Vec<String> {
    cari.map(|c| c.split_whitespace().map(str::to_lowercase).collect())
        .unwrap_or_default()
}

fn cocok_cari(p: &PelangganRfm, kata: &[String]) -> bool {
    if kata.is_empty() {
        return true;
    }
    let nama = p.name.as_deref().unwrap_or("").to_lowercase();
    let telepon = p.phone.as_deref().unwrap_or("").to_lowercase();
    kata.iter()
        .all(|k| nama.contains(k.as_str()) || telepon.contains(k.as_str()))
}

pub fn hitung_per_segmen(
    rows: &[BarisSegmen],
    asal: Option<&str>,
    cari: Option<&str>,
) -> Vec<JumlahSegmen> {
    let kata = pecah_kata(cari);
    let mut hasil: Vec<JumlahSegmen> = Segmen::SEMUA
        .iter()
        .map(|&segment| JumlahSegmen {
            segment,
            customer_count: 0,
            revenue_window: Decimal::ZERO,
        })
        .collect();
    for r in rows {
        if asal.is_some_and(|a| r.pelanggan.source != a) || !cocok_cari(&r.pelanggan, &kata) {
            continue;
        }
        if let Some(j) = hasil.iter_mut().find(|j| j.segment == r.segment) {
            j.customer_count += 1;
            j.revenue_window += r.pelanggan.revenue_window;
        }
    }
    hasil
}

fn nama_kecil(r: &BarisSegmen) -> Option<String> {
    r.pelanggan.name.as_ref().map(|n| n.to_lowercase())
}

fn bandingkan_none_akhir<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn bandingkan(a: &BarisSegmen, b: &BarisSegmen, urutan: UrutanSegmen) -> Ordering {
    let utama = match urutan {
        UrutanSegmen::Nilai => b
            .pelanggan
            .revenue_window
            .cmp(&a.pelanggan.revenue_window)
            .then(b.pelanggan.revenue_total.cmp(&a.pelanggan.revenue_total)),
        UrutanSegmen::Terakhir => bandingkan_none_akhir(
            a.pelanggan.last_purchase.map(Reverse),
            b.pelanggan.last_purchase.map(Reverse),
        ),
        UrutanSegmen::Lama => bandingkan_none_akhir(
            a.days_since_last.map(Reverse),
            b.days_since_last.map(Reverse),
        ),
        UrutanSegmen::Nama => Ordering::Equal,
    };
    utama
        .then_with(|| bandingkan_none_akhir(nama_kecil(a), nama_kecil(b)))
        .then_with(|| a.pelanggan.id.cmp(&b.pelanggan.id))
}

pub fn saring_urut(
    rows: Vec<BarisSegmen>,
    s: &SaringanSegmen<'_>,
    urutan: UrutanSegmen,
) -> Vec<BarisSegmen> {
    let kata = pecah_kata(s.cari);
    let mut hasil: Vec<BarisSegmen> = rows
        .into_iter()
        .filter(|r| {
            s.segmen.is_none_or(|g| r.segment == g)
                && s.asal.is_none_or(|a| r.pelanggan.source == a)
                && cocok_cari(&r.pelanggan, &kata)
        })
        .collect();
    hasil.sort_by(|a, b| bandingkan(a, b, urutan));
    hasil
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tgl(h: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 29).unwrap() - chrono::Duration::days(h)
    }

    fn hari_ini() -> NaiveDate {
        tgl(0)
    }

    fn rfm(r: i64, umur: i64, f90: i64, ftot: i64) -> PelangganRfm {
        PelangganRfm {
            id: Uuid::nil(),
            name: Some("Budi".into()),
            phone: None,
            city: None,
            district: None,
            source: "walk_in".into(),
            first_purchase: (ftot > 0).then(|| tgl(umur)),
            last_purchase: (ftot > 0).then(|| tgl(r)),
            purchase_days_window: f90,
            purchase_days_total: ftot,
            revenue_window: Decimal::ZERO,
            revenue_total: Decimal::ZERO,
        }
    }

    fn kls(p: &PelangganRfm) -> Segmen {
        klasifikasi(p, hari_ini(), &AMBANG)
    }

    #[test]
    fn belum_belanja_bila_tanpa_hari_belanja() {
        assert_eq!(kls(&rfm(0, 0, 0, 0)), Segmen::BelumBelanja);
    }

    #[test]
    fn batas_recency_juara_14_15() {
        assert_eq!(kls(&rfm(14, 200, 4, 10)), Segmen::Juara);
        assert_eq!(kls(&rfm(15, 200, 4, 10)), Segmen::Setia);
    }

    #[test]
    fn batas_recency_setia_30_31() {
        assert_eq!(kls(&rfm(30, 200, 2, 10)), Segmen::Setia);
        assert_eq!(kls(&rfm(31, 200, 2, 10)), Segmen::Berisiko);
    }

    #[test]
    fn batas_recency_berisiko_90_91() {
        assert_eq!(kls(&rfm(90, 200, 0, 5)), Segmen::Berisiko);
        assert_eq!(kls(&rfm(91, 200, 0, 5)), Segmen::Pasif);
        assert_eq!(kls(&rfm(90, 200, 0, 1)), Segmen::SekaliBeli);
        assert_eq!(kls(&rfm(91, 200, 0, 1)), Segmen::Pasif);
    }

    #[test]
    fn batas_frekuensi_90_hari() {
        assert_eq!(kls(&rfm(5, 200, 4, 10)), Segmen::Juara);
        assert_eq!(kls(&rfm(5, 200, 3, 10)), Segmen::Setia);
        assert_eq!(kls(&rfm(5, 200, 2, 10)), Segmen::Setia);
        assert_eq!(kls(&rfm(5, 200, 1, 10)), Segmen::Sesekali);
    }

    #[test]
    fn batas_umur_baru_30_31() {
        assert_eq!(kls(&rfm(5, 30, 1, 1)), Segmen::Baru);
        assert_eq!(kls(&rfm(5, 31, 1, 1)), Segmen::Sesekali);
    }

    #[test]
    fn batas_total_hari_belanja() {
        assert_eq!(kls(&rfm(60, 200, 0, 1)), Segmen::SekaliBeli);
        assert_eq!(kls(&rfm(60, 200, 0, 2)), Segmen::Berisiko);
    }

    #[test]
    fn juara_mengalahkan_baru() {
        assert_eq!(kls(&rfm(1, 10, 4, 4)), Segmen::Juara);
        assert_eq!(kls(&rfm(1, 10, 3, 3)), Segmen::Baru);
    }

    #[test]
    fn baru_mengalahkan_setia() {
        assert_eq!(kls(&rfm(10, 25, 2, 2)), Segmen::Baru);
    }

    #[test]
    fn parse_dan_as_str_bolak_balik() {
        for g in Segmen::SEMUA {
            assert_eq!(Segmen::parse(g.as_str()), Some(g));
        }
        assert_eq!(Segmen::parse("tidak_ada"), None);
        assert_eq!(Segmen::parse(""), None);
        assert_eq!(Segmen::parse("Juara"), None);
    }

    #[test]
    fn nama_serde_sama_dengan_as_str() {
        for g in Segmen::SEMUA {
            assert_eq!(
                serde_json::to_value(g).unwrap(),
                serde_json::Value::String(g.as_str().into())
            );
        }
    }

    #[test]
    fn parse_urutan() {
        assert_eq!(UrutanSegmen::parse(None), Some(UrutanSegmen::Nilai));
        assert_eq!(UrutanSegmen::parse(Some("")), Some(UrutanSegmen::Nilai));
        assert_eq!(
            UrutanSegmen::parse(Some("nilai")),
            Some(UrutanSegmen::Nilai)
        );
        assert_eq!(
            UrutanSegmen::parse(Some("terakhir")),
            Some(UrutanSegmen::Terakhir)
        );
        assert_eq!(UrutanSegmen::parse(Some("lama")), Some(UrutanSegmen::Lama));
        assert_eq!(UrutanSegmen::parse(Some("nama")), Some(UrutanSegmen::Nama));
        assert_eq!(UrutanSegmen::parse(Some("acak")), None);
    }

    struct Isi<'a> {
        id: u128,
        nama: Option<&'a str>,
        telp: Option<&'a str>,
        source: &'a str,
        r: i64,
        ftot: i64,
        rw: i64,
        rt: i64,
    }

    fn baris(i: Isi<'_>) -> BarisSegmen {
        let mut p = rfm(i.r, 200, i.ftot, i.ftot);
        p.id = Uuid::from_u128(i.id);
        p.name = i.nama.map(Into::into);
        p.phone = i.telp.map(Into::into);
        p.source = i.source.into();
        p.revenue_window = Decimal::from(i.rw);
        p.revenue_total = Decimal::from(i.rt);
        jadikan_baris(vec![p], hari_ini(), &AMBANG).remove(0)
    }

    fn b(
        id: u128,
        nama: Option<&str>,
        source: &str,
        r: i64,
        ftot: i64,
        rw: i64,
        rt: i64,
    ) -> BarisSegmen {
        baris(Isi {
            id,
            nama,
            telp: None,
            source,
            r,
            ftot,
            rw,
            rt,
        })
    }

    fn contoh() -> Vec<BarisSegmen> {
        vec![
            baris(Isi {
                id: 1,
                nama: Some("Citra Dewi"),
                telp: Some("0812111"),
                source: "walk_in",
                r: 100,
                ftot: 3,
                rw: 0,
                rt: 500,
            }),
            baris(Isi {
                id: 2,
                nama: Some("Andi Budi"),
                telp: Some("0813222"),
                source: "marketplace",
                r: 5,
                ftot: 8,
                rw: 900,
                rt: 1000,
            }),
            baris(Isi {
                id: 3,
                nama: None,
                telp: None,
                source: "walk_in",
                r: 0,
                ftot: 0,
                rw: 0,
                rt: 0,
            }),
            baris(Isi {
                id: 4,
                nama: Some("budi santoso"),
                telp: None,
                source: "walk_in",
                r: 60,
                ftot: 2,
                rw: 100,
                rt: 300,
            }),
        ]
    }

    fn ids(v: &[BarisSegmen]) -> Vec<u128> {
        v.iter().map(|r| r.pelanggan.id.as_u128()).collect()
    }

    fn semua() -> SaringanSegmen<'static> {
        SaringanSegmen {
            segmen: None,
            asal: None,
            cari: None,
        }
    }

    #[test]
    fn jadikan_baris_mengisi_hari_sejak_terakhir() {
        let r = contoh();
        assert_eq!(r[0].days_since_last, Some(100));
        assert_eq!(r[2].days_since_last, None);
        assert_eq!(r[2].segment, Segmen::BelumBelanja);
        assert_eq!(r[1].segment, Segmen::Juara);
    }

    #[test]
    fn hitung_per_segmen_delapan_entri_termasuk_nol() {
        let h = hitung_per_segmen(&contoh(), None, None);
        assert_eq!(h.len(), 8);
        for (j, g) in h.iter().zip(Segmen::SEMUA) {
            assert_eq!(j.segment, g);
        }
        assert_eq!(h.iter().map(|j| j.customer_count).sum::<i64>(), 4);
        let baru = h.iter().find(|j| j.segment == Segmen::Baru).unwrap();
        assert_eq!(baru.customer_count, 0);
    }

    #[test]
    fn hitung_per_segmen_ikut_asal_dan_cari() {
        let rows = contoh();
        let total = |h: &[JumlahSegmen]| h.iter().map(|j| j.customer_count).sum::<i64>();
        assert_eq!(total(&hitung_per_segmen(&rows, Some("walk_in"), None)), 3);
        let h = hitung_per_segmen(&rows, None, Some("BUDI"));
        assert_eq!(total(&h), 2);
        assert_eq!(
            h.iter().map(|j| j.revenue_window).sum::<Decimal>(),
            Decimal::from(1000)
        );
        assert_eq!(
            total(&hitung_per_segmen(&rows, Some("walk_in"), Some("budi"))),
            1
        );
    }

    #[test]
    fn saring_segmen_asal_dan_cari_multi_kata() {
        let uji = |s: SaringanSegmen<'_>| ids(&saring_urut(contoh(), &s, UrutanSegmen::Nilai));
        assert_eq!(
            uji(SaringanSegmen {
                segmen: Some(Segmen::Juara),
                asal: None,
                cari: None
            }),
            vec![2]
        );
        assert_eq!(
            uji(SaringanSegmen {
                segmen: None,
                asal: Some("marketplace"),
                cari: None
            }),
            vec![2]
        );
        assert_eq!(
            uji(SaringanSegmen {
                segmen: None,
                asal: None,
                cari: Some("  budi andi ")
            }),
            vec![2]
        );
        assert_eq!(
            uji(SaringanSegmen {
                segmen: None,
                asal: None,
                cari: Some("0812")
            }),
            vec![1]
        );
        assert!(uji(SaringanSegmen {
            segmen: None,
            asal: None,
            cari: Some("zzz")
        })
        .is_empty());
    }

    #[test]
    fn urutan_nilai() {
        assert_eq!(
            ids(&saring_urut(contoh(), &semua(), UrutanSegmen::Nilai)),
            vec![2, 4, 1, 3]
        );
    }

    #[test]
    fn urutan_nilai_seri_pakai_total_lalu_nama() {
        let rows = vec![
            b(1, Some("B"), "walk_in", 5, 1, 10, 100),
            b(2, Some("A"), "walk_in", 5, 1, 10, 100),
            b(3, Some("C"), "walk_in", 5, 1, 10, 200),
        ];
        assert_eq!(
            ids(&saring_urut(rows, &semua(), UrutanSegmen::Nilai)),
            vec![3, 2, 1]
        );
    }

    #[test]
    fn urutan_terakhir_none_paling_akhir() {
        assert_eq!(
            ids(&saring_urut(contoh(), &semua(), UrutanSegmen::Terakhir)),
            vec![2, 4, 1, 3]
        );
    }

    #[test]
    fn urutan_lama_terlama_dulu_none_akhir() {
        assert_eq!(
            ids(&saring_urut(contoh(), &semua(), UrutanSegmen::Lama)),
            vec![1, 4, 2, 3]
        );
    }

    #[test]
    fn urutan_nama_huruf_kecil_none_akhir() {
        assert_eq!(
            ids(&saring_urut(contoh(), &semua(), UrutanSegmen::Nama)),
            vec![2, 4, 1, 3]
        );
    }

    #[test]
    fn seri_terakhir_pakai_nama_lalu_id() {
        let rows = vec![
            b(9, Some("Sama"), "walk_in", 5, 1, 0, 0),
            b(2, Some("sama"), "walk_in", 5, 1, 0, 0),
            b(5, None, "walk_in", 5, 1, 0, 0),
            b(1, None, "walk_in", 5, 1, 0, 0),
        ];
        assert_eq!(
            ids(&saring_urut(rows, &semua(), UrutanSegmen::Nilai)),
            vec![2, 9, 1, 5]
        );
    }
}
