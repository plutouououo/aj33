//! Ringkasan dasbor dan laporan: agregasi Postgres atas transaksi, produk, dan beban; "hari ini" memakai `AT TIME ZONE 'Asia/Jakarta'` di tiap SQL (ubah bersamaan bila zona berubah).

mod pelanggan;
mod repo;
mod routes;

pub use repo::hari_ini;
pub use routes::rentang_kueri;

pub fn router() -> axum::Router<crate::AppState> {
    routes::router().merge(pelanggan::router())
}
