//! Pelanggan toko: dipilih kasir saat checkout, dibuat di tempat bila belum ada.

mod gabung;
mod gabung_repo;
mod gabung_routes;
mod repo;
mod routes;

pub fn router() -> axum::Router<crate::AppState> {
    routes::router().merge(gabung_routes::router())
}
