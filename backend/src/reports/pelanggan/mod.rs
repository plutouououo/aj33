//! Analitik dan segmentasi pelanggan: beli ulang, nilai pelanggan, jam ramai, wilayah, akuisisi, kohort, dan segmen RFM.

mod repo_retensi;
mod repo_ringkasan;
mod repo_segmen;
mod routes;
mod segmen;

use super::repo::{Rentang, SalesFilter};
use chrono::NaiveDate;

pub use routes::router;

#[derive(Debug, Clone)]
pub struct SaringanPelanggan {
    pub rentang: Rentang,
    pub channel: Option<String>,
}

impl SaringanPelanggan {
    pub fn jendela(&self) -> (Option<NaiveDate>, Option<NaiveDate>) {
        self.rentang.jendela()
    }

    pub fn sebelumnya(&self) -> Option<Self> {
        let pembanding = SalesFilter {
            rentang: self.rentang.clone(),
            ..Default::default()
        }
        .sebelumnya()?;
        Some(Self {
            rentang: pembanding.rentang,
            channel: self.channel.clone(),
        })
    }
}
