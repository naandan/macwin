# MacWin: tampilan macOS untuk Windows (Rust)

Satu program (`macwin.exe`) yang menambahkan:

| Komponen | Fitur |
|---|---|
| **Menu Bar** (atas) | Menu ⌘ (About, System Settings, MacWin Settings, Force Quit, Sleep/Restart/Shut Down, Lock, Log Out), nama app aktif, menu **File / Edit / View / Window / Help** yang benar-benar bekerja (mengirim shortcut standar ke app aktif), baterai, volume, Wi-Fi, Search, Control Center, jam dan tanggal. Ruang layar dicadangkan, jadi jendela maximize tidak menutupinya. |
| **Dock** (bawah) | Ikon bergaya macOS (*squircle tile*), magnifikasi, label, titik app yang berjalan, Launchpad (membuka Start), **app yang sedang berjalan ikut tampil** (karena taskbar disembunyikan), bounce saat launch, drag & drop untuk menambah app, **drag ikon untuk mengurutkan** (tarik ke atas keluar Dock untuk menghapus), menu klik kanan (Move Left/Right, Keep in Dock, Remove, Quit, Show in File Explorer, Dock Settings). **Auto-hide**: bersembunyi saat jendela menutupinya (maximize) atau app layar penuh, lalu muncul saat mouse menyentuh tepi bawah layar. |
| **Taskbar Windows** | Disembunyikan otomatis selama MacWin berjalan dan **dikembalikan saat keluar** |
| **Dynamic Island** | Berupa *notch* di tengah menu bar. Saat musik diputar menampilkan equalizer, saat volume berubah menampilkan HUD, dan saat lagu berganti menampilkan judulnya. Saat diam menampilkan cuaca dan baterai. Hover untuk membuka, lalu **geser** antar halaman: **Music** (kontrol prev/play/next), **Weather**, **Calendar**, **System** (baterai, CPU, RAM, volume). Cara geser: drag kiri/kanan, scroll mouse/touchpad, atau klik titik halaman. |
| **Control Center** | Wi-Fi, Bluetooth, Airplane, Dark Mode, Screen Mirroring, Screenshot, slider kecerahan dan volume, Now Playing, baterai, Settings |
| **Widget desktop** | Clock (analog), Calendar, Weather (Open-Meteo), Batteries, System Monitor (CPU/RAM). Bisa di-drag, klik kanan untuk Remove/Add/Kota cuaca. |

Dock, Menu Bar, dan Island otomatis bersembunyi saat ada app layar penuh.

**Gaya Liquid Glass**: Dock, Menu Bar, Control Center, widget, dan tooltip memakai material kaca seperti iOS/macOS terbaru: wallpaper di belakangnya di-blur dan dibiaskan sedikit (lensa), diberi tint, kilau di bagian atas, serta tepi specular. Blur bawaan Windows (acrylic) tidak berfungsi untuk jendela jenis ini, jadi MacWin mem-blur wallpaper sendiri. Akibatnya kaca membiaskan **wallpaper**, bukan jendela yang ada di belakangnya. Ganti wallpaper akan terdeteksi otomatis dalam ±5 detik.

## Pengaturan

Hampir semua pengaturan ada di **menu ⌘ > MacWin Settings** (atau klik kanan Dock):

- **Dock**: Magnification, Size (Small/Medium/Large), Icon Style (macOS Tiles / Windows Icons), **Automatically Hide Dock** (Smart: saat jendela menutupi Dock / Always / Never: hanya saat layar penuh), Launchpad, Running Apps, Control Center, Recycle Bin, Hide Windows Taskbar, Keep Windows Clear of Dock (hanya untuk mode Never)
- **Menu Bar**: tampil/sembunyi, persentase baterai, tanggal, detik, format 24 jam
- **Dynamic Island**: on/off
- **Widgets**: centang widget yang ingin ditampilkan, Weather City (Jakarta, Bandung, Surabaya, dan kota lain), Fahrenheit, Reset Widget Positions
- **Open Custom Icons Folder…**, **Edit Config File…**, **Reload MacWin**

Konfigurasi lengkap: `%APPDATA%\MacWin\config.toml` (misalnya koordinat cuaca kota lain lewat `latitude`/`longitude`).

## Ikon gaya Mac

MacWin tidak menyertakan ikon Apple, karena ikon tersebut adalah karya berhak cipta Apple. Sebagai gantinya:

1. Secara default, ikon Windows ditaruh di atas *tile squircle* seperti app non-native di macOS.
2. Untuk ikon Mac asli, unduh PNG dari situs ikon gratis (misalnya macosicons.com), lalu taruh di
   **⌘ > MacWin Settings > Open Custom Icons Folder…** (`%APPDATA%\MacWin\icons`).
   Beri nama file sesuai nama app di Dock atau nama prosesnya, misalnya `Google Chrome.png`, `chrome.png`, `msedge.png`, atau `explorer.png`.
   Setelah itu pilih **Reload MacWin**.

## Shortcut

- `Ctrl+Alt+C`: Control Center
- `Ctrl+Alt+D`: sembunyikan/tampilkan Dock
- `Ctrl+Alt+Q`: keluar (taskbar Windows dikembalikan)

## Command line

```powershell
macwin.exe                    # jalankan
macwin.exe --quit             # tutup instance yang berjalan dengan rapi
macwin.exe --restore-taskbar  # darurat: munculkan lagi taskbar Windows
macwin.exe --snapshot <dir>   # render semua komponen ke PNG (debug)
```

Jika MacWin dihentikan paksa (misalnya lewat Task Manager), taskbar hanya tertinggal dalam mode auto-hide.
Jalankan `macwin.exe --restore-taskbar` atau ubah lewat Settings > Personalization > Taskbar.

## Build

```powershell
cargo build --release
.\target\release\macwin.exe
```

Catatan: build ini tidak ditandatangani, jadi Smart App Control di Windows 11 harus dalam keadaan mati.

## Struktur kode

- `src/main.rs`: App, loop pesan, aksi, semua menu dan pengaturan
- `src/menubar.rs`, `src/dock.rs`, `src/island.rs`, `src/control.rs`, `src/widgets.rs`: komponen UI
- `src/taskbar.rs`: sembunyikan/kembalikan taskbar, AppBar (cadangan ruang layar)
- `src/win.rs`: jendela layered per-piksel alpha
- `src/glass.rs`: material Liquid Glass (wallpaper di-blur, tint, kilau, tepi)
- `src/gfx.rs`: rendering `tiny-skia` dan teks `fontdue`
- `src/sys.rs`: thread latar untuk media, radio, kecerahan, cuaca
- `src/audio.rs`, `src/util.rs`, `src/config.rs`

## Batasan

- Menu File/Edit/View hanya mengirim shortcut standar (Ctrl+S, Ctrl+C, dan seterusnya). Menu asli tiap app tidak bisa dibaca.
- Kecerahan hanya berfungsi di layar laptop (WMI).
- Hanya monitor utama yang didukung.
- Cuaca diambil dari api.open-meteo.com (tanpa API key) memakai koordinat kota yang dipilih.
