//! Normalisasi teks variasi Shopee agar nama SEO varian bisa dibandingkan dengan teks variasi di label.

#[derive(Clone, Copy, PartialEq)]
enum Jenis {
    Angka,
    Huruf,
}

pub(crate) fn kunci_variasi(teks: &str) -> String {
    let karakter: Vec<char> = teks.to_lowercase().chars().collect();
    let mut token: Vec<(Jenis, String)> = Vec::new();
    let mut sedang: Option<Jenis> = None;

    for (i, &c) in karakter.iter().enumerate() {
        let jenis = if c.is_ascii_digit() {
            Some(Jenis::Angka)
        } else if c.is_alphanumeric() {
            Some(Jenis::Huruf)
        } else {
            None
        };
        match jenis {
            Some(j) => {
                if sedang == Some(j) {
                    token.last_mut().expect("token sedang berjalan").1.push(c);
                } else {
                    token.push((j, c.to_string()));
                    sedang = Some(j);
                }
            }
            None => {
                let desimal = (c == ',' || c == '.')
                    && sedang == Some(Jenis::Angka)
                    && karakter.get(i + 1).is_some_and(|n| n.is_ascii_digit());
                if desimal {
                    token
                        .last_mut()
                        .expect("token angka sedang berjalan")
                        .1
                        .push('.');
                } else {
                    sedang = None;
                }
            }
        }
    }

    token
        .into_iter()
        .map(|(jenis, isi)| match jenis {
            Jenis::Angka => rapikan_angka(isi),
            Jenis::Huruf => isi,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn rapikan_angka(isi: String) -> String {
    if isi.matches('.').count() != 1 {
        return isi;
    }
    let (depan, belakang) = isi.split_once('.').expect("tepat satu titik");
    let belakang = belakang.trim_end_matches('0');
    if belakang.is_empty() {
        depan.to_string()
    } else {
        format!("{depan}.{belakang}")
    }
}

#[cfg(test)]
mod tests {
    use super::kunci_variasi;

    fn sama(a: &str, b: &str) -> bool {
        kunci_variasi(a) == kunci_variasi(b)
    }

    #[test]
    fn pasangan_yang_sama() {
        assert!(sama("0,8 kg afco", " 0.8KG  AFCO "));
        assert!(sama("1.0 kg best chicken", "1 kg Best Chicken"));
        assert!(sama("0,80 kg - afco", "0.8 kg afco"));
        assert!(sama("Ayam, utuh", "ayam utuh"));
        assert!(sama("2 x 500 gr", "2x500gr"));
    }

    #[test]
    fn pasangan_yang_beda() {
        assert!(!sama("SP 08", "SP 8"));
        assert!(!sama("0,6 kg afco", "0,7 kg afco"));
    }

    #[test]
    fn hasil_kosong() {
        assert_eq!(kunci_variasi("--,."), "");
        assert_eq!(kunci_variasi(""), "");
        assert_eq!(kunci_variasi("   "), "");
    }

    #[test]
    fn bentuk_tepat() {
        assert_eq!(kunci_variasi("1.000.000"), "1.000.000");
        assert_eq!(kunci_variasi("0,8kg"), "0.8 kg");
        assert_eq!(kunci_variasi("800gr"), "800 gr");
        assert_eq!(kunci_variasi("sp08"), "sp 08");
        assert_eq!(kunci_variasi("0,8 kg afco"), "0.8 kg afco");
    }
}
