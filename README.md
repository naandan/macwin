# MacWin: tampilan macOS untuk Windows (Rust)

Satu program (`macwin.exe`) yang menambahkan:

| Komponen | Fitur |
|---|---|
| **Menu Bar** (atas) | Menu ⌘ (About This PC, System Settings, MacWin Settings, Force Quit, Sleep/Restart/Shut Down, Lock, Log Out), nama app aktif, menu **File / Edit / View / Window / Help** yang benar-benar bekerja (mengirim shortcut standar ke app aktif), baterai, volume, Wi-Fi, Search, Control Center, jam dan tanggal. Ruang layar dicadangkan, jadi jendela maximize tidak menutupinya. Warnanya mengikuti tema terang/gelap Windows. |
| **Dock** (bawah) | Tiga gaya (Floating, Attached, Full Width), ikon bergaya macOS, magnifikasi, label, titik app yang berjalan, Launchpad, **app yang sedang berjalan ikut tampil** (karena taskbar disembunyikan), bounce saat launch, drag & drop untuk menambah app, **drag ikon untuk mengurutkan** (tarik ke atas keluar Dock untuk menghapus), menu klik kanan (Move Left/Right, Keep in Dock, Remove, Quit, Show in File Explorer, Dock Settings). **Pratinjau jendela**: diamkan mouse di atas app yang berjalan untuk melihat isi jendelanya, lalu klik untuk membuka atau × untuk menutup. **Multi profil browser**: tiap profil Chrome/Edge/Brave dan tiap web app punya ikon sendiri dengan badge foto profil; klik kanan > Open Profile untuk membuka profil lain. **Auto-hide**: bersembunyi saat jendela menutupinya (maximize) atau app layar penuh, lalu muncul saat mouse menyentuh tepi bawah layar. |
| **Taskbar Windows** | Disembunyikan otomatis selama MacWin berjalan dan **dikembalikan saat keluar** |
| **Notch** | Dua gaya: **Attached** (menempel di tepi atas seperti MacBook) atau **Dynamic Island** (pil mengambang), berbahan **hitam** (seperti notch asli) atau **kaca**. Menyapa dengan tulisan tangan **hello** saat mulai. Saat diam bergantian menampilkan cuaca, baterai (atau CPU di PC desktop), dan sholat berikutnya; saat ada musik atau timer, itu yang tampil. Memberi tahu perubahan volume, lagu, pengisian daya, baterai lemah, Wi-Fi, Bluetooth, Caps Lock, dan waktu sholat (10 menit sebelumnya dan saat masuk). Hover untuk membuka delapan halaman: **Home**, **Music** (dengan bilah posisi yang bisa digeser), **Weather** (per jam), **Prayer**, **Timer**, **Shelf** (taruh file sementara, lalu tarik ke app lain), **Calendar**, **System**. |
| **Launchpad** | Semua app terpasang dalam kisi layar penuh. Ketik untuk mencari, urutkan menurut nama, paling sering dipakai, atau susunan sendiri (drag). App sistem bisa disembunyikan sekaligus, app lain satu per satu lewat klik kanan. Tarik ke bawah untuk menaruhnya di Dock. |
| **Search** | `Ctrl+Space` atau ikon kaca pembesar: app, file, halaman Settings, perintah (Shut Down, Sleep, dan lain-lain), kalkulator, dan pencarian web. |
| **Notifikasi** | Banner bergaya macOS di kanan atas menggantikan banner Windows, Notification Center di balik jam, dan Do Not Disturb. |
| **Control Center** | Wi-Fi, Bluetooth, Airplane, Dark Mode, Screen Mirroring, Screenshot, slider kecerahan dan volume, Now Playing, baterai, Settings |
| **Widget desktop** | Clock (analog), Calendar, Weather (Open-Meteo), Batteries, System Monitor (CPU/RAM), Prayer Times (jadwal sholat). Drag untuk memindahkan, **drag sudut kanan bawah untuk mengubah ukuran** (rasio tetap), klik kanan untuk Remove/Add/Location. |
| **Dialog & menu** | Menu, konfirmasi Shut Down/Restart/Log Out (hitung mundur 60 detik, Enter/Esc), Empty Recycle Bin, dan About This PC digambar sendiri bergaya macOS. |

Dock, Menu Bar, dan Notch otomatis bersembunyi saat ada app layar penuh.

**Material kaca**: wallpaper di belakang tiap panel di-blur dan diberi tint terang atau gelap sesuai tema. Blur bawaan Windows (acrylic) tidak berfungsi untuk jendela jenis ini, jadi MacWin mem-blur wallpaper sendiri. Akibatnya kaca menampilkan **wallpaper**, bukan jendela yang ada di belakangnya. Ganti wallpaper terdeteksi otomatis dalam ±5 detik.

## Pengaturan

Buka **menu ⌘ > MacWin Settings…** (atau tombol Settings di Control Center). Semua perubahan langsung terlihat:

- **General**: tema (Auto/Light/Dark), warna aksen, font, **lokasi**, vibrancy, bayangan, blur dan opacity menu, **Open at login**, taskbar Windows, ikon custom, file config
- **Dock**: gaya, gaya ikon, ukuran, magnifikasi, jarak ikon, radius sudut, blur, opacity, auto-hide, isi Dock
- **Menu Bar**: tinggi, blur, opacity, item yang tampil, format jam
- **Control Center**: blur, opacity, modul yang tampil
- **Notch**: gaya, bahan (hitam/kaca), lebar, isi, pemberitahuan, sapaan hello (dengan tombol pratinjau)
- **Launchpad & Search**: urutan, app sistem, ukuran ikon, shortcut (Ctrl+Space, Alt+Space, atau mati), cari file, cari web
- **Notifications**: nyala/mati, sembunyikan banner Windows, lama tampil, Do Not Disturb, izin
- **Widgets**: ukuran, blur, opacity, widget yang tampil

Agar hello muncul saat Windows menyala, aktifkan **General > Open at login**.

Konfigurasi lengkap: `%APPDATA%\MacWin\config.toml`. Lokasi disimpan satu kali di bagian `[location]` (`city`, `latitude`, `longitude`) dan dipakai bersama oleh cuaca serta jadwal sholat. Pilih lokasi lewat **General > Place**: cari dari 7.000+ kecamatan dan semua kota/kabupaten di Indonesia (daftarnya tersimpan di app, jadi yang kamu ketik tidak dikirim ke mana pun) atau klik **Use Current Location**. Tempat lain bisa diisi langsung di file itu.

**Jadwal sholat** dihitung di komputer tanpa internet memakai sudut Kemenag (Subuh 20°, Isya 18°, ihtiyath 2 menit). Hasilnya bisa berbeda 1-2 menit dari jadwal resmi.

## Ikon gaya Mac

MacWin tidak menyertakan ikon Apple, karena ikon tersebut adalah karya berhak cipta Apple. Sebagai gantinya:

1. App bawaan Windows (File Explorer, Notepad, Calculator, Settings, Terminal, Photos, dan lain-lain) memakai ikon orisinal bergaya macOS buatan MacWin.
2. App lain memakai ikonnya sendiri yang dipotong atau diletakkan di atas *squircle*.
3. Untuk ikon lain, taruh PNG di **General > Custom icons** (`%APPDATA%\MacWin\icons`) dengan nama app atau prosesnya, misalnya `Google Chrome.png` atau `chrome.png`, lalu pilih **Reload**. File `logo.png` menggantikan simbol ⌘ di menu bar.

## Shortcut

- `Ctrl+Space`: Search (bisa diganti di Settings; editor kode juga memakai kombinasi ini)
- `Ctrl+Alt+C`: Control Center
- `Ctrl+Alt+D`: sembunyikan/tampilkan Dock
- `Ctrl+Alt+Q`: keluar (taskbar Windows dikembalikan)

## Command line

```powershell
macwin.exe                    # jalankan
macwin.exe --quit             # tutup instance yang berjalan dengan rapi
macwin.exe --launchpad        # buka Launchpad
macwin.exe --search           # buka Search
macwin.exe --restore-taskbar  # darurat: munculkan lagi taskbar Windows
macwin.exe --snapshot <dir> [skala]  # render semua komponen ke PNG dengan data contoh
```

Jika MacWin dihentikan paksa (misalnya lewat Task Manager), taskbar hanya tertinggal dalam mode auto-hide.
Jalankan `macwin.exe --restore-taskbar` atau ubah lewat Settings > Personalization > Taskbar.

## Build

```powershell
cargo build --release
.\target\release\macwin.exe
```

GitHub Actions hanya jalan di dua saat: PR ke `main` menjalankan tes (`test.yml`), dan push tag seperti `v0.3.0` mem-build `macwin.exe` untuk x64 dan ARM64 lalu menerbitkan Release (`release.yml`). Push biasa tidak menjalankan apa-apa.

Catatan: build ini tidak ditandatangani, jadi Smart App Control di Windows 11 harus dalam keadaan mati.

## Struktur kode

- `src/main.rs`: App, loop pesan, aksi, semua menu dan pengaturan
- `src/menubar.rs`, `src/dock.rs`, `src/island.rs`, `src/control.rs`, `src/widgets.rs`: komponen UI
- `src/taskbar.rs`: sembunyikan/kembalikan taskbar, AppBar (cadangan ruang layar)
- `src/win.rs`: jendela layered per-piksel alpha
- `src/settings.rs`, `src/dialog.rs`, `src/menu.rs`: jendela Settings, dialog, dan menu
- `src/glass.rs`: material kaca (blur, tint, tepi)
- `src/symbols.rs`, `src/appicons.rs`, `src/hello.rs`: simbol, ikon app, dan tulisan hello (vektor)
- `src/launchpad.rs`, `src/spotlight.rs`, `src/apps.rs`: Launchpad, Search, daftar app
- `src/notify.rs`: banner dan Notification Center
- `src/preview.rs`, `src/browser.rs`: pratinjau jendela, profil browser
- `src/places.rs`, `src/locpicker.rs`: data kecamatan dan pemilih lokasi
- `src/prayer.rs`: perhitungan jadwal sholat
- `src/snapshot.rs`: render pratinjau
- `src/gfx.rs`: rendering `tiny-skia` dan teks `fontdue`
- `src/sys.rs`: thread latar untuk media, radio, kecerahan, cuaca
- `src/audio.rs`, `src/util.rs`, `src/config.rs`

## Batasan

- Menu File/Edit/View hanya mengirim shortcut standar (Ctrl+S, Ctrl+C, dan seterusnya). Menu asli tiap app tidak bisa dibaca.
- Kecerahan hanya berfungsi di layar laptop (WMI).
- Notifikasi butuh izin sekali di Windows Settings > Privacy > Notifications. Mengklik notifikasi membuka appnya, bukan percakapan atau halaman tertentu di dalamnya, dan tombol balas di banner Windows tidak tersedia.
- Pratinjau jendela yang diminimalkan hanya menampilkan ikon.
- Hanya monitor utama yang didukung.
- Cuaca diambil dari api.open-meteo.com (tanpa API key) memakai koordinat lokasi yang dipilih.

Koordinat kecamatan berasal dari paket data [geografis](https://github.com/drizki/geografis) (MIT) dan merupakan titik tengah perkiraan.

Font Inter disertakan di bawah lisensi SIL OFL 1.1 (`assets/fonts/Inter-LICENSE.txt`).
