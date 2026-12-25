# MacWin: dock, menu bar, dan notch untuk Windows (Rust)

## Pasang

1. Unduh `MacWin-x64.zip` (atau `MacWin-arm64.zip` untuk PC ARM) dari halaman [Releases](https://github.com/naandan/macwin/releases).
2. Ekstrak ke folder tetap, lalu jalankan `macwin.exe`. Tidak perlu instalasi maupun hak admin.

Butuh Windows 10 atau 11. `macwin.exe` belum ditandatangani secara digital, jadi SmartScreen bisa menampilkan "Windows protected your PC" (klik **More info > Run anyway**) dan Smart App Control bisa memblokirnya. Untuk memastikan file-nya asli, cocokkan hasil `Get-FileHash MacWin-x64.zip` dengan `SHA256SUMS.txt` di halaman yang sama. Jangan matikan Defender.

**Menghapus**: matikan General > Open at login, keluar dengan `Ctrl+Alt+Q`, lalu hapus foldernya dan `%APPDATA%\MacWin`.

## Fitur

Satu program (`macwin.exe`) yang menambahkan:

| Komponen | Fitur |
|---|---|
| **Menu Bar** (atas) | Menu ⌘ (About This PC, System Settings, MacWin Settings, Force Quit, Sleep/Restart/Shut Down, Lock, Log Out), nama app aktif, menu **File / Edit / View / Window / Help** yang benar-benar bekerja (mengirim shortcut standar ke app aktif), kecepatan internet, baterai, volume, Wi-Fi, Search, Control Center, jam dan tanggal. Ruang layar dicadangkan, jadi jendela maximize tidak menutupinya. Warnanya mengikuti tema terang/gelap Windows. |
| **Dock** (bawah) | Tiga gaya (Floating, Attached, Full Width), ikon bergaya macOS, magnifikasi, label, titik app yang berjalan, tombol Apps, **app yang sedang berjalan ikut tampil** (karena taskbar disembunyikan), bounce saat launch, **animasi genie** saat jendela di-minimize dan dibuka lagi (bisa diganti Scale atau dimatikan), drag & drop untuk menambah app, **drag ikon untuk mengurutkan** (tarik ke atas keluar Dock untuk menghapus), menu klik kanan (Move Left/Right, Keep in Dock, Remove, Quit, Show in File Explorer, Dock Settings). **Pratinjau jendela**: diamkan mouse di atas app yang berjalan untuk melihat isi jendelanya, lalu klik untuk membuka atau × untuk menutup. **Multi profil browser**: tiap profil Chrome/Edge/Brave dan tiap web app punya ikon sendiri dengan badge foto profil; klik kanan > Open Profile untuk membuka profil lain. **Auto-hide**: bersembunyi saat jendela menutupinya (maximize) atau app layar penuh, lalu muncul saat mouse menyentuh tepi bawah layar. |
| **Taskbar Windows** | Disembunyikan otomatis selama MacWin berjalan dan **dikembalikan saat keluar** |
| **Notch** | Dua gaya: **Attached** (menempel di tepi atas seperti MacBook) atau **Floating** (pil mengambang), berbahan **hitam** (seperti notch asli) atau **kaca**. Menyapa dengan tulisan tangan **hello** saat mulai. Saat diam bergantian menampilkan cuaca beserta nama lokasinya, baterai, sholat berikutnya, serta CPU, memori, dan kecepatan unduh; saat ada musik atau timer, itu yang tampil. Memberi tahu perubahan volume, lagu, pengisian daya, baterai lemah, Wi-Fi, Bluetooth, Caps Lock, dan waktu sholat (10 menit sebelumnya dan saat masuk). Hover untuk membuka delapan halaman: **Home**, **Music** (dengan bilah posisi yang bisa digeser), **Weather** (per jam), **Prayer**, **Timer**, **Shelf** (taruh file sementara, lalu tarik ke app lain), **Calendar**, **System**. |
| **Apps** | Semua app terpasang dalam kisi layar penuh. Ketik untuk mencari, urutkan menurut nama, paling sering dipakai, atau susunan sendiri (drag). App sistem bisa disembunyikan sekaligus, app lain satu per satu lewat klik kanan. Tarik ke bawah untuk menaruhnya di Dock. |
| **Search** | `Ctrl+Space` atau ikon kaca pembesar: app, file, halaman Settings, perintah (Shut Down, Sleep, dan lain-lain), kalkulator, **kurs** (`100 usd to idr`), **riwayat clipboard** (ketik `clip`), dan pencarian web. |
| **Mission Control** | `Win+Tab` atau `Ctrl+Alt+↑`: semua jendela yang terbuka tampil berdampingan dengan isi aslinya, dan desktop virtual di atasnya. Klik atau pakai tombol panah untuk memilih, klik tengah untuk menutup jendela. |
| **Quick Look** | Pilih file di File Explorer atau desktop, lalu tekan `Spasi`: foto, halaman pertama PDF, dan teks langsung terlihat tanpa membuka app. Video dan dokumen Office tampil sebagai gambar mini kalau Windows punya. Tombol panah pindah ke file berikutnya. |
| **Hot Corners** | Sudut layar bisa membuka Mission Control, menampilkan desktop, membuka Apps, atau mengunci layar. Diatur di Settings > Windows & Corners. |
| **Alt+Tab** | Tetap memakai Alt+Tab bawaan Windows. Kalau mau, versi gaya Mac (satu ikon per app) bisa dinyalakan di Settings. |
| **Notifikasi** | Banner bergaya macOS di kanan atas menggantikan banner Windows, Notification Center di balik jam, dan Do Not Disturb. |
| **Control Center** | Wi-Fi, Bluetooth, Airplane, Dark Mode, Screen Mirroring, Screenshot, **kecerahan tiap layar** (laptop, dan monitor HDMI/DisplayPort yang mendukung DDC/CI), volume, Now Playing, baterai, Settings |
| **Sound** | Klik ikon speaker di menu bar: volume, mute, nama perangkat suara, serta jalan pintas ke volume per app dan setelan suara Windows. Saat volume diubah lewat keyboard, indikator muncul di notch, atau di bawah layar kalau notch tidak tersedia. |
| **Background Apps** | Tanda panah di menu bar: ikon app yang berjalan di latar belakang, seperti di sebelah kanan taskbar Windows. Klik, klik dua kali, dan klik kanan bekerja seperti aslinya. |
| **Widget desktop** | Clock (analog), Calendar, Weather (Open-Meteo), Batteries, System Monitor (CPU/RAM), Prayer Times (jadwal sholat), Now Playing (musik), Photos (foto acak dari folder Pictures), Notes. Drag untuk memindahkan (menempel ke **grid** dan tidak saling menimpa, bisa dimatikan), **drag sudut kanan bawah untuk mengubah ukuran** (rasio tetap), klik kanan untuk Remove/Add/Location. |
| **Dialog & menu** | Menu, konfirmasi Shut Down/Restart/Log Out (hitung mundur 60 detik, Enter/Esc), Empty Recycle Bin, dan About This PC digambar sendiri bergaya macOS. |

Dock, Menu Bar, dan Notch otomatis bersembunyi saat ada app layar penuh.

**Material kaca**: wallpaper di belakang tiap panel di-blur dan diberi tint terang atau gelap sesuai tema. Blur bawaan Windows (acrylic) tidak berfungsi untuk jendela jenis ini, jadi MacWin mem-blur wallpaper sendiri. Akibatnya kaca menampilkan **wallpaper**, bukan jendela yang ada di belakangnya. Ganti wallpaper terdeteksi otomatis dalam ±5 detik.

## Pengaturan

Buka **menu ⌘ > MacWin Settings…** (atau tombol Settings di Control Center). Semua perubahan langsung terlihat:

- **General**: tema (Auto/Light/Dark), warna aksen, font, **lokasi**, vibrancy, bayangan, blur dan opacity menu, **Open at login**, taskbar Windows, ikon custom, file config
- **Dock**: gaya, efek minimize, gaya ikon, ukuran, magnifikasi, jarak ikon, radius sudut, blur, opacity, auto-hide, isi Dock
- **Menu Bar**: tinggi, blur, opacity, item yang tampil, format jam
- **Control Center**: blur, opacity, modul yang tampil
- **Notch**: gaya, bahan (hitam/kaca), lebar, isi, pemberitahuan, sapaan hello (dengan tombol pratinjau)
- **Apps & Search**: urutan, app sistem, ukuran ikon, shortcut (Ctrl+Space, Alt+Space, atau mati), cari file, riwayat clipboard, cari web
- **Windows & Corners**: Mission Control, Alt+Tab gaya Mac, Quick Look, Hot Corners
- **Notifications**: nyala/mati, sembunyikan banner Windows, lama tampil, Do Not Disturb, izin
- **Widgets**: ukuran, blur, opacity, grid, rapikan semua, widget yang tampil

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
- `Win+Tab` atau `Ctrl+Alt+↑`: Mission Control
- `Spasi` di File Explorer: Quick Look
- `Ctrl+Alt+C`: Control Center
- `Ctrl+Alt+D`: sembunyikan/tampilkan Dock
- `Ctrl+Alt+Q`: keluar (taskbar Windows dikembalikan)
- Slider di Control Center, Sound, dan Settings: `←` `→` menggeser, `↑` `↓` atau `Tab` pindah slider (di Sound, `↑` `↓` ikut mengubah volume), `Esc` menutup

## Command line

```powershell
macwin.exe                    # jalankan
macwin.exe --quit             # tutup instance yang berjalan dengan rapi
macwin.exe --launchpad        # buka Apps
macwin.exe --search           # buka Search
macwin.exe --mission          # buka Mission Control
macwin.exe --login on|off     # Open at login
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

GitHub Actions hanya jalan di dua saat: PR ke `main` menjalankan tes (`test.yml`), dan merge ke `main` menerbitkan rilis (`release.yml`) kalau `version` di `Cargo.toml` belum pernah dirilis: build x64 dan ARM64, tag, dan Release dibuat otomatis. Kalau versinya tidak berubah, tidak ada yang di-build.

## Struktur kode

- `src/main.rs`: App, loop pesan, aksi, semua menu dan pengaturan
- `src/menubar.rs`, `src/dock.rs`, `src/island.rs`, `src/control.rs`, `src/widgets.rs`: komponen UI
- `src/taskbar.rs`: sembunyikan/kembalikan taskbar, AppBar (cadangan ruang layar)
- `src/win.rs`: jendela layered per-piksel alpha
- `src/settings.rs`, `src/dialog.rs`, `src/menu.rs`: jendela Settings, dialog, dan menu
- `src/glass.rs`: material kaca (blur, tint, tepi)
- `src/symbols.rs`, `src/appicons.rs`, `src/hello.rs`: simbol, ikon app, dan tulisan hello (vektor)
- `src/launchpad.rs`, `src/spotlight.rs`, `src/apps.rs`: Apps, Search, daftar app
- `src/notify.rs`: banner dan Notification Center
- `src/preview.rs`, `src/browser.rs`: pratinjau jendela, profil browser
- `src/places.rs`, `src/locpicker.rs`: data kecamatan dan pemilih lokasi
- `src/prayer.rs`: perhitungan jadwal sholat
- `src/snapshot.rs`: render pratinjau
- `src/gfx.rs`: rendering `tiny-skia` dan teks `fontdue`
- `src/sys.rs`: thread latar untuk media, radio, cuaca
- `src/bright.rs`, `src/wmi.rs`: kecerahan monitor (DDC/CI) dan layar laptop (WMI)
- `src/meter.rs`: CPU, memori, kecepatan internet, ruang disk
- `src/genie.rs`: animasi minimize ke Dock
- `src/mission.rs`, `src/switcher.rs`, `src/layer.rs`: Mission Control, Alt+Tab gaya Mac, gambar jendela langsung
- `src/look.rs`, `src/keys.rs`: Quick Look, shortcut yang dipegang Windows
- `src/clip.rs`, `src/rates.rs`: riwayat clipboard dan kurs untuk Search
- `src/tray.rs`: ikon app latar belakang
- `src/panel.rs`, `src/osd.rs`: panel Sound dan Background Apps, indikator volume
- `src/http.rs`: unduh cuaca
- `src/store.rs`: penyesuaian untuk versi Microsoft Store (MSIX)
- `packaging/`: paket MSIX, dan teks untuk Store
- `src/audio.rs`, `src/util.rs`, `src/config.rs`

## Batasan

- Menu File/Edit/View hanya mengirim shortcut standar (Ctrl+S, Ctrl+C, dan seterusnya). Menu asli tiap app tidak bisa dibaca.
- Kecerahan monitor eksternal butuh DDC/CI, yang di sebagian monitor harus diaktifkan dulu di menu monitornya. TV, dan sebagian dock USB atau adaptor, tidak mendukungnya.
- Notifikasi butuh izin sekali di Windows Settings > Privacy > Notifications. Mengklik notifikasi membuka appnya, bukan percakapan atau halaman tertentu di dalamnya, dan tombol balas di banner Windows tidak tersedia.
- Pratinjau jendela yang diminimalkan hanya menampilkan ikon.
- Hanya monitor utama yang didukung.
- Mission Control hanya menampilkan jendela di desktop virtual yang sedang aktif, tanpa yang diminimalkan.
- Selama jendela app yang berjalan sebagai administrator di depan, `Win+Tab` tetap membuka tampilan bawaan Windows.
- Folder widget Photos bisa diganti lewat `photos` di file config.
- Cuaca diambil dari api.open-meteo.com (tanpa API key) memakai koordinat lokasi yang dipilih.

## Privasi

MacWin tidak punya akun, iklan, atau pelacakan. Yang keluar dari PC hanya:

- koordinat lokasi yang dipilih, ke api.open-meteo.com, untuk cuaca;
- permintaan kurs harian ke open.er-api.com, hanya setelah kamu mengetik mata uang di Search (jumlahnya tidak ikut terkirim);
- kata yang dicari, ke Google, hanya saat kamu memilih "Search the web" di Search.

Notifikasi, daftar app, dan pengaturan hanya dibaca dan disimpan di PC. Selengkapnya: [PRIVACY.md](PRIVACY.md).

## Lisensi

MacWin berlisensi [MIT](LICENSE). Komponen pihak ketiga tercantum di [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt), antara lain:

- Font Inter: SIL OFL 1.1 (`assets/fonts/Inter-LICENSE.txt`).
- Koordinat kecamatan: [geografis](https://github.com/drizki/geografis) (MIT), sebagian dari © kontributor OpenStreetMap. Titik tengah perkiraan; pembuatnya meminta datanya tidak diperjualbelikan.
- Cuaca: [Open-Meteo.com](https://open-meteo.com) (CC BY 4.0), layanan gratisnya untuk pemakaian nonkomersial.
- Kurs: [Rates By Exchange Rate API](https://www.exchangerate-api.com).

MacWin adalah proyek independen, tidak berafiliasi dengan atau didukung oleh Apple maupun Microsoft. macOS adalah merek Apple Inc.; Windows adalah merek Microsoft Corporation.
