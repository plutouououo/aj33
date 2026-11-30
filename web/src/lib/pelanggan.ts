/** Tipe respons dan pembantu halaman Pelanggan (Daftar, Analitik, Segmen, Gabung); tipe harus sama persis dengan JSON backend. */
import type { Customer } from './api';
import { kueriPeriodeApi, kueriPeriodeHalaman, type Saringan } from './laporan';

export interface RingkasanPelanggan {
  customer_total: number;
  active_customers: number;
  new_customers: number;
  repeat_customers: number;
  transaction_count: number;
  identified_transaction_count: number;
  revenue: number;
  identified_revenue: number;
}

export interface NilaiSeumur {
  customer_count: number;
  revenue: number;
  gross_profit: number;
  items_without_cost: number;
}

export interface KanalPelanggan extends Omit<RingkasanPelanggan, 'customer_total'> {
  channel: string;
}

export interface SelWaktu {
  weekday: number;
  hour: number;
  transaction_count: number;
  revenue: number;
}

export interface BarisWilayah {
  name: string | null;
  customer_count: number;
  transaction_count: number;
  revenue: number;
}

export interface ProdukFavoritPelanggan {
  product_id: string | null;
  name: string;
  customer_count: number;
  qty: number;
  revenue: number;
}

export interface TrenAkuisisi {
  granularity: 'hour' | 'day' | 'month';
  points: { start: string; new_customers: number; returning_customers: number }[];
}

export interface Kohort {
  month: string;
  size: number;
  retained: number[];
}

export interface JarakBeli {
  median_days: number | null;
  sample: number;
  buckets: { min_days: number; max_days: number | null; count: number }[];
}

export interface AnalitikPelanggan {
  from: string;
  to: string;
  previous_from: string | null;
  previous_to: string | null;
  summary: RingkasanPelanggan;
  previous_summary: RingkasanPelanggan | null;
  lifetime: NilaiSeumur;
  channels: KanalPelanggan[];
  time_cells: SelWaktu[];
  region_level: 'city' | 'district';
  regions: BarisWilayah[];
  region_count: number;
  favorite_products: ProdukFavoritPelanggan[];
  acquisition: TrenAkuisisi;
  gaps: JarakBeli;
  cohorts: Kohort[];
}

export type KodeSegmen = 'juara' | 'setia' | 'baru' | 'sesekali' | 'berisiko' | 'sekali_beli' | 'pasif' | 'belum_belanja';

export interface AmbangSegmen {
  window_days: number;
  champion_recency_days: number;
  champion_min_days: number;
  new_age_days: number;
  loyal_recency_days: number;
  loyal_min_days: number;
  at_risk_recency_days: number;
}

export interface BarisSegmen {
  id: string;
  name: string | null;
  phone: string | null;
  city: string | null;
  district: string | null;
  source: string;
  first_purchase: string | null;
  last_purchase: string | null;
  purchase_days_window: number;
  purchase_days_total: number;
  revenue_window: number;
  revenue_total: number;
  segment: KodeSegmen;
  days_since_last: number | null;
}

export interface SegmenPelanggan {
  as_of: string;
  thresholds: AmbangSegmen;
  counts: { segment: KodeSegmen; customer_count: number; revenue_window: number }[];
  data: BarisSegmen[];
  page: number;
  limit: number;
  total: number;
}

export interface HasilIsianGabung {
  name: string | null;
  phone: string | null;
  email: string | null;
  address: string | null;
  city: string | null;
  district: string | null;
  external_username: string | null;
  external_customer_ref: string | null;
  source: string;
  created_at: string;
}

export interface PratinjauGabung {
  kept: Customer;
  duplicate: Customer;
  result: HasilIsianGabung;
  warnings: string[];
  moves: { transactions: number; voided_transactions: number; orders: number; aliases: number };
  after: { purchase_count: number; total_spent: number };
}

export interface HasilGabung {
  customer: Customer;
  moved_transactions: number;
  moved_orders: number;
}

export type AlasanKandidat = 'telepon_sama' | 'nama_sama' | 'nama_mirip' | 'alamat_sama';

export interface KandidatDuplikat extends Customer {
  reasons: AlasanKandidat[];
}

export interface DaftarKandidat {
  data: KandidatDuplikat[];
}

export const KANAL_PELANGGAN: readonly { nilai: string; label: string }[] = [
  { nilai: 'toko', label: 'Offline (Toko)' },
  { nilai: 'shopee', label: 'Shopee' },
  { nilai: 'tiktok', label: 'Tokopedia' },
];

/** Kanal dari `?kanal=`; nilai asing dibuang agar backend tak menerima tebakan dari URL ketikan tangan. */
export function bacaKanal(url: URL): string {
  const nilai = url.searchParams.get('kanal') ?? '';
  return KANAL_PELANGGAN.some((k) => k.nilai === nilai) ? nilai : '';
}

/** Kota dari `?kota=`, dipangkas dan dibatasi 100 karakter seperti batas backend. */
export function bacaKota(url: URL): string {
  return (url.searchParams.get('kota') ?? '').trim().slice(0, 100);
}

/** Query backend untuk tab Analitik: periode + kanal + kota, tanpa `?`. */
export function kueriApiAnalitik(s: Saringan, kanal: string, kota: string): string {
  const q = kueriPeriodeApi(s);
  if (kanal) q.set('channel', kanal);
  if (kota) q.set('city', kota);
  return q.toString();
}

/** Query tautan antar-tab Pelanggan yang membawa periode dan kanal aktif, tanpa `?`. */
export function kueriTabPelanggan(s: Saringan, kanal: string): string {
  const q = kueriPeriodeHalaman(s);
  if (kanal) q.set('kanal', kanal);
  return q.toString();
}

export const SEGMEN: readonly {
  nilai: KodeSegmen;
  label: string;
  saran: string;
  lencana: string;
  aturan: (a: AmbangSegmen) => string;
}[] = [
  {
    nilai: 'juara',
    label: 'Juara',
    saran: 'Utamakan stoknya, tawarkan harga grosir.',
    lencana: 'lencana-selesai',
    aturan: (a) => `Belanja terakhir ≤ ${a.champion_recency_days} hari lalu dan ≥ ${a.champion_min_days} hari belanja dalam ${a.window_days} hari`,
  },
  {
    nilai: 'setia',
    label: 'Setia',
    saran: 'Pertahankan layanan dan ketersediaan barangnya.',
    lencana: 'lencana-selesai',
    aturan: (a) => `Belanja terakhir ≤ ${a.loyal_recency_days} hari lalu dan ≥ ${a.loyal_min_days} hari belanja dalam ${a.window_days} hari`,
  },
  {
    nilai: 'baru',
    label: 'Baru',
    saran: 'Sapa dan pastikan belanja kedua.',
    lencana: 'lencana-berjalan',
    aturan: (a) => `Belanja pertama ≤ ${a.new_age_days} hari lalu`,
  },
  {
    nilai: 'sesekali',
    label: 'Sesekali',
    saran: 'Kabari saat stok baru datang.',
    lencana: 'lencana-nonaktif',
    aturan: (a) => `Belanja ≤ ${a.loyal_recency_days} hari lalu, baru sekali dalam ${a.window_days} hari`,
  },
  {
    nilai: 'berisiko',
    label: 'Berisiko',
    saran: 'Hubungi dan tanyakan kenapa belum kembali.',
    lencana: 'lencana-perlu-tindakan',
    aturan: (a) => `Belanja terakhir ≤ ${a.at_risk_recency_days} hari lalu, sudah pernah belanja ≥ 2 hari, dan tak masuk segmen di atas`,
  },
  {
    nilai: 'sekali_beli',
    label: 'Sekali Beli',
    saran: 'Tawarkan alasan untuk pembelian kedua.',
    lencana: 'lencana-perlu-tindakan',
    aturan: (a) => `Baru sekali belanja, ${a.loyal_recency_days + 1}–${a.at_risk_recency_days} hari lalu`,
  },
  {
    nilai: 'pasif',
    label: 'Pasif',
    saran: 'Coba ajak kembali, atau relakan.',
    lencana: 'lencana-nonaktif',
    aturan: (a) => `Belanja terakhir lebih dari ${a.at_risk_recency_days} hari lalu`,
  },
  {
    nilai: 'belum_belanja',
    label: 'Belum Belanja',
    saran: 'Baru data kontak; ajak belanja pertama.',
    lencana: 'lencana-nonaktif',
    aturan: () => 'Belum pernah belanja',
  },
];

export function labelSegmen(kode: string): string {
  return SEGMEN.find((s) => s.nilai === kode)?.label ?? kode;
}

export const ASAL: readonly { nilai: string; label: string }[] = [
  { nilai: 'walk_in', label: 'Toko' },
  { nilai: 'marketplace', label: 'Marketplace' },
];

export function labelAsal(nilai: string): string {
  return ASAL.find((a) => a.nilai === nilai)?.label ?? nilai;
}

export const URUT_SEGMEN: readonly { nilai: string; label: string }[] = [
  { nilai: 'nilai', label: 'Omzet 90 Hari Terbesar' },
  { nilai: 'terakhir', label: 'Belanja Terakhir' },
  { nilai: 'lama', label: 'Paling Lama Tak Belanja' },
  { nilai: 'nama', label: 'Nama' },
];

/** Indeks = `weekday - 1` (1 = Senin). */
export const HARI: readonly string[] = ['Sen', 'Sel', 'Rab', 'Kam', 'Jum', 'Sab', 'Min'];

export const ALASAN_KANDIDAT: Record<AlasanKandidat, string> = {
  telepon_sama: 'Telepon sama',
  nama_sama: 'Nama sama',
  nama_mirip: 'Nama mirip',
  alamat_sama: 'Alamat sama',
};

/** Persentase format id-ID (`12,3%`); `—` bila penyebut nol atau negatif. */
export function persen(pembilang: number, penyebut: number, desimal = 1): string {
  if (!(penyebut > 0)) return '—';
  const angka = new Intl.NumberFormat('id-ID', { minimumFractionDigits: desimal, maximumFractionDigits: desimal }).format(
    (pembilang / penyebut) * 100,
  );
  return `${angka}%`;
}
