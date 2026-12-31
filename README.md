# Yoink

Pengunduh video ringan berbasis terminal untuk Windows, macOS, dan Linux. Ditulis dengan Rust tanpa dependensi crate, ukuran binary di Windows sekitar 0,5 MB.

- Mendukung YouTube, TikTok, Instagram, Facebook, X, dan situs lain yang dikenali [yt-dlp](https://github.com/yt-dlp/yt-dlp).
- TikTok: mengambil stream asli tanpa logo TikTok, jadi tidak ada blur atau penurunan kualitas.
- Hasilnya MP4 H.264 + AAC yang langsung bisa diputar tanpa codec tambahan. Jika situs hanya punya H.265, Yoink mengubahnya otomatis (butuh ffmpeg).
- Pilih resolusi, atau ambil audionya saja (MP3).
- File biasa (PDF, ZIP, gambar, dan sejenisnya) juga bisa.

## Pasang

Butuh [Rust](https://rustup.rs) 1.88 atau lebih baru:

```
cargo install --git https://github.com/LabibFauzi/yoink
```

Atau dari folder hasil clone: `cargo install --path .`

Mesin yt-dlp (sekitar 20-40 MB) diunduh otomatis dari GitHub saat pemakaian pertama, diperiksa SHA-256-nya, lalu disimpan di `~/.yoink/bin`. Jika yt-dlp sudah ada di PATH, itu yang dipakai.

Alat tambahan yang disarankan:

| Alat | Untuk | Windows | macOS |
|---|---|---|---|
| ffmpeg | MP3 dan YouTube resolusi tinggi | `winget install Gyan.FFmpeg` | `brew install ffmpeg` |
| Deno atau Node.js | YouTube | `winget install DenoLand.Deno` | `brew install deno` |

Di Linux, pasang lewat manajer paket. Periksa kelengkapannya dengan `yoink doctor`.

## Pakai

```
yoink                                 # menu: tempel link, pilih resolusi atau audio
yoink https://vt.tiktok.com/xxxx/     # kualitas terbaik, tanpa watermark
yoink -q 720 "https://youtu.be/xxxx"  # paling tinggi 720p
yoink -b "https://youtu.be/xxxx"      # resolusi tertinggi, codec apa pun
yoink -a "https://youtu.be/xxxx"      # audio saja (MP3)
yoink -i daftar.txt                   # banyak link dari file
yoink -l "https://youtu.be/xxxx"      # lihat format yang tersedia
yoink -c firefox https://www.instagram.com/reel/xxxx/ # konten yang butuh login
yoink update                          # perbarui mesin saat situs berubah
```

Apit link dengan tanda kutip jika mengandung `&` atau `?`. Hasil tersimpan di `Downloads/Yoink`; ubah dengan `-o`. Daftar lengkap opsi: `yoink --help`.

Jika resolusi yang diminta tidak ada, Yoink memilih yang terdekat. H.264 biasanya mentok di 1080p; untuk 1440p atau 4K pakai `-q 1440`, `-q 2160`, atau `-b` (hasilnya VP9/AV1, atau H.265 dengan `-b`). Link channel, profil, atau playlist akan mengunduh seluruh isinya.

## Batasan

- Hanya logo yang ditambahkan platform yang bisa dihindari. Watermark yang sudah menyatu di video asli, misalnya logo kreator, tetap ada.
- Jika versi bersih tidak disediakan, Yoink mengambil versi yang ada dan memberi peringatan.
- Slideshow foto TikTok dan foto Instagram belum didukung.
- Konten ber-DRM (Netflix, Spotify, dan sejenisnya) tidak bisa diunduh.

Unduh hanya konten milikmu atau yang boleh kamu simpan, dan jangan mengunggah ulang karya orang lain tanpa izin.
