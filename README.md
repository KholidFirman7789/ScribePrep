# ScribePrep

**ScribePrep menyiapkan audio video menjadi beberapa MP3 dan merapikan transkrip SRT agar siap dipakai.**

ScribePrep adalah aplikasi desktop Windows yang bekerja secara lokal. Aplikasi ini membantu menyiapkan video panjang untuk layanan transkripsi dengan memecah audionya menjadi beberapa bagian, lalu menyatukan file subtitle hasil transkripsi menjadi satu SRT dengan waktu yang tersambung.

## Masalah yang diselesaikan

Layanan transkripsi gratis dapat membatasi durasi atau jumlah file yang bisa diproses. Memotong video secara manual dan menggeser timestamp subtitle satu per satu juga mudah menimbulkan kesalahan. ScribePrep membuat bagian audio dan menghitung offset subtitle dari durasi MP3 aslinya.

## Fitur

- Memilih atau menyeret video berformat MP4, MKV, MOV, AVI, dan WEBM ke aplikasi.
- Menampilkan nama dan durasi video serta preview nama dan rentang waktu setiap part.
- Mengekstrak audio saja menjadi MP3 mono 64 kbps, dengan durasi maksimum 29 menit 50 detik per part.
- Memproses part audio secara paralel. Progress tiap part, progress keseluruhan, dan perkiraan sisa waktu ditampilkan dari laporan progress FFmpeg.
- Membatalkan ekstraksi dan membuka folder hasil.
- Menggabungkan beberapa SRT berdasarkan nomor part secara numerik.
- Menghitung offset dari total durasi MP3 part sebelumnya yang dibaca FFprobe, lalu menggeser waktu mulai dan selesai subtitle.
- Menampilkan tabel offset dan peringatan untuk part atau file yang hilang sebelum penggabungan.
- Mendukung SRT UTF-8 dengan atau tanpa BOM serta baris LF atau CRLF; nomor subtitle hasil digabungkan kembali dari 1.
- Menyediakan opsi untuk menghapus teks watermark TurboScribe yang dikenali, membuang subtitle yang menjadi kosong, dan menampilkan jumlah watermark yang dihapus.
- Menyediakan tema terang dan gelap.
- Memproses file di perangkat. Installer aplikasi menyertakan FFmpeg dan FFprobe.

## Screenshot

### Potong audio

![Tampilan mode Potong audio ScribePrep](docs/screenshot-potong-audio.png)

### Gabung SRT

![Tampilan mode Gabung SRT ScribePrep](docs/screenshot-gabung-srt.png)

## Download dan penggunaan

1. Unduh [ScribePrep v0.1.0 untuk Windows 64-bit](https://github.com/KholidFirman7789/ScribePrep/releases/download/v0.1.0/ScribePrep_0.1.0_x64-setup.exe).
2. Jalankan `ScribePrep_0.1.0_x64-setup.exe` dan ikuti petunjuk pemasangan Windows.
3. Buka ScribePrep dari Start Menu.
4. Untuk membuat MP3, pilih **Potong audio**, pilih video, periksa preview part, lalu tekan **Mulai ekstrak**.
5. Untuk menyatukan subtitle, pilih **Gabung SRT**, pilih file SRT dan MP3 part yang cocok, periksa tabel offset dan peringatannya, atur opsi watermark bila diperlukan, lalu tekan **Gabung SRT**.

Repositori ini privat. Teman yang ingin mengunduh installer dari GitHub harus lebih dulu diberi akses ke repositori. Kalau ingin membagikan installer tanpa mengundang mereka ke repo, kirim file `.exe` secara langsung lewat kanal yang kamu pilih.

File MP3 dibuat dalam folder baru di sebelah video sumber. File SRT gabungan dibuat di folder file SRT pertama yang dipilih. Aplikasi tidak mengunggah file.

## Kebutuhan

### Untuk memakai installer

- Windows 10 atau Windows 11 64-bit.
- Microsoft Edge WebView2 Runtime. Runtime ini biasanya sudah tersedia di Windows modern; jika aplikasi meminta WebView2, pasang Evergreen Runtime dari situs Microsoft.
- FFmpeg tidak perlu dipasang terpisah; FFmpeg dan FFprobe disertakan di installer.

### Untuk build dari source

- Windows 10/11 64-bit.
- Rust stable dengan target `x86_64-pc-windows-msvc`.
- Visual Studio Build Tools dengan workload **Desktop development with C++** dan Windows SDK.
- Node.js 20.19+ atau 22.12+ (Vite yang dipakai project mensyaratkan versi ini).
- WebView2 Runtime dan koneksi internet saat pertama kali menyiapkan dependency atau FFmpeg.

## Build dari source

Buka PowerShell di folder project, lalu jalankan:

```powershell
npm.cmd ci
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\prepare-ffmpeg.ps1
npm.cmd run tauri dev
```

Perintah pertama memasang dependency sesuai `package-lock.json`. Skrip FFmpeg mengunduh FFmpeg Essentials 9.1 dari Gyan, memeriksa SHA-256 arsip, lalu menaruh FFmpeg dan FFprobe di folder resource lokal. Executable tersebut sengaja tidak disimpan di Git karena ukurannya masing-masing lebih dari 100 MB. Saat resource sudah ada, skrip cukup memeriksa keberadaannya dan selesai.

Untuk membuat installer NSIS:

```powershell
npm.cmd run tauri build
```

Installer dibuat di `src-tauri/target/release/bundle/nsis/`.

## Struktur folder

```text
src/                         Antarmuka TypeScript dan CSS
src-tauri/src/               Backend Rust dan pemrosesan SRT
src-tauri/resources/         Lisensi/info FFmpeg; executable disiapkan lokal
src-tauri/icons/             Ikon aplikasi
scripts/                     Skrip persiapan FFmpeg untuk build
docs/                        Screenshot dan dokumentasi gambar
```

## Troubleshooting

- **PowerShell menolak `npm`:** gunakan `npm.cmd` seperti pada perintah di atas.
- **Rust tidak menemukan linker atau Windows SDK:** pasang Visual Studio Build Tools dengan workload **Desktop development with C++**, Windows SDK, lalu buka kembali terminal.
- **Aplikasi tidak terbuka atau meminta WebView2:** pasang Microsoft Edge WebView2 Evergreen Runtime, lalu coba lagi.
- **Skrip FFmpeg gagal mengunduh:** pastikan koneksi internet mengakses GitHub Releases. Skrip akan berhenti bila checksum arsip tidak cocok; jangan lanjutkan build dengan arsip yang tidak lolos pemeriksaan.
- **File audio atau SRT gagal diproses:** pastikan file sumber masih tersedia, tidak rusak, dan nama file part memuat nomor seperti `video_part2.mp3` atau `video_part2.srt`.
- **Folder output tidak bisa dibuat:** pastikan drive sumber memiliki ruang kosong dan izin tulis.

## Lisensi

Kode ScribePrep dilisensikan di bawah [MIT License](LICENSE). FFmpeg dan FFprobe yang disiapkan untuk installer berasal dari Gyan Essentials Build dan berlisensi GNU GPL v3; lisensi FFmpeg disimpan di `src-tauri/resources/LICENSE-FFmpeg.txt`.

## English summary

ScribePrep is a Windows desktop app that extracts long videos into parallel mono 64 kbps MP3 parts and merges transcript SRT files using offsets measured from the original MP3 durations. It can optionally remove the recognized TurboScribe watermark, shows missing-part warnings and offset previews, and processes files locally. The app source is MIT licensed; the FFmpeg Essentials binaries used in the installer are GPL v3 and are prepared separately by a checksum-verified PowerShell script.
