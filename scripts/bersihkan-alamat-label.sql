-- Membuang telepon, kota, dan kode sortir pengirim dari alamat label Instant lama, dijalankan sesudah parser baru di-deploy.
-- Pratinjau: psql "$DATABASE_URL" -v hp=<telepon toko di label> -f scripts/bersihkan-alamat-label.sql
-- Menyimpan: tambahkan -v terapkan=1; nilai lama tersimpan di tabel cadangan_alamat_label.
-- Mengembalikan pesanan: UPDATE order_shipping_address a SET full_address = c.alamat_lama FROM cadangan_alamat_label c WHERE c.tabel = 'order_shipping_address' AND c.baris_id = a.id;
-- Mengembalikan pelanggan: UPDATE customers p SET address = c.alamat_lama FROM cadangan_alamat_label c WHERE c.tabel = 'customers' AND c.baris_id = p.id;

\set ON_ERROR_STOP on

BEGIN;

-- Parser lama menyisipkan telepon sesudah baris alamat ke-1, kota sesudah baris ke-2, dan kode sortir sesudah baris ke-4.
CREATE FUNCTION pg_temp.bersihkan(alamat text, hp text) RETURNS text LANGUAGE plpgsql IMMUTABLE AS $$
DECLARE
    kota CONSTANT text := 'KOTA YOGYAKARTA';
    depan text := split_part(alamat, ' ' || hp, 1);
    sisa text := ltrim(substr(alamat, strpos(alamat, ' ' || hp) + length(hp) + 1));
    pertama int := strpos(sisa, kota);
    kedua int := 0;
    buang int;
BEGIN
    IF pertama > 0 THEN
        kedua := strpos(substr(sisa, pertama + length(kota)), kota);
    END IF;
    -- Kota yang muncul sebelum sebaris penuh (16 huruf) adalah milik penerima, jadi yang sisipan kemunculan berikutnya.
    buang := CASE WHEN pertama BETWEEN 1 AND 16 AND kedua > 0 THEN pertama + length(kota) + kedua - 1 ELSE pertama END;
    IF buang > 0 THEN
        sisa := overlay(sisa PLACING '' FROM buang FOR length(kota));
    END IF;
    sisa := regexp_replace(sisa, '(^| )8005[34](?= |$)', '');
    RETURN btrim(regexp_replace(depan || ' ' || sisa, ' {2,}', ' ', 'g'));
END $$;

CREATE TABLE IF NOT EXISTS cadangan_alamat_label (
    tabel text NOT NULL,
    baris_id uuid NOT NULL,
    alamat_lama text NOT NULL,
    dibuat_pada timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tabel, baris_id)
);

INSERT INTO cadangan_alamat_label (tabel, baris_id, alamat_lama)
SELECT 'customers', id, address FROM customers WHERE source = 'marketplace' AND strpos(address, ' ' || :'hp') > 0
UNION ALL
SELECT 'order_shipping_address', id, full_address FROM order_shipping_address WHERE strpos(full_address, ' ' || :'hp') > 0
UNION ALL
SELECT 'customer_aliases', id, address FROM customer_aliases WHERE strpos(address, ' ' || :'hp') > 0
ON CONFLICT (tabel, baris_id) DO NOTHING;

\echo == baris diubah: customers, order_shipping_address, customer_aliases
UPDATE customers SET address = pg_temp.bersihkan(address, :'hp'), updated_at = now()
WHERE source = 'marketplace' AND strpos(address, ' ' || :'hp') > 0;

UPDATE order_shipping_address SET full_address = pg_temp.bersihkan(full_address, :'hp')
WHERE strpos(full_address, ' ' || :'hp') > 0;

UPDATE customer_aliases SET address = pg_temp.bersihkan(address, :'hp')
WHERE strpos(address, ' ' || :'hp') > 0;

\echo == contoh sebelum dan sesudah
SELECT c.alamat_lama AS sebelum, p.address AS sesudah
FROM cadangan_alamat_label c JOIN customers p ON p.id = c.baris_id
WHERE c.tabel = 'customers'
ORDER BY md5(c.baris_id::text)
LIMIT 5;

\echo == pelanggan bernama dan beralamat sama sesudah dibersihkan, gabungkan lewat halaman Pelanggan bila perlu
SELECT name, count(*) FROM customers WHERE source = 'marketplace' GROUP BY name, address HAVING count(*) > 1;

\if :{?terapkan}
    COMMIT;
    \echo DISIMPAN
\else
    ROLLBACK;
    \echo PRATINJAU SAJA, tidak ada yang disimpan
\endif
