use crate::db;
use crate::services::{compression, extraction};
use base64::{engine::general_purpose, Engine as _};
use reqwest::header::{CONTENT_TYPE, AUTHORIZATION};
use reqwest::multipart;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;
use sysinfo::System;
use tauri::{command, AppHandle};
use uuid::Uuid;

#[derive(Serialize, Deserialize, Debug)]
pub struct SyncResult {
    pub success: bool,
    pub message: String,
    pub file_size: Option<u64>,
    pub checksum: Option<String>,
    pub version_id: Option<String>,
    pub duration_ms: Option<u64>,
    pub cloud_game_id: Option<String>,
    pub device_id: Option<String>,
    pub skipped: bool,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct AuthConfig {
    pub url: String,
    pub key: String,
    pub token: String,
    pub user_id: String,
}

// Helper types for Supabase responses
#[derive(Deserialize)]
struct CloudGame {
    id: String,
}

#[derive(Deserialize)]
struct CloudChecksum {
    checksum: String,
}

#[derive(Deserialize)]
struct CloudDevice {
    id: String,
}

#[command]
pub async fn sync_game(
    app: AppHandle,
    game_id: String,
    auth: AuthConfig,
) -> Result<SyncResult, String> {
    let start_time = std::time::Instant::now();
    let conn = db::get_connection(&app).map_err(|e| e.to_string())?;

    // 1. Get Game Details
    let (name, slug, local_path, sync_enabled, cover_url): (String, String, String, bool, Option<String>) = conn
        .query_row(
            "SELECT name, slug, local_path, sync_enabled, cover_url FROM games_cache WHERE id = ?1",
            [&game_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get::<_, i32>(3)? != 0, row.get(4)?)),
        )
        .map_err(|e| format!("Game not found: {}", e))?;

    if !sync_enabled {
        return Err("Sync is disabled for this game".to_string());
    }

    let src_path = Path::new(&local_path);
    if !src_path.exists() {
        return Err(format!("Local path does not exist: {}", local_path));
    }

    // 2. Compress
    let file_content = compression::compress_path(src_path).map_err(|e| e.to_string())?;
    let checksum = hex::encode(Sha256::digest(&file_content));
    let file_size = file_content.len() as u64;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|error| error.to_string())?;
    let headers = construct_headers(&auth.key, &auth.token);

    // 4. Ensure Device Exists (Register Device)
    // FIX: Get REAL persistent machine ID from system.rs Logic
    let machine_id = crate::commands::system::get_or_create_device_id(&app)
        .map_err(|e| format!("Failed to get valid machine ID: {}", e))?;
        
    let hostname = System::host_name().unwrap_or("Unknown PC".to_string());

    let device_id = ensure_device(&client, &auth, &machine_id, &hostname).await?;

    // 5. Ensure Cloud Game Exists
    let cloud_game_id = ensure_cloud_game(&client, &auth, &name, &slug, cover_url.as_deref()).await?;

    // 6. Upsert Game Path
    upsert_game_path(&client, &auth, &cloud_game_id, &device_id, &local_path, true).await?;

    // 7. Check Latest Checksum
    let latest_checksum = get_latest_checksum(&client, &auth, &cloud_game_id).await?;
    
    if let Some(latest) = latest_checksum {
        if latest == checksum {
            return Ok(SyncResult {
                success: true,
                message: "Content unchanged, sync skipped".to_string(),
                file_size: Some(file_size),
                checksum: Some(checksum),
                version_id: None,
                duration_ms: Some(start_time.elapsed().as_millis() as u64),
                cloud_game_id: Some(cloud_game_id),
                device_id: Some(device_id),
                skipped: true,
            });
        }
    }

    // 8. Upload File
    let version_id = Uuid::new_v4().to_string();
    let storage_path = format!("{}/{}/{}.zip", auth.user_id, slug, version_id);

    let part = multipart::Part::bytes(file_content)
        .file_name(format!("{}.zip", version_id))
        .mime_str("application/zip")
        .map_err(|e| e.to_string())?;

    let form = multipart::Form::new().part("", part);

    let upload_res = client
        .post(format!("{}/storage/v1/object/saves/{}", auth.url, storage_path))
        .headers(headers.clone()) // Headers need to be cloned or reconstructed
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("Upload request failed: {}", e))?;

    if !upload_res.status().is_success() {
        let err_text = upload_res.text().await.unwrap_or_default();
        return Err(format!("Upload failed: {}", err_text));
    }

    // 9. Create Save Version Record
    create_save_version(&client, &auth, &version_id, &cloud_game_id, &device_id, &storage_path, file_size, &checksum).await?;

    Ok(SyncResult {
        success: true,
        message: "Sync successful".to_string(),
        file_size: Some(file_size),
        checksum: Some(checksum),
        version_id: Some(version_id),
        duration_ms: Some(start_time.elapsed().as_millis() as u64),
        cloud_game_id: Some(cloud_game_id),
        device_id: Some(device_id),
        skipped: false,
    })
}

// --- Helper Functions ---

fn construct_headers(key: &str, token: &str) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("apikey", key.parse().unwrap());
    headers.insert(AUTHORIZATION, format!("Bearer {}", token).parse().unwrap());
    headers
}

async fn ensure_device(client: &reqwest::Client, auth: &AuthConfig, machine_id: &str, device_name: &str) -> Result<String, String> {
    // Try to find device by MACHINE ID (not name)
    let url = format!("{}/rest/v1/devices?user_id=eq.{}&machine_id=eq.{}&select=id", auth.url, auth.user_id, machine_id);
    let res = client.get(&url).headers(construct_headers(&auth.key, &auth.token)).send().await.map_err(|e| e.to_string())?;
    
    let devices: Vec<CloudDevice> = res.json().await.map_err(|e| e.to_string())?;
    if let Some(d) = devices.first() {
        return Ok(d.id.clone());
    }

    // Create device (UPSERT technically matches devices.ts, but here check-then-create is fine for now if no race condition)
    // Actually, to fully match devices.ts, we should UPSERT to handle name changes.
    // Using POST with Prefer: resolution=merge-duplicates on user_id, machine_id constraint
    
    let create_url = format!("{}/rest/v1/devices?on_conflict=user_id,machine_id", auth.url);
    let body = serde_json::json!({
        "user_id": auth.user_id,
        "machine_id": machine_id,
        "name": device_name,
        "os": std::env::consts::OS
    });

    let res = client.post(&create_url)
        .headers(construct_headers(&auth.key, &auth.token))
        .header("Prefer", "return=representation,resolution=merge-duplicates") // Ensure this matches constraint
        .header(CONTENT_TYPE, "application/json")
        .json(&body)
        .send().await.map_err(|e| e.to_string())?;

    let created: Vec<CloudDevice> = res.json().await.map_err(|e| format!("Failed to parse created device: {}", e))?;
    created.first().map(|d| d.id.clone()).ok_or("Failed to create device".to_string())
}

async fn ensure_cloud_game(client: &reqwest::Client, auth: &AuthConfig, name: &str, slug: &str, cover_url: Option<&str>) -> Result<String, String> {
    let url = format!("{}/rest/v1/games?user_id=eq.{}&slug=eq.{}&select=id", auth.url, auth.user_id, slug);
    let res = client.get(&url).headers(construct_headers(&auth.key, &auth.token)).send().await.map_err(|e| e.to_string())?;
    
    let games: Vec<CloudGame> = res.json().await.map_err(|e| e.to_string())?;
    if let Some(g) = games.first() {
        return Ok(g.id.clone());
    }

    // Create game
    let create_url = format!("{}/rest/v1/games?on_conflict=user_id,slug", auth.url);
    let body = serde_json::json!({
        "user_id": auth.user_id,
        "name": name,
        "slug": slug,
        "cover_url": cover_url
    });

    let res = client.post(&create_url)
        .headers(construct_headers(&auth.key, &auth.token))
        .header("Prefer", "return=representation,resolution=merge-duplicates")
        .header(CONTENT_TYPE, "application/json")
        .json(&body)
        .send().await.map_err(|e| e.to_string())?;

    let created: Vec<CloudGame> = res.json().await.map_err(|e| e.to_string())?;
    created.first().map(|g| g.id.clone()).ok_or("Failed to create cloud game".to_string())
}

async fn upsert_game_path(client: &reqwest::Client, auth: &AuthConfig, cloud_game_id: &str, device_id: &str, local_path: &str, sync_enabled: bool) -> Result<(), String> {
    let url = format!("{}/rest/v1/game_paths?on_conflict=game_id,device_id", auth.url);
    let body = serde_json::json!({
        "game_id": cloud_game_id,
        "device_id": device_id,
        "local_path": local_path,
        "sync_enabled": sync_enabled
    });

    let res = client.post(&url)
        .headers(construct_headers(&auth.key, &auth.token))
        .header("Prefer", "resolution=merge-duplicates")
        .header(CONTENT_TYPE, "application/json")
        .json(&body)
        .send().await.map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Failed to upsert game path: {}", res.status()));
    }
    Ok(())
}

async fn get_latest_checksum(client: &reqwest::Client, auth: &AuthConfig, cloud_game_id: &str) -> Result<Option<String>, String> {
    let url = format!("{}/rest/v1/save_versions?game_id=eq.{}&is_latest=eq.true&select=checksum", auth.url, cloud_game_id);
    let res = client.get(&url).headers(construct_headers(&auth.key, &auth.token)).send().await.map_err(|e| e.to_string())?;
    
    let versions: Vec<CloudChecksum> = res.json().await.map_err(|e| e.to_string())?;
    Ok(versions.first().map(|v| v.checksum.clone()))
}

async fn create_save_version(client: &reqwest::Client, auth: &AuthConfig, id: &str, game_id: &str, device_id: &str, file_path: &str, file_size: u64, checksum: &str) -> Result<(), String> {
    // The database trigger switches the latest flag in the same transaction.
    let create_url = format!("{}/rest/v1/save_versions", auth.url);
    let body = serde_json::json!({
        "id": id,
        "game_id": game_id,
        "device_id": device_id,
        "file_path": file_path,
        "file_size": file_size,
        "checksum": checksum,
        "is_latest": true
    });

    let res = client.post(&create_url)
        .headers(construct_headers(&auth.key, &auth.token))
        .header(CONTENT_TYPE, "application/json")
        .json(&body)
        .send().await.map_err(|e| e.to_string())?;

    if !res.status().is_success() {
        return Err(format!("Failed to create save version: {}", res.status()));
    }
    Ok(())
}


#[command]
pub fn restore_game(app: AppHandle, game_id: String, base64_data: String) -> Result<bool, String> {
    let conn = db::get_connection(&app).map_err(|e| e.to_string())?;

    let local_path: String = conn
        .query_row("SELECT local_path FROM games_cache WHERE id = ?1", [game_id], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    let bytes = general_purpose::STANDARD
        .decode(base64_data)
        .map_err(|e| e.to_string())?;
    extraction::restore_zip(&bytes, Path::new(&local_path)).map_err(|e| e.to_string())?;

    Ok(true)
}

#[command]
pub fn queue_auto_backup(app: AppHandle, user_id: String, game_id: String) -> Result<i64, String> {
    let mut conn = db::get_connection(&app).map_err(|error| error.to_string())?;
    let transaction = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| error.to_string())?;
    transaction
        .execute(
            "DELETE FROM sync_queue WHERE user_id = ?1 AND game_id = ?2 AND action = 'upload'",
            [&user_id, &game_id],
        )
        .map_err(|error| error.to_string())?;
    transaction
        .execute(
            "INSERT INTO sync_queue (user_id, game_id, action) VALUES (?1, ?2, 'upload')",
            [&user_id, &game_id],
        )
        .map_err(|error| error.to_string())?;
    let id = transaction.last_insert_rowid();
    transaction.commit().map_err(|error| error.to_string())?;
    Ok(id)
}

#[command]
pub fn get_pending_auto_backups(app: AppHandle, user_id: String) -> Result<Vec<(i64, String)>, String> {
    let conn = db::get_connection(&app).map_err(|error| error.to_string())?;
    let mut query = conn
        .prepare(
            "SELECT queue.id, queue.game_id FROM sync_queue AS queue
             JOIN games_cache AS game ON game.id = queue.game_id
             WHERE queue.user_id = ?1 AND queue.action = 'upload' AND queue.status = 'pending'
               AND game.sync_enabled = 1 ORDER BY queue.id",
        )
        .map_err(|error| error.to_string())?;
    let jobs = query
        .query_map([user_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(|error| error.to_string())?;
    jobs.collect::<rusqlite::Result<Vec<_>>>().map_err(|error| error.to_string())
}

#[command]
pub fn complete_auto_backup(app: AppHandle, user_id: String, id: i64) -> Result<(), String> {
    let conn = db::get_connection(&app).map_err(|error| error.to_string())?;
    conn.execute("DELETE FROM sync_queue WHERE id = ?1 AND user_id = ?2", rusqlite::params![id, user_id])
        .map_err(|error| error.to_string())?;
    Ok(())
}
