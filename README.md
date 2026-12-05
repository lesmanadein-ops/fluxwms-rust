# FluxWMS Rust (Axum + PostgreSQL + Mobile-First UI)

Aplikasi Warehouse Management System (WMS) & Kasir (POS) berbasis **Rust (Axum + PostgreSQL)** dengan antarmuka **Mobile-First** (kartu vertikal & pencarian cepat, tanpa dropdown bawaan browser).

Dirancang untuk **hosting 100% gratis tanpa kartu kredit** menggunakan kombinasi **Render (Free Web Service)** + **Neon / Supabase (Free PostgreSQL)**, dan bisa di-*deploy* langsung dari HP tanpa PC/laptop.

## Cara Deploy Gratis dari HP (Tanpa PC)

### 1. Buat Database PostgreSQL Gratis (Neon.tech)
1. Buka **neon.tech** di browser HP lalu daftar gratis (bisa pakai akun GitHub/Google, tanpa kartu kredit).
2. Buat project baru (misal `fluxwms-db`).
3. Di dashboard project, salin **Connection String** (`DATABASE_URL`), contohnya:
   `postgresql://user:password@ep-xxxx.ap-southeast-1.aws.neon.tech/neondb?sslmode=require`

### 2. Upload Kode ke GitHub
1. Buka **github.com** di HP dan buat repositori baru (misal `fluxwms-rust`).
2. Upload semua file dari folder ini (`Cargo.toml`, `Dockerfile`, `src/main.rs`, `static/index.html`).

### 3. Deploy Backend Rust ke Render (Free Tier)
1. Buka **render.com** di browser HP lalu daftar/login dengan GitHub (tanpa kartu kredit).
2. Pilih **New +** → **Web Service** → pilih repo `fluxwms-rust`.
3. Pada **Language / Runtime**, pilih **Docker** dan pilih paket **Free ($0/month)**.
4. Di bagian **Environment Variables**, tambahkan:
   - Key: `DATABASE_URL`
   - Value: *(tempel Connection String dari Neon)*
5. Klik **Deploy Web Service**. Tunggu proses build selesai (~3–5 menit).
6. Buka URL aplikasi dari Render di Chrome HP, lalu pilih **Tambahkan ke Layar Utama** (*Add to Home Screen*) agar tampil seperti aplikasi Android.

> **Catatan Free Tier Render:** Jika tidak ada akses selama 15 menit, server gratis Render akan *sleep* dan butuh ~1 menit untuk bangun saat pertama kali dibuka lagi. Data stok tetap aman 100% karena tersimpan di database PostgreSQL Neon.

## Akun Default (Login PIN)
- **Admin**: PIN `1234` (Akses penuh: Stok, Transaksi, Kasir, Riwayat)
- **Operator Gudang**: PIN `1111` (Akses: Stok, Transaksi)
- **Kasir**: PIN `2222` (Akses: Stok, Kasir)
