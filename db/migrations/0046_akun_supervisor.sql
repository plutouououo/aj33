-- Akun supervisor `ocha`, dipasang lewat migrasi seperti `pengepak` di 0028 karena belum ada halaman kelola pengguna.
-- Password awal: ocha123; must_change_password memaksa diganti saat login pertama, jadi hash di git ini hanya berlaku sekali.
-- ON CONFLICT DO NOTHING agar tak menimpa password yang sudah diganti.
INSERT INTO users (name, email_or_username, password_hash, role, is_active, must_change_password)
VALUES (
    'Ocha',
    'ocha',
    '$2a$10$bqq8AVIQrHAyjID0ck67m.sg/.md.clLCs8zxLy3tYM6tnX8QrhMO',
    'supervisor',
    true,
    true
)
ON CONFLICT (email_or_username) DO NOTHING;
