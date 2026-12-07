/* Service worker sempit: aplikasi bisa dipasang, aset statis dari cache, halaman offline; halaman TIDAK di-cache (stok berubah, salinan lama bisa membuat kasir menjual barang habis). */

const VERSI = 'aj33-v3';
const HALAMAN_OFFLINE = '/offline';

const ASET_AWAL = [HALAMAN_OFFLINE, '/manifest.webmanifest', '/merek/logo.png'];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(VERSI)
      .then((cache) => cache.addAll(ASET_AWAL))
      // Satu aset gagal di-cache tidak boleh menggagalkan instalasi.
      .catch(() => undefined)
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((kunci) => Promise.all(kunci.filter((k) => k !== VERSI).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener('fetch', (event) => {
  const { request } = event;

  if (request.method !== 'GET') return;

  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;

  // Navigasi: selalu ke jaringan. Kalau gagal, tampilkan halaman offline.
  if (request.mode === 'navigate') {
    event.respondWith(
      fetch(request).catch(() =>
        caches.match(HALAMAN_OFFLINE).then((r) => r ?? Response.error()),
      ),
    );
    return;
  }

  // Aset statis Astro bernama unik per build, jadi aman disajikan dari cache lebih dulu dan diisi saat pertama diminta.
  const asetStatis = url.pathname.startsWith('/_astro/') || ASET_AWAL.includes(url.pathname);
  if (!asetStatis) return;

  event.respondWith(
    caches.match(request).then(
      (tersimpan) =>
        tersimpan ??
        fetch(request).then((res) => {
          if (res.ok) {
            const salinan = res.clone();
            caches.open(VERSI).then((cache) => cache.put(request, salinan));
          }
          return res;
        }),
    ),
  );
});

// Isi notifikasi dikirim server Astro (`lib/push.ts`) sebagai JSON { title, body, url }.
self.addEventListener('push', (event) => {
  let isi = { title: 'AJ33', body: '', url: '/tiket' };
  try {
    isi = { ...isi, ...event.data.json() };
  } catch {
    // Push tanpa isi JSON tetap ditampilkan dengan judul bawaan.
  }

  event.waitUntil(
    self.registration.showNotification(isi.title, {
      body: isi.body,
      icon: '/ikon-192.png',
      badge: '/ikon-lencana-96.png',
      data: { url: isi.url },
      tag: 'tiket-baru',
      renotify: true,
    }),
  );
});

self.addEventListener('notificationclick', (event) => {
  event.notification.close();
  const url = new URL(event.notification.data?.url ?? '/tiket', self.location.origin).href;

  event.waitUntil(
    self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((jendela) => {
      const ada = jendela.find((j) => j.url.startsWith(self.location.origin));
      if (ada) return ada.navigate(url).then((j) => (j ?? ada).focus());
      return self.clients.openWindow(url);
    }),
  );
});
