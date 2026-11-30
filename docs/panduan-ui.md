# Panduan UI AJ33

Acuan tampilan untuk seluruh halaman. Token dan kelasnya ada di
`web/src/styles/theme.css`; dokumen ini menjelaskan **kapan** memakai yang mana
dan **kenapa**. Kalau menambah token atau komponen di CSS, tambahkan juga
penjelasannya di sini — panduan yang tertinggal dari kodenya lebih berbahaya
daripada tidak ada panduan.

## Prinsip

1. **Layar ini dipakai sambil berdiri dan memegang barang.** Target sentuh
   besar, teks status terbaca dari jarak satu lengan, dan aksi utama tiap
   layar cuma satu.
2. **Warna membawa arti, bukan hiasan.** Tiap warna punya satu tugas. Kalau
   sebuah warna dipakai untuk dua hal berbeda, keduanya berhenti terbaca.
3. **HTML dulu, JavaScript kalau terpaksa.** Semua form bekerja dengan POST
   biasa. JS hanya dipakai kalau tanpa itu fiturnya mustahil (mis. status
   sidebar yang harus bertahan lintas halaman).

   **Satu pengecualian yang disetujui: halaman kasir.** Di sana JS dipakai
   untuk tap-to-add, tombol −/+, dan total yang berubah seketika — tanpa itu
   tiap satu barang berarti satu muat-ulang halaman, dan kasir yang berdiri
   di depan pembeli membayar ongkosnya. Aturannya tetap ketat:
   **tanpa JS halaman itu wajib berfungsi penuh**, dan skripnya hanya boleh
   menulis ke isian yang sudah ada di HTML — tidak pernah merakit body
   request, mencegat submit, atau merender baris sendiri. Dengan begitu
   server menerima bentuk data yang sama persis di kedua keadaan. Saklarnya
   `.hanya-js` / `.tanpa-js`, lihat bagian Komponen.
4. **Keadaan halaman ada di URL.** Saringan dan paginasi dikirim lewat GET,
   jadi bisa di-bookmark, dibagikan ke rekan, dan tombol "kembali" bekerja.

## Warna

### Dua merah, jangan ditukar

| Peran | Token | Contoh nilai | Dipakai untuk |
| --- | --- | --- | --- |
| **Merah merek** | `merah-50` … `merah-900` | `merah-600` `#b02a20` | Tombol aksi utama, navigasi aktif, kepala tabel, avatar |
| **Merah bahaya** | `red-*` bawaan Tailwind | `red-600` `#dc2626` | Galat, stok menipis, aksi merusak |

Kalau keduanya memakai merah yang sama, tombol "Simpan" tidak bisa dibedakan
dari peringatan — dan pengguna berhenti memperhatikan merah sama sekali.
Merah merek sengaja dipilih gelap (bata tua) supaya teks putih di atasnya
lolos WCAG AA, sekaligus jelas berbeda dari merah peringatan yang terang.

### Netral

| Token | Nilai | Dipakai untuk |
| --- | --- | --- |
| `--color-dasar` | `#f7f7f8` | Latar aplikasi |
| `--color-permukaan` | `#ffffff` | Kartu, sidebar, topbar |
| `--color-garis` | `#e8e6e4` | Tepi kartu dan kolom isian |
| `--color-garis-lembut` | `#f1efee` | Garis antarbaris tabel |
| `--color-teks` | `#1c1917` | Teks utama |
| `--color-teks-lembut` | `#78716c` | Keterangan, kolom sekunder |
| `--color-teks-samar` | `#a8a29e` | Placeholder, judul grup menu |

### Ukuran

| Token | Nilai | Dipakai untuk |
| --- | --- | --- |
| `--lebar-sidebar` | `15rem` (ciut `4.25rem`) | Lebar sidebar dan margin kolom isi |
| `--tinggi-topbar` | `4.5rem` | Tinggi topbar yang menempel di atas (`z-[15]`, di bawah tirai/laci z-20/30). Tinggi tetap, bukan mengikuti isi, karena elemen sticky lain (`.bilah-tab`, pencarian dan panel kasir, `scroll-margin` anchor) bergeser sebesar ini agar tak tertutup |
| `--tinggi-bilah-tab` | `3.25rem` | Tinggi `.bilah-tab` sekaligus `scroll-margin` tiap bagian — satu angka supaya lompatan `#anchor` tidak berhenti di balik bilahnya |
| `--tinggi-tab-bawah` | `0` (ponsel `4.5rem` + safe area) | Tinggi bilah tab bawah ponsel. Bilah menempel di dasar (`.bilah-aksi`, `.bilah-bawah`, `.bilah-bayar`) memakai `bottom: var(--tinggi-tab-bawah)` dan `<main>` menambah padding bawah sebesar ini, supaya tak tertutup bilah tab |
| `--lebar-borang` | `34rem` | Lebar maksimum satu kolom isian |

Latar aplikasi sengaja abu sangat muda supaya kartu putih punya tepi tanpa
perlu bayangan tebal.

### Kuning

Hanya untuk status "menunggu tindakan orang". Luminansinya tinggi, jadi
**selalu** berpasangan dengan teks gelap (`kuning-700` di atas `kuning-100`),
tidak pernah teks putih.

## Tipografi

Font sistem (`ui-sans-serif, system-ui, …`) — tidak ada webfont, supaya
halaman tidak menunggu unduhan font di koneksi toko.

| Peran | Kelas |
| --- | --- |
| Judul halaman | `text-2xl font-bold tracking-tight` (dirender AppShell) |
| Judul kartu | `font-semibold` |
| Teks isi | bawaan, `text-sm` di dalam tabel dan kartu |
| Keterangan | `text-xs text-[var(--color-teks-lembut)]` |
| Kepala kolom tabel | `text-xs font-semibold uppercase tracking-wider` |

**Angka selalu `tabular-nums` dan rata kanan** (kelas `.sel-angka`), supaya
digitnya sejajar dan selisih besaran terlihat dari panjangnya.

## Susunan halaman

```
┌────────────┬──────────────────────────────────────────┐
│  sidebar   │  topbar: judul halaman · identitas user  │
│  (15rem)   ├──────────────────────────────────────────┤
│            │                                          │
│  merek     │  main (px-6 py-6)                        │
│  BISNIS    │                                          │
│  OPERASI…  │                                          │
│            │                                          │
│  Ciutkan   │                                          │
└────────────┴──────────────────────────────────────────┘
```

- **Judul halaman dirender `AppShell` lewat prop `judul`.** Halaman tidak
  boleh menulis `<h1>` sendiri — kalau ada dua, pembaca layar mengumumkan
  halaman punya dua judul.
- **Menu dikelompokkan**: *Bisnis* untuk yang ditata sekali lalu jarang
  disentuh, *Operasional* untuk yang dibuka tiap hari.
  Pengaturan bukan grup sendiri: ikon geriginya ada di dasar sidebar di
  samping identitas pengguna (di layar lebar identitas tidak diulang di topbar).
- **Jejak klik**: skrip AppShell mencatat klik `a`, `button`, `summary`,
  `label` ke tabel `jejak_ui` lewat `/jejak` (sendBeacon saat halaman
  ditinggalkan). Nama target diambil dari `data-jejak`, lalu `aria-label`,
  `title`, teks; areanya dari `data-jejak-area` terdekat.
- **Menu disaring per peran**, sama persis dengan pembatasan di backend.
  Menu yang tampil tapi ditolak server adalah jebakan.
- **Sidebar bisa diciutkan** jadi 4,25rem (ikon saja). Pilihannya disimpan di
  `localStorage` karena tiap klik menu memuat halaman baru — tanpa disimpan,
  tombolnya tidak ada gunanya.

### Di bawah `md` (768px)

Sidebar berubah jadi **laci geser** yang menutupi isi, bukan kolom di
sampingnya. Kolom isi memakai seluruh lebar layar, dan tombol hamburger muncul
di topbar.

Pemicunya **checkbox tersembunyi + `<label>`, bukan tombol ber-JavaScript.**
Kalau menu hanya bisa dibuka dengan JS, mematikan JS berarti tidak bisa
berpindah halaman sama sekali — kegagalan yang jauh lebih parah daripada
kehilangan animasi. Checkbox-nya `sr-only`, jadi tetap bisa dicapai Tab dan
ditekan Spasi; tirai gelapnya `<label>` kedua yang menutup laci saat diklik.

Tombol "Ciutkan" disembunyikan di sini: lacinya sudah selebar penuh, dan
menciutkannya jadi rel ikon tidak menambah ruang. Lebar laci juga dipaksa
kembali 15rem lewat media query, karena pilihan "ciut" yang tersimpan dari
desktop akan ikut terbawa dan menghasilkan menu ikon tanpa teks.

Padding `<main>` turun jadi `px-4 py-4`. **Semua bilah menempel ikut berubah**
— margin negatifnya harus cocok dengan padding itu, lihat bagian Bilah
menempel.

**Bilah tab bawah** (`.tab-bawah`) menempel di dasar layar dengan Dasbor,
Kasir, Tiket, Produk (disaring per peran seperti sidebar) plus "Lainnya".
"Lainnya" adalah `<label>` ke checkbox laci yang sama dengan hamburger, jadi
tetap jalan tanpa JS. Z-index-nya `z-[15]` seperti topbar, di bawah tirai dan
laci.

Aksi utama di bilah bawah dibuat selebar penuh di layar sempit (`flex-1`,
`w-full`) supaya bisa ditekan tanpa membidik.

## Komponen

### Tombol

| Kelas | Kapan |
| --- | --- |
| `.tombol-utama` | Aksi utama. **Satu saja per layar** — kalau ada dua, keduanya berhenti terbaca sebagai "yang ini dulu" |
| `.tombol-halus` | Aksi pendamping yang setara pentingnya, mis. "Import" di sebelah "Tambah" |
| `.tombol-bahaya` | Aksi merusak yang tidak bisa dibatalkan |
| `.aksi-baris` | Aksi di dalam baris tabel. Kecil dan kalem supaya tidak bersaing dengan isi barisnya |

### Wadah

| Kelas | Kapan |
| --- | --- |
| `.kartu` | Wadah umum, sudah berisi padding |
| `.kartu-rapat` | Wadah untuk isi yang mengatur paddingnya sendiri: tabel, daftar berpembatas |

### Kolom isian

`.kolom` untuk `input`/`select`/`textarea`, `.label` untuk labelnya. **Setiap
kolom wajib punya `<label for>`** — placeholder bukan pengganti label, karena
hilang begitu pengguna mulai mengetik.

**Satu isian per baris.** Bungkus dengan `.borang-tegak` dan beri tiap isian
kelas `.isian`; angka, tanggal, dan satuan pakai `.isian-pendek`. Keterangan
di bawahnya `.isian-bantu`. Isian bersebelahan membuat mata memindai zig-zag
dan urutan Tab berhenti sama dengan urutan bacanya.

Lebar satu kolom dibatasi `--lebar-borang`. Tanpa batas itu, isian yang
menurun justru lebih sulit dibaca di monitor lebar.

Grid menyamping tetap dipakai untuk **bilah saringan** — itu deretan kontrol
pendek, bukan pengisian data, dan menyusunnya ke bawah mendorong tabel turun
satu layar penuh.

### Remah roti

`.remah` untuk halaman dalam yang punya induk jelas, mis. `Produk › Tambah
Produk Baru`. Topbar hanya memuat judul halaman itu sendiri, jadi jalan
kembalinya harus ditulis di badan halaman. Ruas terakhir ditandai
`aria-current="page"`, pemisahnya `›` dengan `aria-hidden`.

### Bilah tab bagian

`.bilah-tab` berisi `.tab-bagian`, dipakai pada formulir panjang. Isinya
**tautan lompat** ke bagian ber-`id`, bukan panel yang saling menyembunyikan
— seluruh bagian tetap terlihat saat digulir. Tiap bagian diberi
`.sasaran-bagian` supaya judulnya tidak tertutup bilah yang menempel.

**Sengaja tidak ada penanda "tab aktif".** CSS hanya tahu fragmen URL, tidak
pernah tahu posisi gulir; penanda yang mengikuti klik terakhir akan menunjuk
bagian yang salah begitu pengguna menggulir sendiri — lebih buruk daripada
tidak ada penanda, karena salah dengan percaya diri. Mengikuti gulir butuh
`IntersectionObserver`, yaitu JavaScript untuk hiasan semata. Sebagai gantinya
`.sasaran-bagian:target` menyorot bagian tujuannya. **Jangan "memperbaiki" ini
dengan JS.**

### Bilah menempel

| Kelas | Kapan |
| --- | --- |
| `.bilah-aksi` | Tombol simpan formulir panjang, rata kanan, menempel di dasar layar |
| `.bilah-bawah` | Ringkasan + jalan ke panel keranjang di kasir, hanya di bawah `lg`; tidak rata kanan dan berbayang karena isinya harus terbaca sekilas |

Keduanya membatalkan padding `<main>` di `AppShell` dengan margin negatif —
`-mx-4 -mb-4` di ponsel, `md:-mx-6 md:-mb-6` di layar lebar. **Angkanya harus
selalu sama dengan padding `<main>`**; kalau padding itu berubah dan ini tidak,
bilahnya mengambang dan terlihat seperti kartu yang tersangkut, bukan dasar
layar. `.bilah-tab` memakai aturan yang sama untuk sumbu mendatar.

Kalau satu bilah harus menyimpan form yang bukan induknya — misalnya halaman
yang berisi beberapa form berdiri sendiri — pakai atribut HTML biasa
`form="id-form"` pada tombolnya, jangan JavaScript. Beri label yang menyebut
form mana yang disimpan.

### Komponen kasir

`/kasir` adalah SATU layar, bukan tiga langkah: katalog di kiri, panel
keranjang + pembayaran menempel di kanan, struk muncul di panel yang sama
setelah penjualan berhasil. Sebelumnya halaman ini berjalan tiga langkah, dan
tiap perpindahan berarti satu muat ulang untuk mengetahui total — padahal
angka itulah yang sedang ditunggu pembeli di depan meja.

| Kelas | Untuk |
| --- | --- |
| `pil` (@utility) + `.pil-diam` / `.pil-aktif` | Saringan yang ditekan satu ketukan. Berbeda dari `.lencana` yang hanya menampilkan status dan tidak bisa diklik |
| `.kartu-produk` / `.kartu-produk-terpilih` | Satu barang yang bisa dijual; seluruh blok informasinya target ketuk "pilih batch" |
| `.foto-produk` + `.foto-sku` | Jendela foto kartu. Tanpa `image_url` yang tampil garis miring samar, jadi tinggi kartu tetap sama |
| `.lencana-jumlah` | Berapa pack barang itu yang sudah masuk keranjang, ditempel di fotonya |
| `.tombol-info` | Satu-satunya jalan ke dialog detail/batch pada barang yang sekali ketuk langsung masuk keranjang; area ketuk 44 px, lingkaran tampak 24 px |
| `.panel-batch` + `.baris-batch` | Dialog per barang: atas detail produk, bawah pemilih batch dengan satu kolom jumlah per batch |
| `.panel-kasir` + `.kepala-panel` | Kolom keranjang/pembayaran/struk yang menempel di samping katalog dan menggulung sendiri bila lebih tinggi dari layar |
| `.bilah-bayar` | Tombol "Selesaikan" yang menempel di dasar `.panel-kasir`, supaya terjangkau walau isi panel menggulung |

**Ketuk kartu.** Barang yang hanya punya satu batch bersisa (`data-satu-batch`)
langsung bertambah 1 pack saat kartunya diketuk; barang dengan dua batch atau
lebih, atau yang jatahnya sudah habis, membuka dialog. Enter di kolom cari
memakai aturan yang sama pada hasil pencarian pertama (barang yang hanya
tampil karena sudah di keranjang dilewati) dan memblok teksnya, supaya
pindai/ketik SKU berikutnya menimpanya. Kolom cari menempel di atas daftar,
mendapat fokus di perangkat bermouse, dan `/` melompat ke sana.

**Jangan kembalikan `overflow-x-hidden` ke `<html>`/`<body>`.** Itu menjadikan
body scroll container dan mematikan seluruh `position: sticky` (panel
keranjang, bilah bawah, bilah tab); `overflow-x-clip` menutup luapan tanpa efek
itu.
| `.baris-keranjang` | Satu (produk, batch) di panel keranjang — bentuk yang sama dengan satu baris `POST /transactions` |
| `.tombol-bulat` | Tombol −/+, 36px — target sentuh terkecil yang masih bisa dikenai jempol tanpa melihat |
| `.kotak-total` + `-angka` | Total yang ditagih, tepat di bawah kolom ongkir dan uang diterima |
| `.kotak-kembalian` + `-angka` | Angka yang dibacakan ke pembeli, sengaja besar |
| `.kotak-kurang` | Bentuk yang sama, warna merah bahaya: uang yang diterima masih kurang |
| `.hanya-js` / `.tanpa-js` | Saklar progressive enhancement |

`.kotak-total` dan `.kotak-kembalian` sengaja seukuran (`text-2xl`) dan
dibedakan hanya oleh warnanya — netral untuk yang ditagih, hijau untuk yang
dikembalikan. Keduanya angka yang diucapkan ke pembeli; membuat salah satunya
lebih kecil membuat yang itu terbaca belakangan, dan urutan baca yang salah di
meja kasir berarti salah sebut nominal. `.kotak-kurang` menempati KOTAK YANG
SAMA dengan `.kotak-kembalian`, bukan kotak kedua di bawahnya: keduanya jawaban
atas satu pertanyaan ("uangnya cukup?"), dan dua kotak yang bergantian muncul
membuat tinggi panel melompat tepat saat kasir sedang membaca angkanya.

Panel keranjang merender satu `.baris-keranjang` untuk **setiap** (produk,
batch) yang ada di katalog, lalu menyembunyikan yang jumlahnya masih nol.
Barisnya sengaja tidak dibuat saat dibutuhkan: kalau begitu, skrip halaman
harus bisa merakit baris keranjang sendiri — jalur render kedua yang bisa
menyimpang dari yang dirender server, tepat di tempat yang menampilkan angka
tagihan. Kendali −/+ di panel menulis ke kolom jumlah milik katalog, bukan ke
salinan; yang ada di panel hanyalah angka yang ditampilkan.

Barang yang sudah masuk keranjang lalu tersaring keluar oleh pencarian tetap
merender isian keranjangnya sendiri di panel. Tanpa itu, menyaring tanpa
JavaScript (yang berarti satu perjalanan ke server) akan menghapus diam-diam
barang yang sudah dipilih.

`.hanya-js` dan `.tanpa-js` bekerja lewat `data-js` di `:root`, yang dipasang
skrip halaman sebagai baris pertamanya. **Kedua versi selalu ada di HTML dan
selalu ikut terkirim** — yang berubah cuma yang terlihat. Itulah yang membuat
server menerima data yang sama apakah JS hidup atau mati. Tanpa JavaScript,
panel keranjang diperbarui lewat tombol "Perbarui keranjang" (satu POST ke
halaman yang sama), bukan seketika.

### Tabel

Bungkus `.kartu-rapat`, tabelnya `.tabel`. Kepala tabel memakai merah merek
pekat dengan teks putih: kontras tinggi itulah yang memisahkan judul kolom
dari ratusan baris di bawahnya, tanpa perlu garis tebal.

**Tabel jadi kartu di ponsel.** Tambahkan `.tabel-kartu` pada `.tabel` dan beri
tiap `<td>` `data-label="Nama kolom"`; di bawah `md` kepala tabel disembunyikan
dan tiap baris menjadi kartu berisi pasangan label kiri / nilai kanan. Sel
ber-`data-judul` (tanpa label) jadi judul kartu. Kolom yang kurang penting di
ponsel cukup diberi `max-md:hidden`. Dipakai di `/laporan` dan `/tiket`.

**Kartu angka `.ringkasan`.** Pembungkus `.kartu-angka` yang di ponsel (<`sm`)
berjajar dua: kartu pertama (dan terakhir bila ganjil) selebar penuh, sisanya
padat tanpa `.kartu-angka-bantu` (kecuali yang berisi tautan).

**Saringan jadi tombol di ponsel.** Bungkus bilah saringan dengan checkbox
`peer sr-only` + `<label>` bergaya `.tombol-halus` (hanya `md:hidden`); form
saringannya `hidden peer-checked:grid md:grid`. Tanpa JS, sama dengan laci
sidebar. Semua tab `/laporan` memakai satu komponen untuk ini,
`components/SaringanPeriode.astro`: di layar lebar isiannya satu baris (kolom
tumbuh sama rata, baru membungkus bila layar terlalu sempit), `metodeJenis`
menambah metode bayar dan jenis pembeli, slot `aksi` untuk tombol di samping
Terapkan dan slot `aksi-ponsel` untuk tombol di samping Filter.

Urutan kolom untuk daftar apa pun: **pengenal → nama → atribut → angka →
status → aksi**. Kolom angka pakai `.sel-angka`.

### Lencana status

| Kelas | Arti | Contoh |
| --- | --- | --- |
| `.lencana-perlu-tindakan` | Kuning — menunggu tindakan orang | tiket *Belum diambil* |
| `.lencana-berjalan` | Merah merek — sedang dikerjakan | tiket *Sedang dikemas* |
| `.lencana-selesai` | Hijau — selesai | produk *Aktif*, tiket *Diserahkan* |
| `.lencana-gagal` | Merah bahaya — gagal | pembayaran ditolak |
| `.lencana-nonaktif` | Abu — dimatikan, bukan status kerja | produk *Nonaktif* |

`.lencana-nonaktif` sengaja abu, bukan warna apa pun: "nonaktif" adalah
keadaan yang disengaja, bukan peringatan.

### Pesan

`.galat` untuk kegagalan (selalu dengan `role="alert"`), `.sukses` untuk
hasil yang berhasil. **Pesan dari backend ditampilkan apa adanya** — pesan itu
sudah ditulis untuk pengguna dan tahu konteksnya; menggantinya dengan pesan
generik buatan frontend justru menghilangkan informasi.

## Pola halaman daftar

Urutannya tetap, dari atas ke bawah:

1. **Aksi** — tombol tambah/import
2. **Pesan** — galat atau sukses dari aksi barusan
3. **Saringan** — di dalam `.kartu`, dikirim `method="GET"`
4. **Tabel** — di dalam `.kartu-rapat`
5. **Paginasi** — "Menampilkan *x*–*y* dari *n*" di kiri, tombol halaman di kanan

Saringan memakai GET, bukan POST: hasilnya tercermin di URL. Ganti saringan
selalu mengembalikan ke halaman 1 (parameter `halaman` tidak ikut dikirim form
saringan); tautan paginasi membawa seluruh saringan yang sedang aktif.

**Pindah halaman paginasi tidak boleh memuat ulang seluruh halaman.** Ini
pengecualian JS kedua yang disetujui, dengan syarat yang sama seperti kasir:
tanpa JS tautannya tetap memuat halaman penuh. Aturan pakainya:

- Tombol halaman selalu lewat komponen `components/Paginasi.astro` (tautannya
  membawa `data-paginasi`), jangan merakit pager sendiri.
- Bungkus semua yang berubah saat halaman berganti (tabel, pager, dan kartu
  ringkasan yang angkanya ikut halaman) dengan elemen ber-`id` unik dan
  `data-daftar`. Skrip bersama di `AppShell` hanya mengganti elemen itu, jadi
  saringan, isian, dan bagian lain yang tak berubah tidak ikut dirender ulang.
- Skrip halaman yang terikat ke isi daftar (mis. checkbox pilih-massal di
  `produk/index.astro`) harus bisa dipasang ulang: bungkus jadi fungsi dan
  panggil lagi pada event `daftar-diganti`.
- Elemen `data-daftar` yang bersyarat (mis. panel yang kadang tak muncul) harus
  dibungkus elemen tetap, karena yang hilang di halaman baru tidak ikut diganti.

## Pola halaman formulir panjang

Dipakai `/produk/baru` dan `/produk/[id]`. Urutannya tetap, dari atas ke
bawah:

1. **Remah** — `.remah`, jalan kembali ke induknya
2. **Pesan** — galat atau sukses dari aksi barusan
3. **Bilah tab** — `.bilah-tab`, tautan lompat ke tiap bagian
4. **Kartu bagian** — satu `.kartu.sasaran-bagian` ber-`id` per bagian,
   isinya `.borang-tegak`
5. **Bilah aksi** — `.bilah-aksi`, menempel di dasar layar

Bagian dan tab disetir **satu larik yang sama** di frontmatter, jadi keduanya
tidak bisa lepas sinkron.

Jangan membuat bagian yang isinya belum ada. Kartu kosong adalah janji yang
tidak bisa ditepati aplikasi; lebih baik tabnya tidak ada sama sekali.

Formulir yang gagal validasi **wajib mengembalikan isian yang sudah diketik**
— baca ulang dari `FormData` yang barusan dikirim. Satu galat validasi yang
menghapus belasan isian adalah cara tercepat membuat orang berhenti memakai
halaman itu.

Simpan yang berhasil memakai **POST/redirect/GET** (`303`) ke halaman hasilnya,
supaya refresh tidak membuat data kedua.

## Pola halaman analitik pelanggan

Dipakai `/pelanggan`, `/pelanggan/analitik`, `/pelanggan/segmen`, dan kartu
gabung di `/pelanggan/[id]`. Semuanya berfungsi penuh tanpa JS: tab adalah
tautan, saringan `GET`, aksi `POST` + redirect/GET (`303`). Jangan menambah
`<script>` untuk bagian ini.

**Tab Pelanggan.** `components/TabPelanggan.astro` (Daftar · Analitik ·
Segmen) memakai markup dan kelas `TabLaporan.astro` (`nav-tautan`,
`nav-tautan-aktif`, `aria-current="page"`). Beda dengan bilah tab bagian: ini
tab **antarhalaman**, jadi tiap tab halaman sendiri dan membawa periode serta
kanal aktif lewat string kueri. Letaknya elemen pertama di dalam `AppShell`.

**Pil segmen.** Di atas daftar segmen: `<nav aria-label="Segmen">` berisi
tautan `pil pil-aktif` (dengan `aria-current="page"`) untuk yang terpilih dan
`pil pil-diam` untuk lainnya, masing-masing "Label (jumlah)" ditambah satu pil
"Semua". Pil memfilter lewat URL (`?segmen=`), bukan panel yang disembunyikan,
dan membawa saringan lain kecuali `halaman`. Di kolom tabel, segmen tetap
tampil sebagai lencana berteks (`.lencana-selesai` untuk Juara/Setia,
`.lencana-berjalan` Baru, `.lencana-perlu-tindakan` Berisiko/Sekali Beli,
`.lencana-nonaktif` Sesekali/Pasif/Belum Belanja), karena warna saja tak boleh
menyampaikan status. Di bawah pil, satu `.kartu` menjelaskan aturan dan saran
segmen terpilih; teks aturan dirakit dari `thresholds` respons, bukan ditulis
ulang di frontend.

**Peta panas dan kohort.** `PetaWaktu` (jam × hari) dan `KohortPelanggan`
(bulan kohort × bulan ke-k) dibuat dengan HTML/CSS yang dihitung saat render,
tanpa pustaka grafik. Aturannya:

- **Lima tingkat warna** dari skala `merah-*` (merek): `bg-merah-50`, `100`,
  `300`, `500`, `700` menurut porsi terhadap nilai maksimum (≤20%, ≤40%, ≤60%,
  ≤80%, sisanya). Teks putih mulai tingkat 500, gelap di bawahnya (kontras).
  Merah bahaya `red-*` tidak dipakai.
- **Setiap sel memuat angkanya sebagai teks** (jumlah transaksi atau persen
  retensi), bukan hanya warna. Peta waktu menambah `title` dan `sr-only`
  ("Sab 09.00: 12 transaksi"), satu kalimat ringkasan ("Paling ramai: ..."),
  dan `<details>` "Lihat sebagai tabel".
- **Menggulir di dalam kartunya.** Grid dibungkus `overflow-x-auto`; halaman
  tidak boleh punya gulir horizontal di 390px. Kolom pertama kohort `sticky
  left-0` supaya bulan tetap terlihat saat digulir.
- Keadaan kosong berupa kalimat ("Belum ada transaksi toko pada periode ini."),
  bukan kartu kosong atau grafik kosong; bila datanya memang tak ada untuk
  kanal itu, katakan sebabnya.

**Kartu gabung (aksi merusak).** `<section class="kartu sasaran-bagian"
id="gabung">` di rincian pelanggan, alurnya berurutan: calon duplikat atau
cari manual → pratinjau → konfirmasi. Aturannya:

- Pratinjau memperlihatkan **sebelum dan sesudah** berdampingan (utama,
  duplikat, hasil), jumlah yang dipindah, dan peringatan data yang tak
  disimpan (`Peringatan`), plus kalimat tegas bahwa duplikat dihapus dan
  tidak bisa dibatalkan.
- Konfirmasi memakai **checkbox `required`** ber-`<label for>` yang
  menyebutkan akibatnya ("Saya paham duplikat akan dihapus dan ini tidak bisa
  dibatalkan"); server tetap memeriksanya karena atribut `required` bisa
  dilewati. Tombol kirim `.tombol-bahaya` bernama jelas ("Gabungkan ke
  {nama}"), dan di sebelahnya `.tombol-halus` "Batal".
- Hanya ada satu `.tombol-utama` per layar (Simpan Perubahan yang ada); aksi
  gabung tidak pernah memakainya.
- Galat dari backend tampil apa adanya di dalam kartu gabung, dan pratinjau
  dirender ulang; galat kandidat/pratinjau tidak menggagalkan seluruh halaman.

## Aksesibilitas

Yang tidak boleh dilewat:

- Fokus keyboard selalu terlihat (`:focus-visible` global, jangan ditimpa).
- Setiap kolom isian punya `<label for>`.
- Ikon dekoratif diberi `aria-hidden="true"`; ikon yang berdiri sendiri
  sebagai tombol wajib punya `aria-label`.
- Menu aktif ditandai `aria-current="page"`, bukan hanya warna.
- Status tidak pernah disampaikan lewat warna saja — lencana selalu berisi
  teks statusnya.
- Kontras: merah merek `600`/`800` dengan teks putih, kuning dengan teks
  gelap. Jangan membalik pasangan ini.

## Menambah komponen baru

Sebelum menulis kelas baru, periksa berurutan:

1. Sudah ada kelas yang mengerjakannya? Pakai itu.
2. Bisa jadi varian dari `@utility tombol` / `@utility lencana`? Tambahkan
   varian, jangan menyalin deklarasi dasarnya.
3. Betul-betul baru? Tulis di `@layer components` pada `theme.css`, beri
   komentar alasannya, lalu catat di dokumen ini.

Catatan Tailwind v4: `@apply` hanya menerima *utility*, bukan kelas komponen
buatan sendiri. Karena itu `tombol` dan `lencana` dideklarasikan dengan
`@utility` — supaya varian di bawahnya bisa membangun di atasnya.

Catatan parser Astro: `<=` di dalam ekspresi template dibaca sebagai awal tag
Fragment dan menggagalkan build. Tulis terbalik — `batas >= stok`, bukan
`stok <= batas`.
