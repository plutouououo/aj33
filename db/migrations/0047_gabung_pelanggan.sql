-- Jejak penggabungan pelanggan duplikat; sengaja tanpa FK ke customers karena kedua pihak bisa kelak digabung lagi atau dihapus sedangkan jejaknya harus tetap ada.
CREATE TABLE "customer_merges" (
    "id" UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    "kept_customer_id" UUID NOT NULL,
    "merged_customer_id" UUID NOT NULL,
    "merged_snapshot" JSONB NOT NULL,
    "moved_transactions" INTEGER NOT NULL,
    "moved_orders" INTEGER NOT NULL,
    "merged_by" UUID NOT NULL REFERENCES "users"("id"),
    "merged_at" TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX "customer_merges_kept_customer_id_idx" ON "customer_merges" ("kept_customer_id");

-- Nama+alamat pelanggan yang sudah digabung, agar label marketplace berikutnya dengan identitas lama jatuh ke pelanggan utama alih-alih melahirkan duplikat baru.
CREATE TABLE "customer_aliases" (
    "id" UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    "customer_id" UUID NOT NULL REFERENCES "customers"("id") ON DELETE CASCADE,
    "name" VARCHAR(150) NOT NULL,
    "address" TEXT NOT NULL,
    "created_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT "customer_aliases_name_address_key" UNIQUE ("name", "address")
);

CREATE INDEX "customer_aliases_customer_id_idx" ON "customer_aliases" ("customer_id");

-- Defense-in-depth inert seperti tabel lain (lihat 0002 dan docs/panduan-deploy.md §3).
ALTER TABLE "customer_merges" ENABLE ROW LEVEL SECURITY;
ALTER TABLE "customer_aliases" ENABLE ROW LEVEL SECURITY;
