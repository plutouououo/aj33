-- Data uji pelanggan (DEVELOPMENT SAJA): ±300 pelanggan, 12 bulan transaksi di tiga kanal, pasangan duplikat untuk uji gabung.
-- Jalankan: docker compose exec -T postgres psql -U postgres -d aj33 -v ON_ERROR_STOP=1 < scripts/seed-pelanggan-dev.sql
-- Aman diulang: bila transaksi berkunci 'seed-pelanggan:%' sudah ada, semua sisipan dilewati; tanggal relatif terhadap hari ini (Jakarta) saat pertama dijalankan.
-- Butuh akun owner dan lima produk contoh dari db/seed/dev.sql (id 33333333-...-3311..3314 dan 67fef63a-...).
BEGIN;

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM users WHERE role = 'owner') THEN
    RAISE EXCEPTION 'Akun owner tidak ada; jalankan scripts/seed-dev.sh dulu.';
  END IF;
  IF (SELECT count(*) FROM products WHERE id IN (
        '33333333-3333-4333-8333-333333333314', '33333333-3333-4333-8333-333333333312',
        '33333333-3333-4333-8333-333333333311', '33333333-3333-4333-8333-333333333313',
        '67fef63a-480a-40fe-9e28-961266074c46')) <> 5 THEN
    RAISE EXCEPTION 'Produk contoh tidak lengkap; jalankan scripts/seed-dev.sh dulu.';
  END IF;
END $$;

CREATE TEMP TABLE gate ON COMMIT DROP AS
SELECT NOT EXISTS (SELECT 1 FROM transactions WHERE idempotency_key LIKE 'seed-pelanggan:%') AS baru;

CREATE TEMP TABLE h ON COMMIT DROP AS
SELECT (now() AT TIME ZONE 'Asia/Jakarta')::date AS hari,
       (SELECT id FROM users WHERE role = 'owner' ORDER BY created_at, id LIMIT 1) AS owner_id;

CREATE TEMP TABLE prod ON COMMIT DROP AS
SELECT v.i, p.id, p.name AS nama, p.price AS harga, p.cost_price AS biaya
FROM (VALUES (1, '33333333-3333-4333-8333-333333333314'::uuid), (2, '33333333-3333-4333-8333-333333333312'::uuid),
             (3, '33333333-3333-4333-8333-333333333311'::uuid), (4, '33333333-3333-4333-8333-333333333313'::uuid),
             (5, '67fef63a-480a-40fe-9e28-961266074c46'::uuid)) v(i, id)
JOIN products p ON p.id = v.id;

CREATE TEMP TABLE kota ON COMMIT DROP AS
SELECT * FROM (VALUES
  (1, 'Surabaya', 'Gubeng', 'Rungkut', 'Wonokromo'),
  (2, 'Sleman', 'Depok', 'Mlati', 'Ngaglik'),
  (3, 'Bandung', 'Coblong', 'Cicendo', 'Lengkong'),
  (4, 'Jakarta Selatan', 'Tebet', 'Kebayoran Baru', 'Cilandak'),
  (5, 'Malang', 'Lowokwaru', 'Klojen', 'Blimbing'),
  (6, 'Semarang', 'Tembalang', 'Banyumanik', 'Gajahmungkur'),
  (7, 'Bekasi', 'Bekasi Barat', 'Bekasi Timur', 'Jatiasih'),
  (8, 'Yogyakarta', 'Gondokusuman', 'Umbulharjo', 'Kotagede'),
  (9, 'Medan', 'Medan Baru', 'Medan Petisah', 'Medan Johor')
) k(idx, kota, kec1, kec2, kec3);

CREATE TEMP TABLE segdef ON COMMIT DROP AS
SELECT * FROM (VALUES
  ('belum_belanja', 25, 1), ('juara', 20, 26), ('baru', 30, 46), ('setia', 35, 76),
  ('sesekali', 35, 111), ('berisiko', 30, 146), ('sekali_beli', 35, 176), ('pasif', 50, 211)
) s(seg, jumlah, mulai);

-- kanal: toko, shopee, tiktok, atau campur (bergantian per pembelian).
CREATE TEMP TABLE pel (
  n int PRIMARY KEY, seg text, k int, name text, phone text, email text, address text,
  city text, district text, source text, ext_user text, ext_ref text, kanal text, dibuat_off int
) ON COMMIT DROP;

INSERT INTO pel (n, seg, k, kanal, source)
SELECT g.n, s.seg, g.n - s.mulai + 1,
       CASE g.n % 10 WHEN 6 THEN 'shopee' WHEN 7 THEN 'shopee' WHEN 8 THEN 'tiktok' WHEN 9 THEN 'campur' ELSE 'toko' END,
       CASE WHEN g.n % 10 IN (6, 7, 8) THEN 'marketplace' ELSE 'walk_in' END
FROM generate_series(1, 260) g(n)
JOIN segdef s ON g.n BETWEEN s.mulai AND s.mulai + s.jumlah - 1;

UPDATE pel p SET
  name = CASE WHEN p.n % 47 = 0 AND p.source = 'walk_in' THEN NULL
         ELSE (ARRAY['Budi','Siti','Andi','Rina','Joko','Dewi','Eko','Nur','Rudi','Tika','Bayu','Yanti','Dedi','Mira','Hari','Ayu','Doni','Lia','Tono','Putri'])[p.n % 20 + 1]
              || ' ' ||
              (ARRAY['Santoso','Wijaya','Hidayat','Saputra','Lestari','Utami','Kusuma','Pratama','Nugraha','Susanto','Firmansyah','Rahayu','Permana','Setiadi','Maharani','Gunawan','Halim','Purnomo','Wibowo','Handayani','Siregar','Nasution','Tanjung','Simanjuntak','Hutapea'])[(p.n / 20) % 25 + 1]
         END,
  phone = CASE WHEN p.n % 11 = 0 THEN NULL ELSE '08' || lpad((5000000000 + p.n * 7919)::text, 10, '0') END,
  email = CASE WHEN p.n % 6 = 0 THEN 'pelanggan' || p.n || '@contoh.id' END,
  address = CASE WHEN p.source = 'marketplace' OR p.n % 2 = 0
            THEN 'Jl. ' || (ARRAY['Mawar','Kenari','Merpati','Anggrek','Dahlia','Flamboyan','Kamboja','Teratai'])[p.n % 8 + 1] || ' No. ' || (p.n % 97 + 1) END,
  ext_user = CASE WHEN p.source = 'marketplace' THEN 'pembeli_' || p.n END,
  ext_ref = CASE WHEN p.source = 'marketplace' THEN 'BUY-' || lpad(p.n::text, 6, '0') END;

UPDATE pel p SET
  city = CASE
    WHEN p.n % 29 = 0 THEN ''
    ELSE (
      SELECT CASE p.n % 4 WHEN 0 THEN k.kota WHEN 1 THEN upper(k.kota) WHEN 2 THEN lower(k.kota) ELSE ' ' || k.kota || ' ' END
      FROM kota k
      WHERE k.idx = CASE WHEN p.n % 4 = 0 THEN 1 WHEN p.n % 5 = 0 THEN 2 ELSE 1 + (p.n * 7 + p.n / 3) % 10 END
    )
  END,
  district = CASE
    WHEN p.n % 29 = 0 OR p.n % 5 = 0 THEN NULL
    ELSE (
      SELECT CASE p.n % 3 WHEN 0 THEN k.kec1 WHEN 1 THEN k.kec2 ELSE k.kec3 END
      FROM kota k
      WHERE k.idx = CASE WHEN p.n % 4 = 0 THEN 1 WHEN p.n % 5 = 0 THEN 2 ELSE 1 + (p.n * 7 + p.n / 3) % 10 END
    )
  END;

-- Pelanggan batas ambang segmen (nama memuat segmen yang diharapkan).
INSERT INTO pel (n, seg, k, name, phone, address, city, district, source, kanal) VALUES
  (261, 'juara',       1, 'Batas juara R14',        '081500000261', 'Jl. Batas 1', 'Surabaya', 'Gubeng', 'walk_in', 'toko'),
  (262, 'setia',       1, 'Batas setia R15',        '081500000262', 'Jl. Batas 2', 'Surabaya', 'Rungkut', 'walk_in', 'toko'),
  (263, 'baru',        1, 'Batas baru umur30',      '081500000263', 'Jl. Batas 3', 'Sleman', 'Depok', 'walk_in', 'toko'),
  (264, 'sekali_beli', 1, 'Batas sekali beli R31',  '081500000264', 'Jl. Batas 4', 'Sleman', 'Mlati', 'walk_in', 'toko'),
  (265, 'sekali_beli', 2, 'Batas sekali beli R90',  '081500000265', 'Jl. Batas 5', 'Bandung', 'Coblong', 'walk_in', 'toko'),
  (266, 'pasif',       1, 'Batas pasif R91',        '081500000266', 'Jl. Batas 6', 'Bandung', 'Cicendo', 'walk_in', 'toko'),
  (267, 'sesekali',    1, 'Batas sesekali R30',     '081500000267', 'Jl. Batas 7', 'Malang', 'Klojen', 'walk_in', 'toko'),
  (268, 'berisiko',    1, 'Batas berisiko R31',     '081500000268', 'Jl. Batas 8', 'Malang', 'Blimbing', 'walk_in', 'toko');

-- Pelanggan yang satu-satunya belanjanya jatuh di 23.30 WIB hari terakhir tiap bulan (11 bulan terakhir).
INSERT INTO pel (n, seg, k, name, phone, address, city, district, source, kanal)
SELECT 300 + b, 'malam_akhir_bulan', b, 'Malam Akhir Bulan ' || to_char((date_trunc('month', (SELECT hari FROM h)::timestamp) - b * interval '1 month')::date, 'YYYY-MM'),
       '08160000' || lpad(b::text, 4, '0'), 'Jl. Malam No. ' || b, 'Surabaya', 'Gubeng', 'walk_in', 'toko'
FROM generate_series(1, 11) b;

-- Pasangan duplikat untuk uji gabung (utama = nomor ganjil lebih awal, duplikat = pasangannya; trio 413-415 untuk rantai A>B>C).
INSERT INTO pel (n, seg, k, name, phone, email, address, city, district, source, ext_user, ext_ref, kanal, dibuat_off) VALUES
  (401, 'dup_utama',     1, 'Hendra Kurniawan',     '081234560001', NULL, 'Jl. Raya Gubeng 10', 'Surabaya', 'Gubeng', 'walk_in', NULL, NULL, 'toko', 380),
  (402, 'dup_duplikat',  1, 'Pak Hendra Toko Baru', '+6281234560001', NULL, NULL, 'surabaya', NULL, 'walk_in', NULL, NULL, 'toko', 100),
  (403, 'dup_utama',     2, 'Wahyu Prasetyo',       '081355500002', 'wahyu@contoh.id', 'Jl. Kaliurang Km 5', 'Yogyakarta', 'Depok', 'walk_in', NULL, NULL, 'toko', 390),
  (404, 'dup_duplikat',  2, 'wahyu prasetyo ',      '081355500099', NULL, 'Jl. Kaliurang Km 7', 'Yogyakarta', 'Depok', 'walk_in', NULL, NULL, 'toko', 120),
  (405, 'dup_utama',     3, 'Agus Setiawan',        '081377700003', NULL, 'Jl. Soekarno Hatta 8', 'Malang', 'Lowokwaru', 'walk_in', NULL, NULL, 'toko', 370),
  (406, 'dup_duplikat',  3, 'Agus Setiyawan',       '081377700033', NULL, 'Jl. Soekarno Hatta 18', 'MALANG', 'Klojen', 'walk_in', NULL, NULL, 'toko', 90),
  (407, 'dup_utama',     4, 'Bu Ratna',             '081300000004', NULL, 'Jl. Kenanga No. 12, RT 03/RW 05', 'Bandung', 'Coblong', 'walk_in', NULL, NULL, 'toko', 360),
  (408, 'dup_duplikat',  4, 'Ratna Catering',       '081300000044', NULL, 'Jl. Kenanga No. 12, RT 03/RW 05', 'Bandung', NULL, 'walk_in', NULL, NULL, 'toko', 80),
  (409, 'dup_utama',     5, 'Lina Marlina',         '081311100005', 'lina@contoh.id', 'Jl. Melati 5', 'Sleman', 'Depok', 'walk_in', NULL, NULL, 'toko', 350),
  (410, 'dup_duplikat',  5, 'Dimas Pratama',        '081322200055', 'dimas@contoh.id', 'Jl. Cendana 9 Jakarta', 'Jakarta Selatan', 'Tebet', 'marketplace', 'dimas_p', 'SHP-DIMAS-01', 'shopee', 70),
  (411, 'dup_utama',     6, 'Fajar Nugroho',        NULL, NULL, NULL, NULL, NULL, 'walk_in', NULL, NULL, 'toko', 340),
  (412, 'dup_duplikat',  6, 'fajar nugroho',        NULL, NULL, 'Jl. Pandanaran 3', 'Semarang', 'Tembalang', 'marketplace', 'fajar_n', 'SHP-FAJAR-01', 'shopee', 60),
  (413, 'dup_rantai',    1, 'Sari Indah',           '081298760003', NULL, 'Jl. Veteran 1 Solo', 'Surakarta', 'Laweyan', 'marketplace', 'sari_a', 'SHP-SARI-A', 'shopee', 330),
  (414, 'dup_rantai',    2, 'Sari Indah Shop',      '6281298760003', NULL, 'Jl. Veteran 1A Solo', 'Surakarta', 'Laweyan', 'marketplace', 'sari_b', 'SHP-SARI-B', 'shopee', 200),
  (415, 'dup_rantai',    3, 'Toko Sari',            '081298760003', NULL, 'Jl. Veteran 1B Solo', 'Surakarta', 'Banjarsari', 'marketplace', 'sari_c', 'SHP-SARI-C', 'shopee', 50),
  (416, 'dup_utama',     7, 'Maya Anggraini',       '081344400007', NULL, 'Jl. Ahmad Yani 20', 'Bekasi', 'Bekasi Barat', 'walk_in', NULL, NULL, 'toko', 320),
  (417, 'dup_duplikat',  7, 'Maya Anggraini',       '081344400077', NULL, 'Jl. Ahmad Yani 22', 'Bekasi', 'Bekasi Barat', 'walk_in', NULL, NULL, 'toko', 40);

-- Jadwal pembelian: src = asal baris; n NULL = pembeli anonim.
CREATE TEMP TABLE jadwal (src text, n int, off int, hh int, mm int, kanal text, status text) ON COMMIT DROP;

INSERT INTO jadwal (src, n, off, kanal, status)
SELECT 'a', p.n, o.off,
       CASE p.kanal WHEN 'campur' THEN (ARRAY['toko','shopee','tiktok'])[o.urut % 3 + 1] ELSE p.kanal END,
       'completed'
FROM pel p
CROSS JOIN LATERAL unnest(
  CASE p.seg
    WHEN 'juara' THEN ARRAY[1 + p.k % 13, 8 + p.k % 13 + p.k % 5, 21 + p.k % 13, 41 + p.k % 13, 121 + p.k % 13, 201 + p.k % 13]
    WHEN 'baru' THEN CASE WHEN p.k % 2 = 0 THEN ARRAY[5 + p.k % 25, 1 + p.k % 25] ELSE ARRAY[5 + p.k % 25] END
    WHEN 'setia' THEN
      CASE WHEN p.k % 4 = 0 THEN ARRAY[2 + p.k % 10, 12 + p.k % 10, 37 + p.k % 10, 190 + p.k % 10]
           ELSE ARRAY[15 + p.k % 15, 25 + p.k % 15, 50 + p.k % 15, 165 + p.k % 15] END
    WHEN 'sesekali' THEN ARRAY[3 + p.k % 27, 103 + p.k % 27 + p.k % 50, 223 + p.k % 27]
    WHEN 'berisiko' THEN
      CASE WHEN p.k % 3 = 0 THEN ARRAY[35 + p.k % 50, 55 + p.k % 50 + p.k % 30, 185 + p.k % 50]
           ELSE ARRAY[35 + p.k % 50, 55 + p.k % 50 + p.k % 30] END
    WHEN 'sekali_beli' THEN ARRAY[35 + p.k % 50]
    WHEN 'pasif' THEN CASE WHEN p.k % 2 = 0 THEN ARRAY[95 + p.k % 230, 125 + p.k % 230] ELSE ARRAY[95 + p.k % 230] END
    ELSE ARRAY[]::int[]
  END
) WITH ORDINALITY AS o(off, urut)
WHERE p.n <= 260;

-- Belum belanja: sebagian hanya punya transaksi void, tetap belum belanja.
INSERT INTO jadwal (src, n, off, kanal, status)
SELECT 'v', p.n, 2 + p.k, CASE p.kanal WHEN 'campur' THEN 'toko' ELSE p.kanal END, 'voided'
FROM pel p WHERE p.seg = 'belum_belanja' AND p.k % 5 = 0;

-- Void tambahan pada pelanggan yang sudah belanja; tak boleh mengubah segmen.
INSERT INTO jadwal (src, n, off, kanal, status)
SELECT 'v', p.n, 1 + p.n % 20, CASE p.kanal WHEN 'campur' THEN 'toko' ELSE p.kanal END, 'voided'
FROM pel p WHERE p.n <= 260 AND p.seg <> 'belum_belanja' AND p.n % 9 = 0;

-- Pelanggan batas: offset tepat di ambang aturan segmen.
INSERT INTO jadwal (src, n, off, kanal, status) VALUES
  ('b', 261, 14, 'toko', 'completed'), ('b', 261, 30, 'toko', 'completed'), ('b', 261, 50, 'toko', 'completed'), ('b', 261, 80, 'toko', 'completed'),
  ('b', 262, 15, 'toko', 'completed'), ('b', 262, 30, 'toko', 'completed'), ('b', 262, 50, 'toko', 'completed'), ('b', 262, 80, 'toko', 'completed'), ('b', 262, 200, 'toko', 'completed'),
  ('b', 263, 30, 'toko', 'completed'),
  ('b', 264, 31, 'toko', 'completed'),
  ('b', 265, 90, 'toko', 'completed'),
  ('b', 266, 91, 'toko', 'completed'),
  ('b', 267, 30, 'toko', 'completed'), ('b', 267, 200, 'toko', 'completed'),
  ('b', 268, 31, 'toko', 'completed'), ('b', 268, 100, 'toko', 'completed');

-- Pasangan duplikat: transaksi selesai, void, dan beda kanal pada pihak duplikat.
INSERT INTO jadwal (src, n, off, kanal, status) VALUES
  ('d', 401, 3, 'toko', 'completed'), ('d', 401, 20, 'toko', 'completed'), ('d', 401, 45, 'toko', 'completed'), ('d', 401, 70, 'toko', 'completed'),
  ('d', 402, 10, 'toko', 'completed'), ('d', 402, 60, 'toko', 'completed'),
  ('d', 403, 25, 'toko', 'completed'), ('d', 403, 300, 'toko', 'completed'),
  ('d', 404, 40, 'toko', 'completed'), ('d', 404, 38, 'toko', 'voided'), ('d', 404, 200, 'toko', 'completed'),
  ('d', 405, 5, 'toko', 'completed'), ('d', 405, 150, 'toko', 'completed'),
  ('d', 406, 70, 'toko', 'completed'),
  ('d', 407, 50, 'toko', 'completed'), ('d', 407, 120, 'toko', 'completed'), ('d', 407, 250, 'toko', 'completed'),
  ('d', 408, 60, 'toko', 'completed'),
  ('d', 409, 8, 'toko', 'completed'), ('d', 409, 33, 'toko', 'completed'), ('d', 409, 90, 'toko', 'completed'),
  ('d', 410, 12, 'shopee', 'completed'), ('d', 410, 200, 'shopee', 'completed'), ('d', 410, 14, 'shopee', 'voided'),
  ('d', 411, 20, 'toko', 'completed'),
  ('d', 412, 45, 'shopee', 'completed'), ('d', 412, 100, 'shopee', 'completed'),
  ('d', 413, 15, 'shopee', 'completed'), ('d', 413, 80, 'shopee', 'completed'),
  ('d', 414, 25, 'shopee', 'completed'),
  ('d', 415, 55, 'shopee', 'completed'), ('d', 415, 40, 'tiktok', 'completed'),
  ('d', 416, 6, 'toko', 'completed'), ('d', 416, 40, 'toko', 'completed');

-- Hari terakhir tiap bulan pukul 23.30 WIB: satu pelanggan teridentifikasi dan satu pembeli anonim.
INSERT INTO jadwal (src, n, off, hh, mm, kanal, status)
SELECT 'm', 300 + b, (SELECT hari FROM h) - (date_trunc('month', (SELECT hari FROM h)::timestamp) - (b - 1) * interval '1 month' - interval '1 day')::date, 23, 30, 'toko', 'completed'
FROM generate_series(1, 11) b;
INSERT INTO jadwal (src, n, off, hh, mm, kanal, status)
SELECT 'm', NULL, (SELECT hari FROM h) - (date_trunc('month', (SELECT hari FROM h)::timestamp) - (b - 1) * interval '1 month' - interval '1 day')::date, 23, 30, 'toko', 'completed'
FROM generate_series(1, 11) b;

-- Tanggal 1 tiap bulan pukul 00.15 WIB (masih bulan sebelumnya menurut UTC), pembeli anonim.
INSERT INTO jadwal (src, n, off, hh, mm, kanal, status)
SELECT 'f', NULL, (SELECT hari FROM h) - (date_trunc('month', (SELECT hari FROM h)::timestamp) - b * interval '1 month')::date, 0, 15, 'toko', 'completed'
FROM generate_series(0, 11) b;

-- Pembeli anonim tersebar setahun; sebagian di marketplace dan sebagian void.
INSERT INTO jadwal (src, n, off, kanal, status)
SELECT 'e', NULL, CASE WHEN g % 50 = 0 THEN 0 ELSE (g * 37) % 365 END,
       CASE WHEN g % 9 = 0 THEN 'shopee' WHEN g % 13 = 0 THEN 'tiktok' ELSE 'toko' END,
       CASE WHEN g % 25 = 0 THEN 'voided' ELSE 'completed' END
FROM generate_series(1, 700) g;

UPDATE jadwal j SET
  hh = COALESCE(j.hh, 8 + (COALESCE(j.n, 0) * 5 + j.off * 3 + length(j.src)) % 12),
  mm = COALESCE(j.mm, (COALESCE(j.n, 0) * 7 + j.off * 11) % 60);

DELETE FROM jadwal WHERE NOT (SELECT baru FROM gate);
DELETE FROM pel WHERE NOT (SELECT baru FROM gate);

CREATE TEMP TABLE tx ON COMMIT DROP AS
SELECT row_number() OVER (ORDER BY j.src, j.n NULLS FIRST, j.off, j.hh, j.mm, j.kanal, j.status)::int AS no,
       j.n, j.kanal, j.status,
       least(((SELECT hari FROM h) - j.off + make_time(j.hh, j.mm, 0))::timestamp AT TIME ZONE 'Asia/Jakarta',
             now() - interval '1 minute') AS ts
FROM jadwal j;

CREATE TEMP TABLE item ON COMMIT DROP AS
SELECT t.no, 1 AS urut, p.id AS product_id, p.nama, p.harga, 1 + t.no % 3 AS qty
FROM tx t JOIN prod p ON p.i = 1 + t.no % 4
UNION ALL
SELECT t.no, 2, p.id, p.nama, p.harga, 1 + t.no % 2
FROM tx t JOIN prod p ON p.i = 1 + (t.no + 1) % 4
WHERE t.no % 3 = 0
UNION ALL
SELECT t.no, 3, p.id, p.nama, p.harga, 2
FROM tx t JOIN prod p ON p.i = 5
WHERE t.no % 23 = 0;

CREATE TEMP TABLE tx2 ON COMMIT DROP AS
SELECT t.*, s.subtotal,
       CASE WHEN t.no % 10 = 0 THEN floor(s.subtotal * 0.05 / 100) * 100 ELSE 0 END AS diskon,
       CASE WHEN t.kanal = 'toko' THEN 0 ELSE 12000 + 3000 * (t.no % 3) END AS ongkir,
       (t.kanal <> 'toko' AND t.no % 2 = 0) AS ongkir_toko,
       p.name AS nama_pelanggan
FROM tx t
JOIN (SELECT no, sum(qty * harga) AS subtotal FROM item GROUP BY no) s ON s.no = t.no
LEFT JOIN pel p ON p.n = t.n;

CREATE TEMP TABLE tx3 ON COMMIT DROP AS
SELECT t.*,
       t.subtotal - t.diskon AS bersih,
       round(0.005 * (t.subtotal - t.diskon)) AS pph,
       CASE t.kanal WHEN 'shopee' THEN 0.08 WHEN 'tiktok' THEN 0.05 ELSE 0 END AS komisi_persen,
       CASE t.kanal WHEN 'tiktok' THEN 0.02 ELSE 0 END AS dinamis_persen,
       CASE WHEN t.kanal = 'toko' THEN 0 ELSE 1250 END AS proses
FROM tx2 t;

INSERT INTO customers (id, name, phone, email, address, city, district, source, external_customer_ref, external_username, created_at, updated_at)
SELECT md5('seed-pelanggan:c:' || p.n)::uuid, p.name, p.phone, p.email, p.address, p.city, p.district, p.source, p.ext_ref, p.ext_user,
       COALESCE(
         CASE WHEN p.dibuat_off IS NOT NULL THEN now() - p.dibuat_off * interval '1 day' END,
         (SELECT min(t.ts) FROM tx t WHERE t.n = p.n) - interval '1 day',
         now() - (5 + p.k * 3) * interval '1 day'),
       now()
FROM pel p
ON CONFLICT (id) DO NOTHING;

INSERT INTO transactions (id, idempotency_key, type, customer_id, cashier_user_id, payment_method, subtotal, total_amount, amount_paid, change_amount,
                          status, voided_at, voided_by, void_reason, created_at, shipping_cost, discount_amount, sales_channel,
                          platform_commission_fee_percent, platform_commission_fee, platform_withholding_tax, platform_order_processing_fee,
                          platform_dynamic_commission_fee_percent, platform_dynamic_commission_fee,
                          shipping_borne_by_store, customer_name_snapshot, marketplace_order_no)
SELECT md5('seed-pelanggan:t:' || t.no)::uuid, 'seed-pelanggan:' || lpad(t.no::text, 5, '0'),
       CASE WHEN t.kanal = 'toko' THEN 'walk_in' ELSE 'pre_order' END,
       CASE WHEN t.n IS NULL THEN NULL ELSE md5('seed-pelanggan:c:' || t.n)::uuid END,
       (SELECT owner_id FROM h),
       CASE WHEN t.kanal = 'toko' THEN (ARRAY['cash','qris','transfer'])[t.no % 3 + 1] ELSE 'ewallet' END,
       t.subtotal,
       CASE WHEN t.kanal = 'toko' THEN t.bersih
            ELSE t.bersih + CASE WHEN t.ongkir_toko THEN 0 ELSE t.ongkir END
                 - round(t.komisi_persen * t.bersih) - round(t.dinamis_persen * t.bersih) - t.proses - t.pph END,
       CASE WHEN t.kanal = 'toko' THEN t.bersih
            ELSE t.bersih + CASE WHEN t.ongkir_toko THEN 0 ELSE t.ongkir END
                 - round(t.komisi_persen * t.bersih) - round(t.dinamis_persen * t.bersih) - t.proses - t.pph END,
       0,
       t.status,
       CASE WHEN t.status = 'voided' THEN t.ts + interval '1 hour' END,
       CASE WHEN t.status = 'voided' THEN (SELECT owner_id FROM h) END,
       CASE WHEN t.status = 'voided' THEN 'Data uji: salah input' END,
       t.ts, t.ongkir, t.diskon, t.kanal,
       t.komisi_persen, round(t.komisi_persen * t.bersih), t.pph, t.proses,
       t.dinamis_persen, round(t.dinamis_persen * t.bersih),
       t.ongkir_toko, t.nama_pelanggan,
       CASE WHEN t.kanal = 'toko' THEN NULL ELSE 'SEEDPEL-' || lpad(t.no::text, 5, '0') END
FROM tx3 t
ON CONFLICT DO NOTHING;

INSERT INTO transaction_items (id, transaction_id, product_id, product_name_snapshot, qty, unit_price, subtotal, created_at)
SELECT md5('seed-pelanggan:i:' || i.no || ':' || i.urut)::uuid, md5('seed-pelanggan:t:' || i.no)::uuid,
       i.product_id, i.nama, i.qty, i.harga, i.qty * i.harga, t.ts
FROM item i JOIN tx t ON t.no = i.no
ON CONFLICT DO NOTHING;

INSERT INTO product_batches (id, product_id, batch_number, quantity, remaining_qty, purchase_price, received_at, created_by)
SELECT md5('seed-pelanggan:batch:filet')::uuid, '33333333-3333-4333-8333-333333333314', 'SEED-PEL-FILET', 100000, 100000, 60000,
       now() - interval '400 days', (SELECT owner_id FROM h)
WHERE (SELECT baru FROM gate)
ON CONFLICT DO NOTHING;

INSERT INTO stock_adjustments (id, product_id, change_qty, reason, reference_type, reference_id, stock_before, stock_after, adjusted_by_user_id, created_at, batch_id)
SELECT md5('seed-pelanggan:sa:' || i.no || ':' || i.urut)::uuid, i.product_id, -i.qty, 'sale', 'transaction', md5('seed-pelanggan:t:' || i.no)::uuid,
       1000, 1000 - i.qty, (SELECT owner_id FROM h), t.ts,
       CASE WHEN i.product_id = '33333333-3333-4333-8333-333333333314' AND i.no % 2 = 0 THEN md5('seed-pelanggan:batch:filet')::uuid END
FROM item i JOIN tx t ON t.no = i.no
ON CONFLICT DO NOTHING;

INSERT INTO stock_adjustments (id, product_id, change_qty, reason, reference_type, reference_id, stock_before, stock_after, adjusted_by_user_id, created_at)
SELECT md5('seed-pelanggan:sv:' || i.no || ':' || i.urut)::uuid, i.product_id, i.qty, 'void_reversal', 'transaction', md5('seed-pelanggan:t:' || i.no)::uuid,
       1000 - i.qty, 1000, (SELECT owner_id FROM h), t.ts + interval '1 hour'
FROM item i JOIN tx t ON t.no = i.no
WHERE t.status = 'voided'
ON CONFLICT DO NOTHING;

-- Satu pesanan marketplace milik pelanggan duplikat (Dimas Pratama) agar gabung juga memindahkan external_orders.
INSERT INTO external_orders (id, platform_id, external_order_id, customer_id, status, sla_type, total_amount, payment_method, received_at, created_at, updated_at)
SELECT md5('seed-pelanggan:eo:1')::uuid, pl.id, 'SEED-PEL-EO-0001', md5('seed-pelanggan:c:410')::uuid, 'completed', 'reguler', 52000, 'ewallet',
       now() - interval '12 days', now() - interval '12 days', now() - interval '12 days'
FROM platforms pl
WHERE pl.platform_name = 'shopee' AND (SELECT baru FROM gate)
ON CONFLICT DO NOTHING;

COMMIT;

SELECT (SELECT count(*) FROM customers WHERE id IN (SELECT md5('seed-pelanggan:c:' || n)::uuid FROM generate_series(1, 500) n)) AS pelanggan_seed,
       (SELECT count(*) FROM transactions WHERE idempotency_key LIKE 'seed-pelanggan:%') AS transaksi_seed;
