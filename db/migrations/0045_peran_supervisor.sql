-- Supervisor: kasir plus mengelola Pesanan Masuk (unggah label, kirim tiket ke pengepak, batalkan pesanan), tanpa laporan, produk, maupun pengaturan selain akun.
ALTER TABLE "users" DROP CONSTRAINT "users_role_check";
ALTER TABLE "users" ADD CONSTRAINT "users_role_check"
    CHECK (role IN ('owner', 'kasir', 'pengepak', 'supervisor'));
