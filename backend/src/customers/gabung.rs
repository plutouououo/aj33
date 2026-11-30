//! Logika murni penggabungan pelanggan duplikat: isian hasil, peringatan, alias, dan snapshot.

use crate::error::{AppError, AppResult};
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct DataPelanggan {
    pub id: Uuid,
    pub name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub city: Option<String>,
    pub district: Option<String>,
    pub external_username: Option<String>,
    pub external_customer_ref: Option<String>,
    pub source: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HasilIsian {
    pub name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub address: Option<String>,
    pub city: Option<String>,
    pub district: Option<String>,
    pub external_username: Option<String>,
    pub external_customer_ref: Option<String>,
    pub source: String,
    pub created_at: DateTime<Utc>,
}

fn bersih(nilai: &Option<String>) -> Option<String> {
    nilai
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn pilih(utama: &Option<String>, duplikat: &Option<String>) -> Option<String> {
    bersih(utama).or_else(|| bersih(duplikat))
}

fn label_asal(source: &str) -> &str {
    match source {
        "walk_in" => "Toko",
        "marketplace" => "Marketplace",
        lain => lain,
    }
}

fn berbeda(
    utama: &Option<String>,
    duplikat: &Option<String>,
    abaikan_besar_kecil: bool,
) -> Option<(String, String)> {
    let (u, d) = (bersih(utama)?, bersih(duplikat)?);
    let sama = if abaikan_besar_kecil {
        u.to_lowercase() == d.to_lowercase()
    } else {
        u == d
    };
    (!sama).then_some((u, d))
}

pub fn periksa_pasangan(utama: Uuid, duplikat: Uuid) -> AppResult<()> {
    if utama == duplikat {
        return Err(AppError::bad_request(
            "Pelanggan tidak bisa digabung dengan dirinya sendiri.",
        ));
    }
    Ok(())
}

pub fn rencana(utama: &DataPelanggan, duplikat: &DataPelanggan) -> (HasilIsian, Vec<String>) {
    let wilayah_utama = (bersih(&utama.city), bersih(&utama.district));
    let wilayah_duplikat = (bersih(&duplikat.city), bersih(&duplikat.district));
    let utama_tanpa_wilayah = wilayah_utama.0.is_none() && wilayah_utama.1.is_none();
    let (city, district) = if utama_tanpa_wilayah {
        wilayah_duplikat.clone()
    } else {
        wilayah_utama.clone()
    };

    let isian = HasilIsian {
        name: pilih(&utama.name, &duplikat.name),
        phone: pilih(&utama.phone, &duplikat.phone),
        email: pilih(&utama.email, &duplikat.email),
        address: pilih(&utama.address, &duplikat.address),
        city,
        district,
        external_username: pilih(&utama.external_username, &duplikat.external_username),
        external_customer_ref: pilih(
            &utama.external_customer_ref,
            &duplikat.external_customer_ref,
        ),
        source: utama.source.clone(),
        created_at: utama.created_at.min(duplikat.created_at),
    };

    let mut peringatan = Vec::new();
    if let Some((_, dup)) = berbeda(&utama.name, &duplikat.name, true) {
        peringatan.push(format!(
            "Nama duplikat \"{dup}\" tidak dipakai; nama utama dipertahankan."
        ));
    }
    if let Some((asli, dup)) = berbeda(&utama.phone, &duplikat.phone, false) {
        peringatan.push(format!(
            "Telepon duplikat ({dup}) tidak disimpan; telepon utama ({asli}) dipakai."
        ));
    }
    if let Some((_, dup)) = berbeda(&utama.email, &duplikat.email, true) {
        peringatan.push(format!("Email duplikat ({dup}) tidak disimpan."));
    }
    if berbeda(&utama.address, &duplikat.address, false).is_some() {
        if alias_dari(duplikat).is_some() {
            peringatan.push(
                "Alamat duplikat tidak disimpan di data pelanggan, tetapi tetap dikenali untuk label marketplace berikutnya."
                    .to_string(),
            );
        } else {
            peringatan.push("Alamat duplikat tidak disimpan.".to_string());
        }
    }
    let duplikat_punya_wilayah = wilayah_duplikat.0.is_some() || wilayah_duplikat.1.is_some();
    if !utama_tanpa_wilayah && duplikat_punya_wilayah && wilayah_utama != wilayah_duplikat {
        let bagian: Vec<String> = [wilayah_duplikat.1, wilayah_duplikat.0]
            .into_iter()
            .flatten()
            .collect();
        peringatan.push(format!(
            "Wilayah duplikat ({}) tidak dipakai; wilayah utama dipertahankan.",
            bagian.join(", ")
        ));
    }
    if utama.source != duplikat.source {
        peringatan.push(format!(
            "Asal duplikat ({}) berbeda; asal utama ({}) dipakai.",
            label_asal(&duplikat.source),
            label_asal(&utama.source)
        ));
    }
    (isian, peringatan)
}

pub fn alias_dari(duplikat: &DataPelanggan) -> Option<(String, String)> {
    let nama = duplikat.name.as_ref().filter(|v| !v.trim().is_empty())?;
    let alamat = duplikat.address.as_ref().filter(|v| !v.trim().is_empty())?;
    Some((nama.clone(), alamat.clone()))
}

pub fn snapshot(duplikat: &DataPelanggan) -> serde_json::Value {
    serde_json::json!({
        "id": duplikat.id,
        "name": duplikat.name,
        "phone": duplikat.phone,
        "email": duplikat.email,
        "address": duplikat.address,
        "city": duplikat.city,
        "district": duplikat.district,
        "external_username": duplikat.external_username,
        "external_customer_ref": duplikat.external_customer_ref,
        "source": duplikat.source,
        "created_at": duplikat.created_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn kosong(source: &str) -> DataPelanggan {
        DataPelanggan {
            id: Uuid::new_v4(),
            name: None,
            phone: None,
            email: None,
            address: None,
            city: None,
            district: None,
            external_username: None,
            external_customer_ref: None,
            source: source.to_string(),
            created_at: Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap(),
        }
    }

    fn s(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    #[test]
    fn id_sama_ditolak() {
        let id = Uuid::new_v4();
        assert!(periksa_pasangan(id, id).is_err());
        assert!(periksa_pasangan(id, Uuid::new_v4()).is_ok());
    }

    #[test]
    fn isi_dari_duplikat_bila_utama_kosong() {
        let utama = kosong("walk_in");
        let mut dup = kosong("walk_in");
        dup.name = s("Budi");
        dup.phone = s("0812");
        dup.email = s("b@x.id");
        dup.address = s("Jl. A");
        dup.external_username = s("budi99");
        dup.external_customer_ref = s("ref1");
        let (h, w) = rencana(&utama, &dup);
        assert_eq!(h.name, s("Budi"));
        assert_eq!(h.phone, s("0812"));
        assert_eq!(h.email, s("b@x.id"));
        assert_eq!(h.address, s("Jl. A"));
        assert_eq!(h.external_username, s("budi99"));
        assert_eq!(h.external_customer_ref, s("ref1"));
        assert!(w.is_empty());
    }

    #[test]
    fn utama_menang_bila_keduanya_ada() {
        let mut utama = kosong("walk_in");
        utama.name = s("Ani");
        utama.phone = s("0811");
        utama.email = s("a@x.id");
        utama.address = s("Jl. Utama");
        let mut dup = kosong("walk_in");
        dup.name = s("Budi");
        dup.phone = s("0812");
        dup.email = s("b@x.id");
        dup.address = s("Jl. Dup");
        let (h, _) = rencana(&utama, &dup);
        assert_eq!(h.name, s("Ani"));
        assert_eq!(h.phone, s("0811"));
        assert_eq!(h.email, s("a@x.id"));
        assert_eq!(h.address, s("Jl. Utama"));
    }

    #[test]
    fn spasi_dianggap_kosong() {
        let mut utama = kosong("walk_in");
        utama.name = s("   ");
        utama.city = s("  ");
        let mut dup = kosong("walk_in");
        dup.name = s("Budi");
        dup.city = s("Surabaya");
        dup.district = s("Gubeng");
        let (h, w) = rencana(&utama, &dup);
        assert_eq!(h.name, s("Budi"));
        assert_eq!(h.city, s("Surabaya"));
        assert_eq!(h.district, s("Gubeng"));
        assert!(w.is_empty());
    }

    #[test]
    fn wilayah_diambil_sebagai_pasangan() {
        let mut utama = kosong("walk_in");
        utama.city = s("Surabaya");
        let mut dup = kosong("walk_in");
        dup.city = s("Malang");
        dup.district = s("Klojen");
        let (h, _) = rencana(&utama, &dup);
        assert_eq!(h.city, s("Surabaya"));
        assert_eq!(h.district, None);

        let utama = kosong("walk_in");
        let (h, w) = rencana(&utama, &dup);
        assert_eq!(h.city, s("Malang"));
        assert_eq!(h.district, s("Klojen"));
        assert!(w.is_empty());
    }

    #[test]
    fn created_at_terawal_dan_source_utama() {
        let mut utama = kosong("walk_in");
        let mut dup = kosong("marketplace");
        dup.created_at = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
        let (h, _) = rencana(&utama, &dup);
        assert_eq!(h.created_at, dup.created_at);
        assert_eq!(h.source, "walk_in");

        utama.created_at = Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0).unwrap();
        let (h, _) = rencana(&utama, &dup);
        assert_eq!(h.created_at, utama.created_at);
    }

    #[test]
    fn semua_peringatan_persis_dan_berurutan() {
        let mut utama = kosong("walk_in");
        utama.name = s("Ani");
        utama.phone = s("0811");
        utama.email = s("a@x.id");
        utama.address = s("Jl. Utama");
        utama.city = s("Surabaya");
        utama.district = s("Gubeng");
        let mut dup = kosong("marketplace");
        dup.name = s("Budi");
        dup.phone = s("0812");
        dup.email = s("b@x.id");
        dup.address = s("Jl. Dup");
        dup.city = s("Malang");
        dup.district = s("Klojen");
        let (_, w) = rencana(&utama, &dup);
        assert_eq!(
            w,
            vec![
                "Nama duplikat \"Budi\" tidak dipakai; nama utama dipertahankan.",
                "Telepon duplikat (0812) tidak disimpan; telepon utama (0811) dipakai.",
                "Email duplikat (b@x.id) tidak disimpan.",
                "Alamat duplikat tidak disimpan di data pelanggan, tetapi tetap dikenali untuk label marketplace berikutnya.",
                "Wilayah duplikat (Klojen, Malang) tidak dipakai; wilayah utama dipertahankan.",
                "Asal duplikat (Marketplace) berbeda; asal utama (Toko) dipakai.",
            ]
        );
    }

    #[test]
    fn peringatan_alamat_tanpa_alias() {
        let mut utama = kosong("walk_in");
        utama.address = s("Jl. Utama");
        let mut dup = kosong("walk_in");
        dup.address = s("Jl. Dup");
        let (_, w) = rencana(&utama, &dup);
        assert_eq!(w, vec!["Alamat duplikat tidak disimpan."]);
    }

    #[test]
    fn peringatan_asal_marketplace_ke_toko_dan_sebaliknya() {
        let utama = kosong("marketplace");
        let dup = kosong("walk_in");
        let (_, w) = rencana(&utama, &dup);
        assert_eq!(
            w,
            vec!["Asal duplikat (Toko) berbeda; asal utama (Marketplace) dipakai."]
        );
    }

    #[test]
    fn peringatan_wilayah_melewati_bagian_kosong() {
        let mut utama = kosong("walk_in");
        utama.city = s("Surabaya");
        let mut dup = kosong("walk_in");
        dup.city = s("Malang");
        let (_, w) = rencana(&utama, &dup);
        assert_eq!(
            w,
            vec!["Wilayah duplikat (Malang) tidak dipakai; wilayah utama dipertahankan."]
        );
    }

    #[test]
    fn nama_dan_email_tanpa_beda_huruf_telepon_persis() {
        let mut utama = kosong("marketplace");
        utama.name = s("Ani Wati");
        utama.email = s("A@X.id");
        utama.phone = s("0811");
        let mut dup = kosong("marketplace");
        dup.name = s("  ani wati ");
        dup.email = s("a@x.ID");
        dup.phone = s(" 0811 ");
        let (_, w) = rencana(&utama, &dup);
        assert!(w.is_empty());

        dup.phone = s("+62811");
        let (_, w) = rencana(&utama, &dup);
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn tanpa_peringatan_bila_salah_satu_kosong() {
        let mut utama = kosong("walk_in");
        utama.name = s("Ani");
        let mut dup = kosong("walk_in");
        dup.phone = s("0812");
        let (_, w) = rencana(&utama, &dup);
        assert!(w.is_empty());
    }

    #[test]
    fn alias_hanya_bila_nama_dan_alamat_ada() {
        let mut dup = kosong("marketplace");
        assert_eq!(alias_dari(&dup), None);
        dup.name = s("Budi");
        assert_eq!(alias_dari(&dup), None);
        dup.address = s("   ");
        assert_eq!(alias_dari(&dup), None);
        dup.address = s("Jl. A No. 1");
        assert_eq!(
            alias_dari(&dup),
            Some(("Budi".to_string(), "Jl. A No. 1".to_string()))
        );
        dup.name = None;
        assert_eq!(alias_dari(&dup), None);
    }

    #[test]
    fn alias_tak_peduli_source() {
        let mut dup = kosong("walk_in");
        dup.name = s("Budi");
        dup.address = s("Jl. A");
        assert!(alias_dari(&dup).is_some());
    }

    #[test]
    fn snapshot_memuat_semua_field() {
        let mut dup = kosong("marketplace");
        dup.name = s("Budi");
        dup.phone = s("0812");
        let v = snapshot(&dup);
        let obj = v.as_object().unwrap();
        for kunci in [
            "id",
            "name",
            "phone",
            "email",
            "address",
            "city",
            "district",
            "external_username",
            "external_customer_ref",
            "source",
            "created_at",
        ] {
            assert!(obj.contains_key(kunci), "hilang: {kunci}");
        }
        assert_eq!(v["name"], "Budi");
        assert_eq!(v["email"], serde_json::Value::Null);
        assert_eq!(v["source"], "marketplace");
        assert_eq!(v["id"], dup.id.to_string());
    }
}
