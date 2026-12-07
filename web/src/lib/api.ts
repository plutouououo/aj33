/** Klien HTTP ke backend Rust, hanya saat render di server; token dari cookie httpOnly diteruskan sebagai Bearer sehingga tak tersentuh JavaScript browser. */

/** Alamat backend dibaca saat request (`process.env`), bukan saat build, karena `import.meta.env` dibakukan Vite ke alamat mesin build; `import.meta.env` tetap cadangan untuk `astro dev`. */
const BACKEND_URL =
  (typeof process !== 'undefined' ? process.env.BACKEND_URL : undefined) ??
  import.meta.env.BACKEND_URL ??
  'http://localhost:3000';

/** Nama cookie sesi. Dipakai bersama `session.ts` dan middleware. */
export const COOKIE_SESI = 'aj33_sesi';

export interface ApiError {
  code: string;
  message: string;
}

/** Error backend dibawa apa adanya agar halaman menampilkan pesan yang sudah ditulis untuk pengguna, bukan pesan generik. */
export class ApiRequestError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
  ) {
    super();
  }

  static async dariResponse(res: Response): Promise<ApiRequestError> {
    let code = 'INTERNAL_ERROR';
    let message = 'Terjadi kesalahan pada server.';

    try {
      const body = (await res.json()) as { error?: ApiError };
      if (body.error) {
        code = body.error.code;
        message = body.error.message;
      }
    } catch {
      // Response bukan JSON (mis. backend mati, proxy menyisipkan HTML); pesan bawaan di atas sudah tepat.
    }

    const err = new ApiRequestError(res.status, code);
    err.message = message;
    return err;
  }
}

interface ApiOptions {
  token?: string;
  method?: 'GET' | 'POST' | 'PATCH' | 'DELETE';
  body?: unknown;
  headers?: Record<string, string>;
}

/** Byte mentah (unggahan impor) dikirim apa adanya tanpa `JSON.stringify` dan tanpa `Content-Type` otomatis; pemanggil menyetelnya lewat `headers`. */
function isBodyMentah(body: unknown): body is BodyInit {
  return (
    body instanceof ArrayBuffer || body instanceof Uint8Array || body instanceof Blob
  );
}

export async function api<T>(path: string, options: ApiOptions = {}): Promise<T> {
  const { token, method = 'GET', body, headers = {} } = options;
  const mentah = isBodyMentah(body);

  const res = await fetch(`${BACKEND_URL}/api${path}`, {
    method,
    headers: {
      ...(body !== undefined && !mentah ? { 'Content-Type': 'application/json' } : {}),
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
      ...headers,
    },
    body: body === undefined ? undefined : mentah ? body : JSON.stringify(body),
  });

  if (!res.ok) {
    throw await ApiRequestError.dariResponse(res);
  }

  if (res.status === 204) {
    return undefined as T;
  }

  return (await res.json()) as T;
}

// --- Bentuk data dari backend ---

export type Role = 'owner' | 'kasir' | 'pengepak' | 'supervisor';

export interface User {
  id: string;
  name: string;
  email_or_username: string;
  role: Role;
  phone: string | null;
  is_active: boolean;
  /** Password dipasang orang lain dan belum diganti pemiliknya; selama true middleware menahan pengguna di `/pengaturan/akun` (lihat `bolehAkses`). */
  must_change_password: boolean;
}

export interface Product {
  id: string;
  category_id: string | null;
  category_name: string | null;
  /** Nama identifikasi internal: yang dicari pegawai dan dibaca pengepak. */
  name: string;
  /** Judul untuk marketplace. `null` berarti belum diisi. */
  seo_name: string | null;
  /** SKU dirakit otomatis sekali saat produk dibuat lalu dibeku (`Jenis+Grade - Merek - Ukuran`); varian menambah sumbunya di belakang SKU induk sehingga satu produk berbagi satu awalan. SKU induk Shopee diisi manual dan harus sama persis dengan SKU Induk di listing Shopee. */
  sku: string | null;
  brand_name: string | null;
  product_type: string | null;
  /** Mutu / kelas ukuran, mis. "SP 08", "Super Besar". */
  variant_grade: string | null;
  /** Isi satu pack dalam kg (boleh pecahan, mis. 0,9). `null` berarti kasir selalu memakai harga ecer. Satu SKU berarti satu pack. */
  variant_size: number | null;
  /** Terisi berarti produk ini varian dari produk lain. */
  parent_id: string | null;
  /** Induk yang punya varian tidak dijual langsung — variannya yang dijual. */
  variant_count: number;
  /** Harga ecer per pack: yang dipakai kasir bila jumlah pack tak melebihi batas grosir, sekaligus rujukan saat harga kanal kosong. */
  price: number;
  /** Harga grosir per pack kanal toko (walk in). `null` berarti belum diatur -- kasir tetap memakai harga ecer. */
  price_wholesale: number | null;
  /** `null` berarti belum diatur -- bukan gratis; kasir memakai harga ecer toko. */
  price_shopee: number | null;
  /** Mencakup Tokopedia; satu kanal dengan TikTok Shop. */
  price_tiktok: number | null;
  /** Grosir per kanal marketplace; `null` berarti kasir memakai harga ecer kanal itu, bukan grosir toko. */
  price_shopee_wholesale: number | null;
  price_tiktok_wholesale: number | null;
  /** Batas grosir produk ini (jumlah pack) per kanal: walk in, Shopee, Tokopedia; `null` berarti kanal itu memakai batas bawaan di pengaturan. */
  wholesale_threshold_qty: number | null;
  wholesale_threshold_qty_shopee: number | null;
  wholesale_threshold_qty_tiktok: number | null;
  cost_price: number | null;
  stock_qty: number;
  low_stock_threshold: number;
  image_url: string | null;
  /** Kedaluwarsa terdekat dari seluruh batch produk ini. */
  nearest_expiry: string | null;
  is_active: boolean;
  created_at: string;
  updated_at: string;
}

/** Satu kiriman masuk: `quantity` isi saat datang (tetap), `remaining_qty` sisa belum keluar adalah stok sungguhan (sejak migrasi 0011 = `Product.stock_qty`). */
export interface ProductBatch {
  id: string;
  product_id: string;
  batch_number: string | null;
  /** Harga beli per batch, dipakai untuk menghitung laba. */
  purchase_price: number | null;
  /** Isi kiriman saat datang. Tidak pernah berubah. */
  quantity: number;
  /** Sisa yang belum keluar. Inilah yang dikurangi penjualan. */
  remaining_qty: number;
  expiry_date: string | null;
  /** Rak tempat kiriman ini ditaruh; milik batch, bukan produk, karena dua kiriman produk yang sama bisa di rak berbeda (migrasi 0016). */
  storage_location: string | null;
  received_at: string;
}

/** Bentuk `GET /products/{id}`: produk beserta varian dan batch-nya. */
export interface ProductDetail extends Product {
  variants: Product[];
  batches: ProductBatch[];
}

export interface PaginatedProducts {
  data: Product[];
  page: number;
  limit: number;
  total: number;
  /** Tak ada produk yang memuat semua kata kunci; `data` berisi yang paling mirip. */
  approximate: boolean;
}

export interface Category {
  id: string;
  name: string;
}

/** Pengaturan harga: batas grosir bawaan (baris dihargai grosir bila jumlah pack LEBIH dari angka ini) untuk produk yang tak mengatur batasnya sendiri, dan persen biaya Shopee dan Tokopedia bawaan. */
export interface PricingSettings {
  wholesale_threshold_qty: number;
  /** Pecahan (0,1725 = 17,25%), bukan persen. */
  shopee_commission_percent: number;
  shopee_service_percent: number;
  /** "Biaya komisi platform" Tokopedia/TikTok, dari omzet barang. */
  tiktok_commission_percent: number;
  /** "Komisi dinamis" Tokopedia/TikTok. */
  tiktok_dynamic_commission_percent: number;
  /** "Biaya layanan logistik" Tokopedia/TikTok dalam rupiah, tetap per transaksi. */
  tiktok_logistics_fee: number;
  /** Pecahan PPh final UMKM (tetap). */
  withholding_tax_percent: number;
  /** Rupiah per transaksi Shopee dan Tokopedia (tetap). */
  order_processing_fee: number;
}

/** Bagian atribut yang punya kode sendiri di kamus SKU. */
export type SkuKind = 'jenis' | 'grade' | 'merek' | 'ukuran';

/** Entri kamus kode SKU memetakan atribut ke kode pendek dan menang atas inisial bebas; entri baru tak mengubah SKU produk yang sudah ada (beku sejak dirakit). */
export interface SkuCode {
  id: string;
  kind: SkuKind;
  /** Nilai atribut apa adanya, mis. "SP 08". */
  source: string;
  code: string;
}

export interface TransactionItem {
  id: string;
  product_id: string;
  product_name_snapshot: string;
  qty: number;
  unit_price: number;
  subtotal: number;
}

/** Daftar harga saat menjual; Shopee/Tokopedia dicatat manual di kasir dengan harga kanalnya, dan `tiktok` mencakup Tokopedia (satu kanal sejak akuisisi TikTok). */
export type SalesChannel = 'toko' | 'shopee' | 'tiktok';

export interface Transaction {
  id: string;
  type: string;
  payment_method: string;
  sales_channel: SalesChannel;
  marketplace_order_no: string | null;
  subtotal: number;
  /** Diskon umum lama: selalu 0 untuk transaksi baru, hanya transaksi lama yang memuatnya. */
  discount_amount: number;
  /** Ongkir sebenarnya, tidak termasuk `subtotal`; menambah `total_amount` hanya bila pembeli yang menanggung. */
  shipping_cost: number;
  /** Diskon ongkir: toko menanggung ongkir (beban toko) dan pembeli tidak membayarnya. */
  shipping_borne_by_store: boolean;
  /** Untuk Shopee dan Tokopedia ini bukan yang dibayar pembeli melainkan uang yang cair ke toko setelah potongan platform; kanal toko tetap "yang dibayar pembeli". */
  total_amount: number;
  /** Nama field mengikuti `v2.payment.get_escrow_detail` Shopee (lihat `marketplace/shopee/client.rs` dan `pos::service`). */
  /** Persentase `commission_fee` Shopee atau "Biaya komisi platform" Tokopedia (pecahan, 0,1725 = 17,25%), nol di kanal toko. */
  platform_commission_fee_percent: number;
  platform_commission_fee: number;
  /** Persentase `service_fee` Shopee (program opsional seperti Gratis Ongkir Xtra/Star+), nol bila tak ikut dan di kanal lain. */
  platform_service_fee_percent: number;
  platform_service_fee: number;
  /** "Komisi dinamis" Tokopedia, nol di kanal lain. */
  platform_dynamic_commission_fee_percent: number;
  platform_dynamic_commission_fee: number;
  /** "Biaya layanan logistik" Tokopedia, nol di kanal lain. */
  platform_logistics_fee_percent: number;
  platform_logistics_fee: number;
  /** `withholding_tax`: PPh final UMKM 0,5% dari omzet setelah diskon, tetap. */
  platform_withholding_tax: number;
  /** `seller_order_processing_fee`: Rp1.250 tetap sekali per transaksi Shopee atau Tokopedia. */
  platform_order_processing_fee: number;
  amount_paid: number | null;
  change_amount: number | null;
  status: string;
  created_at: string;
  items: TransactionItem[];
}

/** Pelanggan toko; `name` boleh null (hasil impor marketplace kadang hanya username), angka belanja selalu ikut agar tak ada dua daftar yang menyimpang, `total_spent` tanpa ongkir. */
export interface Customer {
  id: string;
  name: string | null;
  phone: string | null;
  /** Alamat antar. `null` untuk pembeli yang datang ke toko. */
  address: string | null;
  /** Kabupaten/kota dan kecamatan, terisi otomatis dari label pengiriman Shopee. */
  city: string | null;
  district: string | null;
  /** `walk_in` untuk yang dibuat di kasir, `marketplace` untuk hasil impor. */
  source: string;
  created_at: string;
  purchase_count: number;
  total_spent: number;
  /** `null` kalau belum pernah belanja. */
  last_purchase_at: string | null;
}

export interface PaginatedCustomers {
  data: Customer[];
  page: number;
  limit: number;
  total: number;
}

export interface FavoriteProduct {
  /** `null` kalau produknya sudah dihapus. */
  product_id: string | null;
  name: string;
  qty: number;
  spent: number;
}

/** Satu baris riwayat belanja seorang pelanggan. */
export interface PurchaseRow {
  id: string;
  created_at: string;
  payment_method: string;
  item_count: number;
  revenue: number;
  shipping: number;
  total_amount: number;
}

/** Bentuk `GET /customers/{id}`: pelanggan beserta riwayat dan favoritnya. */
export interface CustomerDetail extends Customer {
  favorite_products: FavoriteProduct[];
  purchases: PurchaseRow[];
}

export interface StockAdjustment {
  id: string;
  product_id: string;
  change_qty: number;
  reason: string;
  reference_type: string | null;
  reference_id: string | null;
  stock_before: number;
  stock_after: number;
  /** Alasan pengurangan manual; kosong untuk perubahan lain dan koreksi lama. */
  manual_reason: AlasanKoreksi | null;
  created_at: string;
}

/** Alasan pengurangan stok manual; semua kecuali `salah_catat` adalah kerugian di laba rugi. */
export type AlasanKoreksi = 'rusak' | 'kedaluwarsa' | 'hilang' | 'salah_catat';

export interface KerugianStokSlice {
  reason: Exclude<AlasanKoreksi, 'salah_catat'>;
  qty: number;
  amount: number;
}

/** Bentuk `GET /reports/stock`. Owner saja. */
export interface StockReport {
  /** Potret persediaan sekarang, bukan angka periode. */
  stock_value: StockValue;
  purchases: {
    batch_count: number;
    qty: number;
    value: number;
    /** Selama bukan nol, `value` batas bawah. */
    batches_without_cost: number;
  };
  purchase_rows: {
    batch_id: string;
    product_id: string;
    name: string;
    sku: string | null;
    batch_number: string | null;
    received_at: string;
    quantity: number;
    remaining_qty: number;
    purchase_price: number | null;
    total: number | null;
  }[];
  losses: KerugianStokSlice[];
  loss_total: number;
  loss_without_cost: number;
  /** Semua pengurangan manual: kerugian, salah catat, dan koreksi tanpa alasan (`reason` null). */
  reduction_rows: {
    id: string;
    created_at: string;
    product_id: string;
    name: string;
    sku: string | null;
    qty: number;
    reason: AlasanKoreksi | null;
    value: number | null;
    adjusted_by: string | null;
  }[];
  reduction_total: number;
}

/** Bentuk `GET /reports/voids`, disaring menurut waktu pembatalan. Owner saja. */
export interface VoidReport {
  count: number;
  revenue: number;
  /** Transaksi selesai pada periode yang sama, pembanding persentase. */
  completed_count: number;
  per_user: { name: string | null; count: number; revenue: number }[];
  rows: {
    id: string;
    created_at: string;
    voided_at: string;
    sales_channel: SalesChannel;
    cashier: string | null;
    voided_by: string | null;
    void_reason: string | null;
    revenue: number;
    total_amount: number;
  }[];
}

export type TicketStatus = 'unassigned' | 'assigned' | 'packing' | 'packed' | 'handed_over';

export interface TicketItem {
  id: string;
  product_id: string;
  product_name_snapshot: string;
  qty: number;
  is_packed: boolean;
  /** Batch pilihan owner saat mengirim tiket; `null` berarti FEFO saat tiket selesai. */
  batch_id: string | null;
  batch_number: string | null;
  batch_expiry: string | null;
  /** Rak batch pilihan, atau tanpa pilihan rak tempat barang masih ada urut FEFO dipisah koma; selalu keadaan sekarang. */
  storage_location: string | null;
}

export interface Ticket {
  id: string;
  external_order_id: string;
  order_ref: string;
  /** Kode pengambilan dari label; `null` untuk pesanan tanpa label (lama atau TikTok). */
  pickup_code: string | null;
  platform_name: string;
  sla_type: string;
  sla_deadline: string | null;
  status: TicketStatus;
  assigned_to_user_id: string | null;
  assigned_to_name: string | null;
  assigned_at: string | null;
  completed_at: string | null;
  notes: string | null;
  items: TicketItem[];
}

// --- Pesanan marketplace ---

export interface OrderItem {
  id: string;
  product_id: string | null;
  item_name_snapshot: string;
  qty: number;
  model_sku: string | null;
  model_name: string | null;
  /** Nama produk di app; ditampilkan menggantikan nama listing marketplace. */
  product_name: string | null;
}

export interface Order {
  id: string;
  platform_name: string;
  external_order_id: string;
  pickup_code: string | null;
  status: string;
  sla_type: 'instant' | 'same_day' | 'reguler';
  sla_deadline: string | null;
  shipping_carrier: string | null;
  payment_method: string | null;
  is_cod: boolean;
  received_at: string;
  ticket_id: string | null;
  recipient_name: string | null;
  recipient_address: string | null;
  recipient_city: string | null;
  recipient_district: string | null;
  items: OrderItem[];
}

/** Jawaban `POST /orders/labels` per label. */
export interface HasilLabel {
  order_sn: string;
  status: 'dibuat' | 'sudah_ada' | 'gagal';
  order_id: string | null;
  message: string | null;
}

/** Token unggah label milik owner (`GET /auth/label-token`); teks tokennya sendiri hanya ada di jawaban `POST`. */
export interface TokenLabel {
  created_at: string;
  last_used_at: string | null;
}

/** Pengguna aktif dari `GET /users`, untuk memilih pengepak. */
export interface Pengguna {
  id: string;
  name: string;
  role: Role;
}

export interface LanggananPush {
  endpoint: string;
  p256dh: string;
  auth: string;
}

// --- Dasbor dan laporan ---

/** Satu baris penjualan: `revenue` = omzet barang setelah diskon tanpa `shipping`, sedangkan `total_amount` yang dibayar pembeli; memakai `total_amount` sebagai omzet membuat margin salah. */
export interface SaleRow {
  id: string;
  created_at: string;
  /** `null` untuk pembeli yang namanya tidak dicatat kasir. */
  customer_name: string | null;
  type: string;
  payment_method: string;
  item_count: number;
  revenue: number;
  shipping: number;
  total_amount: number;
  /** `null` untuk penjualan kasir dan pesanan marketplace tanpa kode pengambilan. */
  pickup_code: string | null;
}

export interface LowStockProduct {
  id: string;
  name: string;
  sku: string | null;
  stock_qty: number;
  low_stock_threshold: number;
}

export interface Dashboard {
  today_revenue: number;
  month_revenue: number;
  /** Omzet kemarin, untuk pil naik/turun di kartu "Omzet Hari Ini". */
  yesterday_revenue: number;
  /** Omzet bulan lalu, untuk pil naik/turun di kartu "Omzet Bulan Ini". */
  last_month_revenue: number;
  today_transaction_count: number;
  product_count: number;
  customer_count: number;
  low_stock_count: number;
  /** Potret persediaan sekarang, bukan angka periode. */
  stock_value: StockValue;
  recent_sales: SaleRow[];
  low_stock_products: LowStockProduct[];
  /** Omzet dan order per hari, 30 hari sampai hari ini (titik terakhir belum lengkap). */
  trend: Tren;
}

/** Isi lonceng notifikasi owner (`GET /reports/peringatan`): keadaan data sekarang yang perlu dibereskan. */
export interface PeringatanToko {
  low_stock_count: number;
  out_of_stock_count: number;
  packs_without_size: number;
  batches_without_cost: number;
}

export interface SalesSummary {
  revenue: number;
  /** Ongkir yang ditagih ke pembeli; ongkir yang ditanggung toko ada di `shipping_subsidy`. */
  shipping: number;
  /** Ongkir ditanggung toko lewat diskon ongkir; sudah termasuk di `expenses`. */
  shipping_subsidy: number;
  /** Berat barang terjual dalam kg (pack × ukuran); penjualan produk tanpa ukuran tak ikut. */
  sold_kg: number;
  cogs: number;
  /** Beban toko, termasuk `shipping_subsidy`. */
  expenses: number;
  /** Jumlah biaya admin + PPh 0,5% + biaya proses Rp1.250 Shopee periode ini, dibaca dari yang tersimpan per transaksi (bukan tarif tetap); nol bila tak ada penjualan Shopee. */
  platform_fees: number;
  /** Barang rusak, kedaluwarsa, atau hilang periode ini dinilai harga beli. */
  stock_loss: number;
  /** `revenue - cogs - expenses - platform_fees - stock_loss`. */
  profit: number;
  transaction_count: number;
  /** Baris item yang harga pokoknya belum diisi; selama bukan nol, `cogs` dan `profit` hanyalah batas atas dan halaman mengatakannya. */
  items_without_cost: number;
}

/** Butir waktu tren: satu hari per jam, sampai dua bulan per hari, selebihnya per bulan. */
export type Butir = 'hour' | 'day' | 'month';

export interface TitikTren {
  /** Awal batang pada zona toko tanpa zona, `2026-11-14T08:00:00`. */
  start: string;
  revenue: number;
  cogs: number;
  platform_fees: number;
  /** Tabel beban plus ongkir ditanggung toko; butir jam hanya memuat ongkir karena beban dicatat per tanggal. */
  expenses: number;
  /** Kerugian stok menurut waktu pencatatannya. */
  stock_loss: number;
  /** `revenue - cogs - platform_fees - expenses - stock_loss`. */
  profit: number;
  transaction_count: number;
}

export interface Tren {
  granularity: Butir;
  points: TitikTren[];
}

/** Omzet dan laba satu kanal; tabel `expenses` tak ikut karena tak dicatat per kanal. */
export interface ChannelSummary {
  channel: SalesChannel;
  revenue: number;
  cogs: number;
  platform_fees: number;
  shipping_subsidy: number;
  /** `revenue - cogs - platform_fees - shipping_subsidy`. */
  profit: number;
  transaction_count: number;
  /** Selama bukan nol, `cogs` dan `profit` kanal ini adalah batas atas. */
  items_without_cost: number;
}

export interface ExpenseSlice {
  category: string;
  amount: number;
}

export interface TopProduct {
  /** `null` kalau produknya sudah dihapus. */
  product_id: string | null;
  name: string;
  sku: string | null;
  qty: number;
  /** `null` bila produknya tak punya ukuran atau sudah dihapus. */
  sold_kg: number | null;
  /** Harga barang sebelum diskon transaksi. */
  revenue: number;
  cogs: number;
  /** `revenue - cogs`, laba kotor sebelum potongan marketplace. */
  profit: number;
  /** Selama bukan nol, `cogs` terlalu kecil dan `profit` batas atas. */
  items_without_cost: number;
}

/** Bentuk `GET /reports/products`. Owner saja. */
export interface ProductReport {
  data: TopProduct[];
  page: number;
  limit: number;
  total: number;
}

/** Uang diterima satu kanal dan metode bayar dalam satu butir waktu. */
export interface BarisUangMasuk {
  /** Awal butir pada zona toko tanpa zona. */
  start: string;
  channel: SalesChannel;
  /** Bermakna hanya untuk kanal toko. */
  payment_method: string;
  transaction_count: number;
  revenue: number;
  /** Ongkir yang ditagih ke pembeli. */
  shipping: number;
  /** Tagihan pembeli di toko, uang cair di marketplace. */
  received: number;
}

/** Bentuk `GET /reports/cash-in`. Owner saja. */
export interface UangMasuk {
  /** `day` atau `month`. */
  granularity: Butir;
  rows: BarisUangMasuk[];
}

export interface StockValue {
  /** Σ sisa stok × harga beli batch (cadangan: harga modal produk). */
  value: number;
  /** Batch bersisa tanpa harga beli; selama bukan nol, `value` adalah batas bawah. */
  batches_without_cost: number;
  /** Total berat stok dalam kg (sisa pack × ukuran); pack tanpa ukuran tak ikut, jadi batas bawah selama `packs_without_size` bukan nol. */
  total_kg: number;
  /** Pack bersisa yang produknya belum punya ukuran. */
  packs_without_size: number;
}

/** Jawaban `/reports/sales-list`: satu halaman daftar penjualan dan jumlah seluruh yang cocok dengan saringan dan kata cari. */
export interface SalesList {
  data: SaleRow[];
  total: number;
}

export interface SalesReport {
  summary: SalesSummary;
  /** Angka periode setara sebelumnya untuk kartu trend; `null` bila saringan "Seluruh Waktu" karena tak punya pembanding. */
  previous_summary: SalesSummary | null;
  /** Mengikuti seluruh saringan; butirnya dipilih backend dari panjang periode. */
  trend: Tren;
  /** Selalu tiga kanal berurutan: toko, Shopee, Tokopedia. */
  channels: ChannelSummary[];
  expense_breakdown: ExpenseSlice[];
  top_products: TopProduct[];
  /** Seluruh produk terlaris pada periodenya, bukan hanya halaman ini. */
  top_products_total: number;
  sales: SaleRow[];
  sales_limit: number;
}

/** Laba rugi bertingkat satu periode, bentuk `LabaRugi` di `reports/repo.rs`; `net_profit` sama dengan `SalesSummary.profit` periode yang sama. */
export interface LabaRugi {
  gross_sales: number;
  discounts: number;
  net_sales: number;
  cogs: number;
  gross_profit: number;
  commission_fee: number;
  dynamic_commission_fee: number;
  service_fee: number;
  logistics_fee: number;
  order_processing_fee: number;
  shipping_subsidy: number;
  /** Jumlah enam potongan penjualan di atas. */
  selling_costs: number;
  /** Tabel beban per kategori, tanpa ongkir ditanggung toko. */
  operating_expenses: ExpenseSlice[];
  operating_expenses_total: number;
  /** Barang terbuang per alasan, dinilai harga beli. */
  stock_losses: KerugianStokSlice[];
  stock_loss_total: number;
  /** Selama bukan nol, kerugian stok batas bawah. */
  stock_loss_without_cost: number;
  profit_before_tax: number;
  /** PPh final UMKM yang tercatat per transaksi. */
  withholding_tax: number;
  net_profit: number;
  transaction_count: number;
  /** Selama bukan nol, harga pokok terlalu kecil dan semua laba batas atas. */
  items_without_cost: number;
}

/** Bentuk `GET /reports/profit-loss`. Owner saja. */
export interface ProfitLossReport {
  current: LabaRugi;
  /** `null` bila tak ada pembanding ("Seluruh Waktu" atau tanggal setengah terbuka). */
  previous: LabaRugi | null;
  /** Rentang pembanding `YYYY-MM-DD`, keduanya terisi bila `previous` ada. */
  previous_from: string | null;
  previous_to: string | null;
}

export interface Expense {
  id: string;
  /** `YYYY-MM-DD`. */
  expense_date: string;
  /** Baris lama boleh kosong; laporan menyebutnya "Lainnya". */
  category: string | null;
  amount: number;
  description: string | null;
  created_at: string;
}

/** Bentuk `GET /expenses`. Owner saja. */
export interface ExpenseList {
  data: Expense[];
  page: number;
  limit: number;
  total: number;
  /** Jumlah rupiah seluruh baris yang cocok, bukan hanya halaman ini. */
  total_amount: number;
  /** Pilihan kategori yang diterima backend, dalam urutan tampil. */
  categories: string[];
}

/** Satu baris item pada detail transaksi. */
export interface TransactionDetailItem {
  id: string;
  /** `null` kalau produknya sudah dihapus. */
  product_id: string | null;
  /** Nama saat terjual, bukan nama sekarang. */
  name: string;
  /** SKU produk saat ini. `null` kalau produknya sudah dihapus. */
  sku: string | null;
  qty: number;
  unit_price: number;
  subtotal: number;
}

/** Bentuk `GET /reports/sales/{id}`. Owner saja. */
export interface TransactionDetail {
  id: string;
  created_at: string;
  status: string;
  voided_at: string | null;
  void_reason: string | null;
  type: string;
  sales_channel: SalesChannel;
  payment_method: string;
  customer_name: string | null;
  customer_phone: string | null;
  customer_email: string | null;
  cashier_name: string;
  subtotal: number;
  discount_amount: number;
  shipping_cost: number;
  shipping_borne_by_store: boolean;
  total_amount: number;
  amount_paid: number | null;
  change_amount: number | null;
  platform_commission_fee_percent: number;
  platform_commission_fee: number;
  platform_service_fee_percent: number;
  platform_service_fee: number;
  platform_dynamic_commission_fee_percent: number;
  platform_dynamic_commission_fee: number;
  platform_logistics_fee_percent: number;
  platform_logistics_fee: number;
  platform_withholding_tax: number;
  platform_order_processing_fee: number;
  /** Batas atas kalau `items_without_cost > 0`. */
  cogs: number;
  items_without_cost: number;
  /** `subtotal - discount_amount - cogs` dikurangi seluruh potongan platform dan ongkir yang ditanggung toko; beban toko lain tak ikut karena milik periode, bukan transaksi. */
  net_profit: number;
  items: TransactionDetailItem[];
}

// --- Impor produk massal ---

export type ImportStatus =
  | 'draft'
  | 'pending_review'
  | 'approved'
  | 'committing'
  | 'committed'
  | 'cancelled';

export type ImportRowAction = 'create' | 'update' | 'skip';
export type ImportCommitState = 'pending' | 'ok' | 'failed';

export interface ImportIssue {
  level: 'error' | 'warn';
  field: string;
  msg: string;
}

export interface ImportBatch {
  id: string;
  file_name: string;
  status: ImportStatus;
  total_rows: number;
  publish_on_commit: boolean;
  uploaded_at: string;
  submitted_at: string | null;
  reviewed_at: string | null;
  review_note: string | null;
  committed_at: string | null;
  ok_count: number;
  fail_count: number;
}

/** Bentuk `GET /imports/{id}`: batch beserta ringkasan barisnya. */
export interface ImportBatchDetail extends ImportBatch {
  create_count: number;
  update_count: number;
  skip_count: number;
  error_count: number;
  warn_count: number;
}

export interface PaginatedImportBatches {
  data: ImportBatch[];
  page: number;
  limit: number;
  total: number;
}

export interface ImportRow {
  id: string;
  row_no: number;
  name: string | null;
  sku: string | null;
  category_text: string | null;
  brand_text: string | null;
  product_type: string | null;
  variant_grade: string | null;
  variant_size: string | null;
  category_id: string | null;
  lowest_price: number | null;
  /** Harga grosir dan harga kanal dari berkas; `null` = kolom kosong (produk lama tak diubah). */
  price_wholesale: number | null;
  price_shopee: number | null;
  price_shopee_wholesale: number | null;
  price_tiktok: number | null;
  price_tiktok_wholesale: number | null;
  /** Teks batas grosir per kanal apa adanya dari berkas (mis. "20"). */
  wholesale_threshold: string | null;
  wholesale_threshold_shopee: string | null;
  wholesale_threshold_tiktok: string | null;
  cost: number | null;
  margin_pct: number | null;
  stock: number | null;
  published: boolean | null;
  action: ImportRowAction;
  match_product_id: string | null;
  issues: ImportIssue[];
  commit_state: ImportCommitState;
  commit_product_id: string | null;
  commit_error: string | null;
}

export interface PaginatedImportRows {
  data: ImportRow[];
  page: number;
  limit: number;
  total: number;
}

// --- Edit massal produk (xlsx) ---

export type EditMassalKelompok = 'utama' | 'stok';
export type EditMassalStatusBaris = 'baru' | 'edit' | 'tetap' | 'error';

export interface EditMassalPerubahan {
  kolom: string;
  lama: string;
  baru: string;
}

export interface EditMassalBaris {
  /** Nomor baris di spreadsheet (header = 1). */
  no: number;
  label: string;
  status: EditMassalStatusBaris;
  perubahan: EditMassalPerubahan[];
  galat: string[];
}

export interface EditMassalHasilBaris {
  no: number;
  ok: boolean;
  pesan: string | null;
}

export interface EditMassalDetail {
  id: string;
  kelompok: EditMassalKelompok;
  file_name: string;
  status: 'pratinjau' | 'diterapkan';
  created_at: string;
  applied_at: string | null;
  ringkasan: Record<EditMassalStatusBaris, number>;
  baris: EditMassalBaris[];
  hasil: EditMassalHasilBaris[] | null;
}

/** Unduhan biner (xlsx): `Response` dikembalikan apa adanya agar halaman penerus meneruskan byte dan header-nya; galat backend dilempar seperti `api`. */
export async function apiBerkas(path: string, token: string): Promise<Response> {
  const res = await fetch(`${BACKEND_URL}/api${path}`, {
    headers: { Authorization: `Bearer ${token}` },
  });
  if (!res.ok) {
    throw await ApiRequestError.dariResponse(res);
  }
  return res;
}
