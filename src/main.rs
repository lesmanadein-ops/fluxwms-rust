use axum::{
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Json},
    routing::{delete, get, post, put},
    Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{postgres::PgPoolOptions, FromRow, PgPool};
use std::env;
use tower_http::{cors::CorsLayer, services::ServeDir};
use uuid::Uuid;

#[derive(Clone)]
struct AppState {
    pool: PgPool,
}

#[derive(Serialize)]
struct StateRes {
    ok: bool,
    rev: i64,
    db: Option<Value>,
}

#[derive(Deserialize)]
struct SaveStateReq {
    base_rev: i64,
    force: Option<bool>,
    db: Value,
}

#[derive(Deserialize)]
struct MediaUploadReq {
    data_url: String,
}

#[derive(Serialize)]
struct MediaUploadRes {
    ok: bool,
    id: String,
    url: String,
}

#[derive(Serialize, FromRow)]
struct User {
    id: i64,
    name: String,
    pin: String,
    role: String,
    permissions: String,
}

#[derive(Serialize, FromRow)]
struct Sku {
    code: String,
    name: String,
    default_unit: String,
    pallet_cap: i64,
}

#[derive(Serialize, FromRow)]
struct Bin {
    code: String,
    zone: String,
    rack_depth: String,
}

#[derive(Serialize, FromRow)]
struct RackStockRow {
    id: i64,
    bin_code: String,
    zone: String,
    rack_depth: String,
    sku_code: String,
    sku_name: String,
    unit: String,
    qty: i64,
    updated_at: String,
}

#[derive(Serialize, FromRow)]
struct KasirStockRow {
    sku_code: String,
    sku_name: String,
    unit: String,
    qty: i64,
    updated_at: String,
}

#[derive(Serialize, FromRow)]
struct TxLog {
    tx_id: String,
    tx_type: String,
    ref_doc: String,
    sku_code: String,
    bin_code: String,
    unit: String,
    qty: i64,
    user_name: String,
    note: String,
    created_at: String,
}

#[derive(Deserialize)]
struct LoginReq {
    pin: String,
}

#[derive(Deserialize)]
struct StockQuery {
    q: Option<String>,
}

#[derive(Deserialize)]
struct TxItem {
    sku_code: String,
    bin_code: Option<String>,
    unit: String,
    qty: i64,
}

#[derive(Deserialize)]
struct BatchTxReq {
    tx_id: String,
    tx_type: String,
    ref_doc: String,
    user_name: String,
    note: Option<String>,
    items: Vec<TxItem>,
}

#[derive(Deserialize)]
struct KasirSaleReq {
    tx_id: String,
    user_name: String,
    note: Option<String>,
    items: Vec<TxItem>,
}

#[derive(Deserialize)]
struct UpsertSkuReq {
    code: String,
    name: String,
    default_unit: String,
    pallet_cap: i64,
}

#[derive(Deserialize)]
struct UpsertBinReq {
    code: String,
    zone: String,
    rack_depth: String,
}

#[derive(Deserialize)]
struct UpsertUserReq {
    name: String,
    pin: String,
    role: String,
    permissions: String,
}

#[derive(Serialize)]
struct ApiMsg {
    ok: bool,
    message: String,
}

#[tokio::main]
async fn main() {
    let db_url = env::var("DATABASE_URL")
        .expect("DATABASE_URL wajib diisi (contoh dari Neon/Supabase PostgreSQL)");

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .expect("Gagal koneksi ke PostgreSQL");

    init_db(&pool).await;

    let state = AppState { pool };

    let api = Router::new()
        .route("/health", get(health))
        .route("/state", get(get_wms_state).post(save_wms_state))
        .route("/media", post(upload_media))
        .route("/media/:id", get(get_media))
        .route("/login", post(login))
        .route("/skus", get(list_skus).post(upsert_sku))
        .route("/skus/:code", delete(delete_sku))
        .route("/bins", get(list_bins).post(upsert_bin))
        .route("/bins/:code", delete(delete_bin))
        .route("/stock", get(list_stock))
        .route("/kasir/stock", get(list_kasir_stock))
        .route("/transactions", get(list_transactions).post(create_batch_tx))
        .route("/kasir/sale", post(create_kasir_sale))
        .route("/users", get(list_users).post(create_user))
        .route("/users/:id", put(update_user).delete(delete_user))
        .route("/export/stock.csv", get(export_stock_csv))
        .route("/export/transactions.csv", get(export_transactions_csv));

    let app = Router::new()
        .nest("/api", api)
        .nest_service("/", ServeDir::new("static"))
        .layer(DefaultBodyLimit::max(25 * 1024 * 1024))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let port = env::var("PORT").unwrap_or_else(|_| "8080".to_string());
    let addr = format!("0.0.0.0:{}", port);
    println!("FluxWMS Rust berjalan di http://{}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn init_db(pool: &PgPool) {
    let schema = r#"
        CREATE TABLE IF NOT EXISTS wms_state (
            id INTEGER PRIMARY KEY,
            rev BIGINT NOT NULL DEFAULT 0,
            db_json TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS wms_media (
            id TEXT PRIMARY KEY,
            mime TEXT NOT NULL,
            data_base64 TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS users (
            id BIGSERIAL PRIMARY KEY,
            name TEXT NOT NULL,
            pin TEXT NOT NULL UNIQUE,
            role TEXT NOT NULL,
            permissions TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS skus (
            code TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            default_unit TEXT NOT NULL,
            pallet_cap BIGINT NOT NULL DEFAULT 1
        );
        CREATE TABLE IF NOT EXISTS bins (
            code TEXT PRIMARY KEY,
            zone TEXT NOT NULL,
            rack_depth TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS rack_stock (
            id BIGSERIAL PRIMARY KEY,
            bin_code TEXT NOT NULL,
            sku_code TEXT NOT NULL,
            unit TEXT NOT NULL,
            qty BIGINT NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL,
            UNIQUE(bin_code, sku_code, unit)
        );
        CREATE TABLE IF NOT EXISTS kasir_stock (
            sku_code TEXT PRIMARY KEY,
            unit TEXT NOT NULL,
            qty BIGINT NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS transactions (
            id BIGSERIAL PRIMARY KEY,
            tx_id TEXT NOT NULL,
            tx_type TEXT NOT NULL,
            ref_doc TEXT NOT NULL,
            sku_code TEXT NOT NULL,
            bin_code TEXT NOT NULL DEFAULT '',
            unit TEXT NOT NULL,
            qty BIGINT NOT NULL,
            user_name TEXT NOT NULL,
            note TEXT NOT NULL,
            created_at TEXT NOT NULL,
            UNIQUE(tx_id, sku_code, bin_code, unit)
        );
    "#;
    sqlx::raw_sql(schema)
        .execute(pool)
        .await
        .expect("Gagal inisialisasi skema PostgreSQL");

    let seed_skus = [
        ("PBA0001", "BALIAN Glass Still (330 ml x 12)", "KTN", 40_i64),
        ("PBA0002", "BALIAN Glass Sparkling (330 ml x 12)", "KTN", 40_i64),
        ("PBA0003", "BALIAN Glass Sparkling (750 ml x 6)", "KTN", 50_i64),
        ("PBA0004", "BALIAN Glass Still (750 ml x 6)", "KTN", 60_i64),
        ("PBA0005", "BALIAN Crate Still 330 ml (Deposit)", "PCS", 40_i64),
        ("PBA0006", "BALIAN Crate Sparkling 330 ml (Deposit)", "PCS", 48_i64),
        ("PBA0007", "BALIAN Crate Still 750 ml (Deposit)", "PCS", 60_i64),
        ("PBA0008", "BALIAN Crate Sparkling 750 ml (Deposit)", "PCS", 45_i64),
        ("PBA0009", "BALIAN Return Bottle Glass 330 ml (Deposit)", "PCS", 36_i64),
        ("PBA0248", "BALIAN Glass Still (330 ml x 20)", "CRT", 100_i64),
        ("PBA0249", "BALIAN Glass Sparkling (330 ml x 20)", "CRT", 100_i64),
        ("PBA0250", "BALIAN Glass Still (750 ml x 12)", "CRT", 80_i64),
        ("PBA0251", "BALIAN Glass Sparkling (750 ml x 12)", "CRT", 120_i64),
        ("PBA0252", "BALIAN Return Bottle Glass 750 ml (Deposit)", "PCS", 90_i64),
    ];
    for (code, name, unit, cap) in seed_skus {
        let _ = sqlx::query(
            "INSERT INTO skus (code, name, default_unit, pallet_cap) VALUES ($1, $2, $3, $4) ON CONFLICT (code) DO NOTHING",
        )
        .bind(code)
        .bind(name)
        .bind(unit)
        .bind(cap)
        .execute(pool)
        .await;
    }

    let seed_bins = [
        ("CS1-04-R01-L01-A", "CS1", "A"),
        ("CS1-04-R01-L01-B", "CS1", "B"),
        ("CS1-04-R02-L01-A", "CS1", "A"),
        ("CS1-04-R02-L01-B", "CS1", "B"),
        ("CS2-05-R01-L02-A", "CS2", "A"),
        ("CS2-05-R01-L02-B", "CS2", "B"),
        ("DRY1-01-R01-L01-A", "DRY1", "A"),
        ("DRY1-01-R01-L01-B", "DRY1", "B"),
    ];
    for (code, zone, depth) in seed_bins {
        let _ = sqlx::query(
            "INSERT INTO bins (code, zone, rack_depth) VALUES ($1, $2, $3) ON CONFLICT (code) DO NOTHING",
        )
        .bind(code)
        .bind(zone)
        .bind(depth)
        .execute(pool)
        .await;
    }

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
        .unwrap_or((0,));

    if count.0 == 0 {
        let _ = sqlx::query(
            "INSERT INTO users (name, pin, role, permissions) VALUES \
            ('Admin Gudang', '1234', 'ADMIN', 'stok,inbound,picking,outbound,kasir,master,admin'), \
            ('Operator Gudang', '1111', 'STAFF', 'stok,inbound,picking,outbound'), \
            ('Kasir Toko', '2222', 'KASIR', 'stok,kasir') \
            ON CONFLICT (pin) DO NOTHING",
        )
        .execute(pool)
        .await;
    }
}

fn decode_base64(input: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => continue,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    out
}

async fn upload_media(
    State(state): State<AppState>,
    Json(req): Json<MediaUploadReq>,
) -> Result<Json<MediaUploadRes>, (StatusCode, Json<ApiMsg>)> {
    let raw = req.data_url.trim();
    let (mime, b64) = if let Some(rest) = raw.strip_prefix("data:") {
        if let Some((head, body)) = rest.split_once(";base64,") {
            (head.to_string(), body.to_string())
        } else {
            return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: "Format media tidak valid".to_string() })));
        }
    } else {
        ("image/jpeg".to_string(), raw.to_string())
    };
    let id = format!("M-{}", Uuid::new_v4().simple());
    let now = Utc::now().to_rfc3339();
    sqlx::query("INSERT INTO wms_media (id, mime, data_base64, created_at) VALUES ($1, $2, $3, $4)")
        .bind(&id)
        .bind(&mime)
        .bind(&b64)
        .bind(&now)
        .execute(&state.pool)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(MediaUploadRes {
        ok: true,
        url: format!("/api/media/{}", id),
        id,
    }))
}

async fn get_media(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT mime, data_base64 FROM wms_media WHERE id = $1")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);

    match row {
        Some((mime, b64)) => {
            let bytes = decode_base64(&b64);
            let mut headers = HeaderMap::new();
            if let Ok(v) = mime.parse() {
                headers.insert(header::CONTENT_TYPE, v);
            }
            headers.insert(header::CACHE_CONTROL, "public, max-age=31536000".parse().unwrap());
            (StatusCode::OK, headers, bytes).into_response()
        }
        None => (StatusCode::NOT_FOUND, "Media tidak ditemukan").into_response(),
    }
}

async fn get_wms_state(State(state): State<AppState>) -> Json<StateRes> {
    let row: Option<(i64, String)> =
        sqlx::query_as("SELECT rev, db_json FROM wms_state WHERE id = 1")
            .fetch_optional(&state.pool)
            .await
            .unwrap_or(None);

    match row {
        Some((rev, raw)) => {
            let db: Option<Value> = serde_json::from_str(&raw).ok();
            Json(StateRes { ok: true, rev, db })
        }
        None => Json(StateRes {
            ok: true,
            rev: 0,
            db: None,
        }),
    }
}

async fn save_wms_state(
    State(state): State<AppState>,
    Json(req): Json<SaveStateReq>,
) -> Result<Json<StateRes>, (StatusCode, Json<ApiMsg>)> {
    let db_str = serde_json::to_string(&req.db).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            Json(ApiMsg {
                ok: false,
                message: e.to_string(),
            }),
        )
    })?;
    let now = Utc::now().to_rfc3339();

    let mut tx = state.pool.begin().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMsg {
                ok: false,
                message: e.to_string(),
            }),
        )
    })?;

    let existing: Option<(i64,)> = sqlx::query_as("SELECT rev FROM wms_state WHERE id = 1 FOR UPDATE")
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiMsg {
                    ok: false,
                    message: e.to_string(),
                }),
            )
        })?;

    let new_rev = match existing {
        None => {
            sqlx::query("INSERT INTO wms_state (id, rev, db_json, updated_at) VALUES (1, 1, $1, $2)")
                .bind(&db_str)
                .bind(&now)
                .execute(&mut *tx)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;
            1
        }
        Some((cur_rev,)) => {
            if !req.force.unwrap_or(false) && req.base_rev != cur_rev {
                return Err((
                    StatusCode::CONFLICT,
                    Json(ApiMsg {
                        ok: false,
                        message: "CONFLICT".to_string(),
                    }),
                ));
            }
            let next_rev = cur_rev + 1;
            sqlx::query("UPDATE wms_state SET rev = $1, db_json = $2, updated_at = $3 WHERE id = 1")
                .bind(next_rev)
                .bind(&db_str)
                .bind(&now)
                .execute(&mut *tx)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;
            next_rev
        }
    };

    tx.commit().await.map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMsg {
                ok: false,
                message: e.to_string(),
            }),
        )
    })?;

    Ok(Json(StateRes {
        ok: true,
        rev: new_rev,
        db: None,
    }))
}

async fn health() -> Json<ApiMsg> {
    Json(ApiMsg {
        ok: true,
        message: "FluxWMS Rust (PostgreSQL) aktif".to_string(),
    })
}

async fn login(
    State(state): State<AppState>,
    Json(payload): Json<LoginReq>,
) -> Result<Json<User>, (StatusCode, Json<ApiMsg>)> {
    let user = sqlx::query_as::<_, User>(
        "SELECT id, name, pin, role, permissions FROM users WHERE pin = $1",
    )
    .bind(payload.pin.trim())
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    match user {
        Some(u) => Ok(Json(u)),
        None => Err((StatusCode::UNAUTHORIZED, Json(ApiMsg { ok: false, message: "PIN tidak ditemukan".to_string() }))),
    }
}

async fn list_skus(State(state): State<AppState>) -> Json<Vec<Sku>> {
    let rows = sqlx::query_as::<_, Sku>(
        "SELECT code, name, default_unit, pallet_cap FROM skus ORDER BY code",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    Json(rows)
}

async fn upsert_sku(
    State(state): State<AppState>,
    Json(req): Json<UpsertSkuReq>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    let code = req.code.trim().to_uppercase();
    let name = req.name.trim().to_string();
    let unit = req.default_unit.trim().to_uppercase();
    if code.is_empty() || name.is_empty() || req.pallet_cap <= 0 {
        return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: "Kode, nama SKU, dan kapasitas pallet (>0) wajib diisi".to_string() })));
    }
    sqlx::query(
        "INSERT INTO skus (code, name, default_unit, pallet_cap) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (code) DO UPDATE SET name = EXCLUDED.name, default_unit = EXCLUDED.default_unit, pallet_cap = EXCLUDED.pallet_cap",
    )
    .bind(&code)
    .bind(&name)
    .bind(&unit)
    .bind(req.pallet_cap)
    .execute(&state.pool)
    .await
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(ApiMsg { ok: true, message: format!("SKU {} berhasil disimpan", code) }))
}

async fn delete_sku(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    sqlx::query("DELETE FROM skus WHERE code = $1")
        .bind(code.trim().to_uppercase())
        .execute(&state.pool)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;
    Ok(Json(ApiMsg { ok: true, message: "SKU dihapus".to_string() }))
}

async fn list_bins(State(state): State<AppState>) -> Json<Vec<Bin>> {
    let rows = sqlx::query_as::<_, Bin>("SELECT code, zone, rack_depth FROM bins ORDER BY code")
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default();
    Json(rows)
}

async fn upsert_bin(
    State(state): State<AppState>,
    Json(req): Json<UpsertBinReq>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    let code = req.code.trim().to_uppercase();
    let zone = req.zone.trim().to_uppercase();
    let depth = req.rack_depth.trim().to_uppercase();
    if code.is_empty() || zone.is_empty() || (depth != "A" && depth != "B") {
        return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: "Kode bin, zona, dan posisi (A/B) wajib valid".to_string() })));
    }
    sqlx::query(
        "INSERT INTO bins (code, zone, rack_depth) VALUES ($1, $2, $3) \
         ON CONFLICT (code) DO UPDATE SET zone = EXCLUDED.zone, rack_depth = EXCLUDED.rack_depth",
    )
    .bind(&code)
    .bind(&zone)
    .bind(&depth)
    .execute(&state.pool)
    .await
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(ApiMsg { ok: true, message: format!("Bin {} berhasil disimpan", code) }))
}

async fn delete_bin(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    sqlx::query("DELETE FROM bins WHERE code = $1")
        .bind(code.trim().to_uppercase())
        .execute(&state.pool)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;
    Ok(Json(ApiMsg { ok: true, message: "Bin dihapus".to_string() }))
}

async fn list_stock(
    State(state): State<AppState>,
    Query(params): Query<StockQuery>,
) -> Json<Vec<RackStockRow>> {
    let q = params.q.unwrap_or_default().trim().to_lowercase();
    let like = format!("%{}%", q);
    let rows = sqlx::query_as::<_, RackStockRow>(
        r#"
        SELECT r.id, r.bin_code, b.zone, b.rack_depth, r.sku_code, s.name AS sku_name, r.unit, r.qty, r.updated_at
        FROM rack_stock r
        JOIN bins b ON r.bin_code = b.code
        JOIN skus s ON r.sku_code = s.code
        WHERE r.qty > 0 AND (LOWER(r.sku_code) LIKE $1 OR LOWER(s.name) LIKE $1 OR LOWER(r.bin_code) LIKE $1 OR LOWER(b.zone) LIKE $1)
        ORDER BY r.bin_code, r.sku_code
        "#,
    )
    .bind(&like)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    Json(rows)
}

async fn list_kasir_stock(State(state): State<AppState>) -> Json<Vec<KasirStockRow>> {
    let rows = sqlx::query_as::<_, KasirStockRow>(
        r#"
        SELECT k.sku_code, s.name AS sku_name, k.unit, k.qty, k.updated_at
        FROM kasir_stock k
        JOIN skus s ON k.sku_code = s.code
        WHERE k.qty > 0
        ORDER BY k.sku_code
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    Json(rows)
}

async fn list_transactions(State(state): State<AppState>) -> Json<Vec<TxLog>> {
    let rows = sqlx::query_as::<_, TxLog>(
        "SELECT tx_id, tx_type, ref_doc, sku_code, bin_code, unit, qty, user_name, note, created_at FROM transactions ORDER BY id DESC LIMIT 100",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    Json(rows)
}

async fn create_batch_tx(
    State(state): State<AppState>,
    Json(req): Json<BatchTxReq>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    if req.items.is_empty() {
        return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: "Item tidak boleh kosong".to_string() })));
    }
    let tx_id = if req.tx_id.trim().is_empty() { Uuid::new_v4().to_string() } else { req.tx_id.clone() };
    let now = Utc::now().to_rfc3339();
    let note = req.note.unwrap_or_default();

    let mut db_tx = state.pool.begin().await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    let existing: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transactions WHERE tx_id = $1")
        .bind(&tx_id)
        .fetch_one(&mut *db_tx)
        .await
        .unwrap_or((0,));
    if existing.0 > 0 {
        return Ok(Json(ApiMsg { ok: true, message: "Transaksi sudah pernah tercatat (idempoten)".to_string() }));
    }

    for item in &req.items {
        if item.qty <= 0 {
            return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: "Qty harus lebih dari 0".to_string() })));
        }
        let bin = item.bin_code.clone().unwrap_or_default();

        if req.tx_type == "INBOUND" {
            sqlx::query(
                r#"
                INSERT INTO rack_stock (bin_code, sku_code, unit, qty, updated_at)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT(bin_code, sku_code, unit)
                DO UPDATE SET qty = rack_stock.qty + EXCLUDED.qty, updated_at = EXCLUDED.updated_at
                "#,
            )
            .bind(&bin).bind(&item.sku_code).bind(&item.unit).bind(item.qty).bind(&now)
            .execute(&mut *db_tx)
            .await
            .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;
        } else {
            let current: Option<(i64,)> = sqlx::query_as(
                "SELECT qty FROM rack_stock WHERE bin_code = $1 AND sku_code = $2 AND unit = $3",
            )
            .bind(&bin).bind(&item.sku_code).bind(&item.unit)
            .fetch_optional(&mut *db_tx)
            .await
            .unwrap_or(None);

            let avail = current.map(|c| c.0).unwrap_or(0);
            if avail < item.qty {
                return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: format!("Stok {} ({}) di {} tidak cukup (tersedia: {})", item.sku_code, item.unit, bin, avail) })));
            }

            sqlx::query("UPDATE rack_stock SET qty = qty - $1, updated_at = $2 WHERE bin_code = $3 AND sku_code = $4 AND unit = $5")
                .bind(item.qty).bind(&now).bind(&bin).bind(&item.sku_code).bind(&item.unit)
                .execute(&mut *db_tx)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

            if req.tx_type == "KASIR_TRANSFER" {
                sqlx::query(
                    r#"
                    INSERT INTO kasir_stock (sku_code, unit, qty, updated_at)
                    VALUES ($1, $2, $3, $4)
                    ON CONFLICT(sku_code)
                    DO UPDATE SET qty = kasir_stock.qty + EXCLUDED.qty, unit = EXCLUDED.unit, updated_at = EXCLUDED.updated_at
                    "#,
                )
                .bind(&item.sku_code).bind(&item.unit).bind(item.qty).bind(&now)
                .execute(&mut *db_tx)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;
            }
        }

        sqlx::query(
            "INSERT INTO transactions (tx_id, tx_type, ref_doc, sku_code, bin_code, unit, qty, user_name, note, created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(&tx_id).bind(&req.tx_type).bind(&req.ref_doc).bind(&item.sku_code).bind(&bin).bind(&item.unit).bind(item.qty).bind(&req.user_name).bind(&note).bind(&now)
        .execute(&mut *db_tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;
    }

    db_tx.commit().await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(ApiMsg { ok: true, message: format!("{} item transaksi berhasil disimpan", req.items.len()) }))
}

async fn create_kasir_sale(
    State(state): State<AppState>,
    Json(req): Json<KasirSaleReq>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    if req.items.is_empty() {
        return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: "Keranjang kasir kosong".to_string() })));
    }
    let tx_id = if req.tx_id.trim().is_empty() { Uuid::new_v4().to_string() } else { req.tx_id.clone() };
    let now = Utc::now().to_rfc3339();
    let note = req.note.unwrap_or_default();

    let mut db_tx = state.pool.begin().await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    let existing: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transactions WHERE tx_id = $1")
        .bind(&tx_id)
        .fetch_one(&mut *db_tx)
        .await
        .unwrap_or((0,));
    if existing.0 > 0 {
        return Ok(Json(ApiMsg { ok: true, message: "Penjualan sudah tercatat".to_string() }));
    }

    for item in &req.items {
        let current: Option<(i64,)> = sqlx::query_as("SELECT qty FROM kasir_stock WHERE sku_code = $1")
            .bind(&item.sku_code)
            .fetch_optional(&mut *db_tx)
            .await
            .unwrap_or(None);

        let avail = current.map(|c| c.0).unwrap_or(0);
        if avail < item.qty {
            return Err((StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: format!("Stok Kasir {} tidak cukup (tersedia: {})", item.sku_code, avail) })));
        }

        sqlx::query("UPDATE kasir_stock SET qty = qty - $1, updated_at = $2 WHERE sku_code = $3")
            .bind(item.qty).bind(&now).bind(&item.sku_code)
            .execute(&mut *db_tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

        sqlx::query(
            "INSERT INTO transactions (tx_id, tx_type, ref_doc, sku_code, bin_code, unit, qty, user_name, note, created_at) VALUES ($1, 'KASIR_SALE', 'POS', $2, 'KASIR', $3, $4, $5, $6, $7)",
        )
        .bind(&tx_id).bind(&item.sku_code).bind(&item.unit).bind(item.qty).bind(&req.user_name).bind(&note).bind(&now)
        .execute(&mut *db_tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;
    }

    db_tx.commit().await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(ApiMsg { ok: true, message: "Penjualan Kasir berhasil".to_string() }))
}

async fn list_users(State(state): State<AppState>) -> Json<Vec<User>> {
    let rows = sqlx::query_as::<_, User>("SELECT id, name, pin, role, permissions FROM users ORDER BY id")
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default();
    Json(rows)
}

async fn create_user(
    State(state): State<AppState>,
    Json(req): Json<UpsertUserReq>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    sqlx::query("INSERT INTO users (name, pin, role, permissions) VALUES ($1, $2, $3, $4)")
        .bind(req.name.trim()).bind(req.pin.trim()).bind(req.role.trim().to_uppercase()).bind(req.permissions.trim())
        .execute(&state.pool)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(ApiMsg { ok: true, message: "User berhasil ditambahkan".to_string() }))
}

async fn update_user(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<UpsertUserReq>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    sqlx::query("UPDATE users SET name = $1, pin = $2, role = $3, permissions = $4 WHERE id = $5")
        .bind(req.name.trim()).bind(req.pin.trim()).bind(req.role.trim().to_uppercase()).bind(req.permissions.trim()).bind(id)
        .execute(&state.pool)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(ApiMsg { ok: true, message: "User berhasil diperbarui".to_string() }))
}

async fn delete_user(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<ApiMsg>, (StatusCode, Json<ApiMsg>)> {
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&state.pool)
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, Json(ApiMsg { ok: false, message: e.to_string() })))?;

    Ok(Json(ApiMsg { ok: true, message: "User dihapus".to_string() }))
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

async fn export_stock_csv(State(state): State<AppState>) -> impl IntoResponse {
    let rows = sqlx::query_as::<_, RackStockRow>(
        r#"
        SELECT r.id, r.bin_code, b.zone, b.rack_depth, r.sku_code, s.name AS sku_name, r.unit, r.qty, r.updated_at
        FROM rack_stock r
        JOIN bins b ON r.bin_code = b.code
        JOIN skus s ON r.sku_code = s.code
        WHERE r.qty > 0
        ORDER BY r.bin_code, r.sku_code
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    let mut out = String::from("Bin,Zona,Posisi,SKU,Nama_Barang,Unit,Qty,Updated_At\n");
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{}\n",
            csv_escape(&r.bin_code), csv_escape(&r.zone), csv_escape(&r.rack_depth),
            csv_escape(&r.sku_code), csv_escape(&r.sku_name), csv_escape(&r.unit),
            r.qty, csv_escape(&r.updated_at)
        ));
    }

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, "text/csv; charset=utf-8".parse().unwrap());
    headers.insert(header::CONTENT_DISPOSITION, "attachment; filename=\"stok-gudang.csv\"".parse().unwrap());
    (headers, out)
}

async fn export_transactions_csv(State(state): State<AppState>) -> impl IntoResponse {
    let rows = sqlx::query_as::<_, TxLog>(
        "SELECT tx_id, tx_type, ref_doc, sku_code, bin_code, unit, qty, user_name, note, created_at FROM transactions ORDER BY id DESC LIMIT 1000",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();

    let mut out = String::from("Created_At,Tx_Type,Ref_Doc,SKU,Bin,Unit,Qty,User,Note,Tx_ID\n");
    for r in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\n",
            csv_escape(&r.created_at), csv_escape(&r.tx_type), csv_escape(&r.ref_doc),
            csv_escape(&r.sku_code), csv_escape(&r.bin_code), csv_escape(&r.unit),
            r.qty, csv_escape(&r.user_name), csv_escape(&r.note), csv_escape(&r.tx_id)
        ));
    }

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, "text/csv; charset=utf-8".parse().unwrap());
    headers.insert(header::CONTENT_DISPOSITION, "attachment; filename=\"riwayat-transaksi.csv\"".parse().unwrap());
    (headers, out)
}
