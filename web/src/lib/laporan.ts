/** Saringan laporan penjualan, dibaca sama persis oleh halaman laporan dan ekspor agar "Ekspor" tak mengunduh periode berbeda dari yang terlihat. */

import { hariIni } from './format';

/** Periode yang dikenal backend apa adanya, sekaligus satu-satunya pilihan Produk Terlaris karena `top_period` hanya menerima ini. */
export const PERIODE = [
  { nilai: 'today', label: 'Hari Ini' },
  { nilai: 'week', label: 'Minggu Ini' },
  { nilai: 'month', label: 'Bulan Ini' },
  { nilai: 'year', label: 'Tahun Ini' },
  { nilai: 'all', label: 'Seluruh Waktu' },
] as const;

/** Periode yang tak dikenal backend, dikirim sebagai `from`/`to` hasil `rentangPeriode`. */
const PERIODE_WEB = [
  { nilai: 'yesterday', label: 'Kemarin' },
  { nilai: 'last_7_days', label: '7 Hari Terakhir' },
  { nilai: 'last_month', label: 'Bulan Lalu' },
] as const;

const SEMUA_PERIODE = [...PERIODE, ...PERIODE_WEB];

export const PIL_PERIODE = ['today', 'yesterday', 'last_7_days', 'month', 'last_month', 'year', 'all'].map(
  (nilai) => SEMUA_PERIODE.find((p) => p.nilai === nilai)!,
);

export const METODE = [
  { nilai: 'cash', label: 'Tunai' },
  { nilai: 'transfer', label: 'Transfer' },
  { nilai: 'qris', label: 'QRIS' },
  { nilai: 'ewallet', label: 'E-Wallet' },
] as const;

export const JENIS = [
  { nilai: 'walk_in', label: 'Pembeli Langsung' },
  { nilai: 'pre_order', label: 'Pre-order' },
] as const;

/** Nilai `periode` bila rentang tanggal dipilih sendiri lewat `dari`/`sampai`. */
export const PERIODE_TANGGAL = 'custom';

export interface Saringan {
  /** Salah satu `PERIODE`, atau `PERIODE_TANGGAL` bila `dari`/`sampai` terisi. */
  periode: string;
  /** `YYYY-MM-DD` atau kosong; hanya terisi bila `periode` adalah `PERIODE_TANGGAL`, dan kosong berarti sisi itu tak dibatasi. */
  dari: string;
  sampai: string;
  /** String kosong berarti "semua". */
  metode: string;
  jenis: string;
  /** Periode kartu Produk Terlaris terpisah dari `periode`; string kosong berarti ikut `periode` (lihat `kueriApi`). */
  top_periode: string;
}

/** Nilai baku periode. Sama dengan baku di backend. */
const PERIODE_BAKU = 'month';

/** Nomor pesanan tampil = 8 karakter awal UUID transaksi huruf besar (bukan kolom DB); dipakai di tabel, CSV, dan detail agar ketiganya menunjuk nomor yang sama. */
export function nomorPesanan(id: string): string {
  return id.slice(0, 8).toUpperCase();
}

function sah(nilai: string | null, pilihan: readonly { nilai: string }[]): string {
  return nilai && pilihan.some((p) => p.nilai === nilai) ? nilai : '';
}

/** Tanggal `YYYY-MM-DD` yang benar-benar ada di kalender (bukan sekadar berbentuk), selain itu kosong. */
function tanggalSah(nilai: string | null): string {
  if (!nilai || !/^\d{4}-\d{2}-\d{2}$/.test(nilai)) return '';
  const d = new Date(`${nilai}T00:00:00Z`);
  return !Number.isNaN(d.getTime()) && d.toISOString().slice(0, 10) === nilai ? nilai : '';
}

/** Nilai saringan dari URL yang tak dikenal dibuang di sini agar backend tak menerima tebakan dari URL ketikan tangan. */
export function bacaSaringan(url: URL): Saringan {
  const p = url.searchParams;
  let dari = tanggalSah(p.get('dari'));
  let sampai = tanggalSah(p.get('sampai'));
  // Tanggal terbalik ditukar, bukan ditolak: pengguna jelas bermaksud rentang itu, dan backend menolak dari > sampai.
  if (dari && sampai && dari > sampai) [dari, sampai] = [sampai, dari];
  // Tanggal yang terisi menang atas pilihan periode, supaya form tanpa JavaScript tak diam-diam mengabaikannya.
  const tanggal = Boolean(dari || sampai);
  return {
    periode: tanggal ? PERIODE_TANGGAL : sah(p.get('periode'), SEMUA_PERIODE) || PERIODE_BAKU,
    dari,
    sampai,
    metode: sah(p.get('metode'), METODE),
    jenis: sah(p.get('jenis'), JENIS),
    top_periode: sah(p.get('top_periode'), PERIODE),
  };
}

/** Kata cari daftar penjualan dari `?cari=`, dipangkas dan dibatasi panjangnya; kosong berarti tanpa pencarian. */
export function bacaCari(url: URL): string {
  return (url.searchParams.get('cari') ?? '').trim().slice(0, 100);
}

/** Tautan Google Sheets laporan harian dari env `LAPORAN_SHEET_URL` saat request (lihat `api.ts`); selain `https://` dianggap tak dipasang agar tak menjadi tautan `javascript:`. */
export function tautanSheetHarian(): string | null {
  const nilai =
    (typeof process !== 'undefined' ? process.env.LAPORAN_SHEET_URL : undefined) ??
    import.meta.env.LAPORAN_SHEET_URL ??
    '';
  return /^https:\/\//i.test(nilai.trim()) ? nilai.trim() : null;
}

/** Jendela satu daftar: `batas` baris mulai dari `lewati`. */
export interface Jendela {
  batas: number;
  lewati: number;
}

/** Hanya rentang waktu saringan sebagai query backend (`period` atau `from`/`to`), untuk laporan yang tak mengenal metode bayar dan jenis pembeli seperti laba rugi dan beban. */
export function kueriPeriodeApi(s: Saringan): URLSearchParams {
  const q = new URLSearchParams();
  // Periode bawaan backend tetap dikirim sebagai `period` supaya pembandingnya (periode penuh sebelumnya) tidak berubah.
  const web = PERIODE_WEB.some((p) => p.nilai === s.periode) ? rentangPeriode(s.periode) : null;
  if (web) {
    q.set('from', web.dari);
    q.set('to', web.sampai);
  } else if (s.periode === PERIODE_TANGGAL) {
    if (s.dari) q.set('from', s.dari);
    if (s.sampai) q.set('to', s.sampai);
  } else {
    q.set('period', s.periode);
  }
  return q;
}

/** Saringan sebagai query untuk backend; tanpa `terlaris` backend memakai ukuran bakunya. */
export function kueriApi(s: Saringan, penjualan: Jendela, terlaris?: Jendela): string {
  const q = kueriPeriodeApi(s);
  q.set('sales_limit', String(penjualan.batas));
  q.set('sales_offset', String(penjualan.lewati));
  if (terlaris) {
    q.set('top_limit', String(terlaris.batas));
    q.set('top_offset', String(terlaris.lewati));
  }
  if (s.metode) q.set('payment_method', s.metode);
  if (s.jenis) q.set('type', s.jenis);
  // Kosong berarti "ikut periode utama", yang juga jawaban backend bila `top_period` tak dikirim.
  if (s.top_periode) q.set('top_period', s.top_periode);
  return q.toString();
}

/** Hanya rentang waktu saringan sebagai query tautan, dibawa tab laporan agar pindah tab tak mengganti periode. */
export function kueriPeriodeHalaman(s: Saringan): URLSearchParams {
  const q = new URLSearchParams();
  if (s.periode === PERIODE_TANGGAL) {
    if (s.dari) q.set('dari', s.dari);
    if (s.sampai) q.set('sampai', s.sampai);
  } else if (s.periode !== PERIODE_BAKU) {
    q.set('periode', s.periode);
  }
  return q;
}

/** Saringan sebagai query untuk tautan di dalam aplikasi. */
export function kueriHalaman(s: Saringan): string {
  const q = kueriPeriodeHalaman(s);
  if (s.metode) q.set('metode', s.metode);
  if (s.jenis) q.set('jenis', s.jenis);
  if (s.top_periode) q.set('top_periode', s.top_periode);
  return q.toString();
}

const BULAN = ['Jan', 'Feb', 'Mar', 'Apr', 'Mei', 'Jun', 'Jul', 'Agu', 'Sep', 'Okt', 'Nov', 'Des'];

/** Label satu butir tren dari awalnya (`2026-11-14T08:00:00`, zona toko): `08.00`, `14 Nov`, atau `Nov 26`; `lengkap` menambah tahun pada butir hari. */
export function labelButir(start: string, butir: 'hour' | 'day' | 'month', lengkap = false): string {
  const [tahun, bulan, hari] = start.slice(0, 10).split('-').map(Number);
  if (butir === 'hour') return `${start.slice(11, 13)}.00`;
  if (butir === 'month') return `${BULAN[bulan - 1]} ${lengkap ? tahun : String(tahun).slice(2)}`;
  return lengkap ? `${hari} ${BULAN[bulan - 1]} ${tahun}` : `${hari} ${BULAN[bulan - 1]}`;
}

/** Butir yang memuat saat ini (jam, hari, atau bulan berjalan) masih bertambah, jadi grafik mengarsirnya alih-alih menampilkannya sebagai penurunan. */
export function butirBerjalan(start: string, butir: 'hour' | 'day' | 'month'): boolean {
  // `sv-SE` memberi `2026-11-30 14:05:00`, sama bentuknya dengan `start` (zona toko tanpa zona).
  const sekarang = new Date().toLocaleString('sv-SE', { timeZone: 'Asia/Jakarta' }).replace(' ', 'T');
  const panjang = butir === 'hour' ? 13 : butir === 'day' ? 10 : 7;
  return start.slice(0, panjang) === sekarang.slice(0, panjang);
}

/** `2026-11-05` menjadi `5 Nov 2026`. */
function labelTanggal(nilai: string): string {
  const [tahun, bulan, hari] = nilai.split('-').map(Number);
  return `${hari} ${BULAN[bulan - 1]} ${tahun}`;
}

/** Nama rentang untuk judul kartu dan CSV: label periode, atau tanggal pilihan. */
export function labelPeriode(s: Saringan): string {
  if (s.periode !== PERIODE_TANGGAL) return SEMUA_PERIODE.find((p) => p.nilai === s.periode)?.label ?? s.periode;
  if (s.dari && s.sampai) return s.dari === s.sampai ? labelTanggal(s.dari) : `${labelTanggal(s.dari)} – ${labelTanggal(s.sampai)}`;
  return s.dari ? `Sejak ${labelTanggal(s.dari)}` : `Sampai ${labelTanggal(s.sampai)}`;
}

/** Potongan nama berkas CSV untuk rentang ini. */
export function kodePeriode(s: Saringan): string {
  const web = PERIODE_WEB.some((p) => p.nilai === s.periode) ? rentangPeriode(s.periode) : null;
  if (web) return `${web.dari}_${web.sampai}`;
  return s.periode === PERIODE_TANGGAL ? `${s.dari || 'awal'}_${s.sampai || 'kini'}` : s.periode;
}

function geserHari(tanggal: string, hari: number): string {
  const d = new Date(`${tanggal}T00:00:00Z`);
  d.setUTCDate(d.getUTCDate() + hari);
  return d.toISOString().slice(0, 10);
}

/** Tanggal nyata periode pada zona toko (pekan mulai Senin seperti di backend); `null` untuk Seluruh Waktu dan tanggal pilihan. */
export function rentangPeriode(periode: string, hari = hariIni()): { dari: string; sampai: string } | null {
  const awalBulan = `${hari.slice(0, 7)}-01`;
  switch (periode) {
    case 'today':
      return { dari: hari, sampai: hari };
    case 'yesterday': {
      const kemarin = geserHari(hari, -1);
      return { dari: kemarin, sampai: kemarin };
    }
    case 'week':
      return { dari: geserHari(hari, -((new Date(`${hari}T00:00:00Z`).getUTCDay() + 6) % 7)), sampai: hari };
    case 'last_7_days':
      return { dari: geserHari(hari, -6), sampai: hari };
    case 'month':
      return { dari: awalBulan, sampai: hari };
    case 'last_month': {
      const akhir = geserHari(awalBulan, -1);
      return { dari: `${akhir.slice(0, 7)}-01`, sampai: akhir };
    }
    case 'year':
      return { dari: `${hari.slice(0, 4)}-01-01`, sampai: hari };
    default:
      return null;
  }
}

export function labelRentang(s: Saringan): string {
  const r = rentangPeriode(s.periode);
  return r ? labelPeriode({ ...s, periode: PERIODE_TANGGAL, ...r }) : '';
}

/** Periode yang memuat hari ini belum selesai, jadi angkanya wajar lebih kecil daripada pembandingnya. */
export function periodeBerjalan(s: Saringan): boolean {
  return ['today', 'week', 'last_7_days', 'month', 'year'].includes(s.periode);
}

// Nomor halaman dan sisa aksi dibuang saat saringan berganti, supaya hasil baru mulai dari halaman 1.
const BUKAN_SARINGAN = ['halaman', 'hal_terlaris', 'hal_beli', 'hal_kurang', 'ubah', 'pesan'];

/** Tautan halaman ini dengan sebagian saringan diganti (`null` berarti dihapus); saringan khusus halaman tetap terbawa. */
export function tautanSaringan(url: URL, ganti: Record<string, string | null>): string {
  const q = new URLSearchParams(url.searchParams);
  for (const k of BUKAN_SARINGAN) q.delete(k);
  for (const [k, v] of Object.entries(ganti)) {
    if (v === null) q.delete(k);
    else q.set(k, v);
  }
  const s = q.toString();
  return s ? `${url.pathname}?${s}` : url.pathname;
}

export function tautanPeriode(url: URL, nilai: string): string {
  return tautanSaringan(url, { periode: nilai === PERIODE_BAKU ? null : nilai, dari: null, sampai: null });
}

export function labelMetode(nilai: string): string {
  return METODE.find((m) => m.nilai === nilai)?.label ?? nilai;
}

export function labelKanal(nilai: string): string {
  return { toko: 'Offline (Toko)', shopee: 'Shopee', tiktok: 'Tokopedia' }[nilai] ?? nilai;
}

/** Pilihan alasan pengurangan stok, urutan tampil form koreksi; harus sama dengan `AlasanKoreksi` di `backend/src/stock.rs`. */
export const ALASAN_KOREKSI = [
  { nilai: 'rusak', label: 'Rusak', singkat: 'Rusak' },
  { nilai: 'kedaluwarsa', label: 'Kedaluwarsa', singkat: 'Kedaluwarsa' },
  { nilai: 'hilang', label: 'Hilang (selisih opname)', singkat: 'Hilang' },
  { nilai: 'salah_catat', label: 'Salah catat (bukan kerugian)', singkat: 'Salah catat' },
] as const;

export function labelAlasan(nilai: string | null): string {
  if (nilai === null) return 'Tanpa alasan';
  return ALASAN_KOREKSI.find((a) => a.nilai === nilai)?.label ?? nilai;
}

export function labelJenis(nilai: string): string {
  return JENIS.find((j) => j.nilai === nilai)?.label ?? nilai;
}
