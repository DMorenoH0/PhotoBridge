//! SQLite persistence layer.
//!
//! The database is a local cache/index: losing it never loses user media.
//! Original files are only ever copied, never modified.

use crate::errors::{AppError, AppResult};
use crate::models::*;
use crate::util::{new_id, now_unix};
use parking_lot::Mutex;
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension, Row};
use std::path::Path;
use std::sync::Arc;

const SCHEMA_VERSION: i64 = 2;

pub struct Db {
    conn: Arc<Mutex<Connection>>,
}

const MEDIA_COLUMNS: &str =
    "id, device_id, object_id, parent_id, path, name, ext, mime, media_type, \
     size, width, height, duration_ms, taken_at, taken_tz, created_at, modified_at, hash, \
     camera, lens, gps_lat, gps_lon, exif_json, companion_of, indexed_at";

impl Db {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    fn migrate(&self) -> AppResult<()> {
        let conn = self.conn.lock();
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version >= SCHEMA_VERSION {
            return Ok(());
        }
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS devices (
                id TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                name TEXT NOT NULL,
                manufacturer TEXT,
                model TEXT,
                first_seen INTEGER NOT NULL,
                last_seen INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS media (
                id TEXT PRIMARY KEY,
                device_id TEXT NOT NULL,
                object_id TEXT NOT NULL,
                parent_id TEXT,
                path TEXT,
                name TEXT NOT NULL,
                ext TEXT,
                mime TEXT,
                media_type TEXT NOT NULL,
                size INTEGER,
                width INTEGER,
                height INTEGER,
                duration_ms INTEGER,
                taken_at INTEGER,
                taken_tz INTEGER,
                created_at INTEGER,
                modified_at INTEGER,
                hash TEXT,
                camera TEXT,
                lens TEXT,
                gps_lat REAL,
                gps_lon REAL,
                exif_json TEXT,
                companion_of TEXT,
                indexed_at INTEGER NOT NULL,
                scan_token TEXT,
                UNIQUE(device_id, object_id)
            );
            CREATE INDEX IF NOT EXISTS idx_media_device ON media(device_id, taken_at DESC, id);
            CREATE INDEX IF NOT EXISTS idx_media_hash ON media(hash);
            CREATE INDEX IF NOT EXISTS idx_media_type ON media(device_id, media_type);
            CREATE INDEX IF NOT EXISTS idx_media_parent ON media(device_id, parent_id);
            CREATE INDEX IF NOT EXISTS idx_media_name ON media(device_id, name);

            CREATE TABLE IF NOT EXISTS transfer_groups (
                id TEXT PRIMARY KEY,
                label TEXT NOT NULL,
                source_device_id TEXT NOT NULL,
                source_device_name TEXT NOT NULL,
                dest_device_id TEXT NOT NULL,
                dest_device_name TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS transfers (
                id TEXT PRIMARY KEY,
                group_id TEXT NOT NULL,
                source_device_id TEXT NOT NULL,
                source_device_name TEXT NOT NULL,
                source_object_id TEXT NOT NULL,
                source_name TEXT NOT NULL,
                dest_device_id TEXT NOT NULL,
                dest_device_name TEXT NOT NULL,
                dest_parent_id TEXT,
                dest_object_id TEXT,
                dest_name TEXT,
                dest_path TEXT,
                media_type TEXT NOT NULL,
                size INTEGER NOT NULL,
                transferred INTEGER NOT NULL,
                status TEXT NOT NULL,
                error_code TEXT,
                error_message TEXT,
                blake3_source TEXT,
                blake3_dest TEXT,
                verified INTEGER NOT NULL,
                attempts INTEGER NOT NULL,
                conflict_policy TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                started_at INTEGER,
                finished_at INTEGER,
                speed_bps INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_transfers_group ON transfers(group_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_transfers_status ON transfers(status, created_at DESC);

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS media_notes (
                media_id TEXT NOT NULL,
                note TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_media_notes ON media_notes(media_id, created_at);

            PRAGMA user_version = 2;
            "#,
        )?;
        Ok(())
    }

    pub fn path_hint(&self) -> String {
        self.conn
            .lock()
            .query_row("PRAGMA database_list", [], |r| r.get::<_, String>(2))
            .unwrap_or_default()
    }

    // ---------------------------------------------------------------- devices

    pub fn upsert_device(&self, info: &DeviceInfo) -> AppResult<()> {
        let conn = self.conn.lock();
        let now = now_unix();
        conn.execute(
            r#"INSERT INTO devices (id, kind, name, manufacturer, model, first_seen, last_seen)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
               ON CONFLICT(id) DO UPDATE SET
                 kind = excluded.kind, name = excluded.name,
                 manufacturer = excluded.manufacturer, model = excluded.model,
                 last_seen = excluded.last_seen"#,
            params![
                info.id,
                info.kind.as_str(),
                info.name,
                info.manufacturer,
                info.model,
                now
            ],
        )?;
        Ok(())
    }

    pub fn known_device_count(&self) -> AppResult<u64> {
        let conn = self.conn.lock();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM devices", [], |r| r.get(0))?;
        Ok(count.max(0) as u64)
    }

    // ------------------------------------------------------------------ media

    pub fn media_id(device_id: &str, object_id: &str) -> String {
        crate::util::stable_id("m", &format!("{device_id}\u{1f}{object_id}"))
    }

    pub fn begin_scan_token(&self) -> AppResult<String> {
        Ok(new_id())
    }

    /// Insert or refresh one media row. `scan_token` lets a completed scan remove
    /// entries that no longer exist on the device.
    pub fn upsert_media(&self, item: &MediaItem, scan_token: &str) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            r#"INSERT INTO media (id, device_id, object_id, parent_id, path, name, ext, mime,
                    media_type, size, width, height, duration_ms, taken_at, taken_tz,
                    created_at, modified_at, hash, camera, lens, gps_lat, gps_lon, exif_json,
                    companion_of, indexed_at, scan_token)
               VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,
                       ?20,?21,?22,?23,?24,?25,?26)
               ON CONFLICT(id) DO UPDATE SET
                    parent_id=excluded.parent_id, path=excluded.path, name=excluded.name,
                    ext=excluded.ext, mime=excluded.mime, media_type=excluded.media_type,
                    size=excluded.size, width=excluded.width, height=excluded.height,
                    duration_ms=excluded.duration_ms, taken_at=excluded.taken_at,
                    taken_tz=excluded.taken_tz, created_at=excluded.created_at,
                    modified_at=excluded.modified_at,
                    hash=COALESCE(excluded.hash, media.hash),
                    camera=COALESCE(excluded.camera, media.camera),
                    lens=COALESCE(excluded.lens, media.lens),
                    gps_lat=COALESCE(excluded.gps_lat, media.gps_lat),
                    gps_lon=COALESCE(excluded.gps_lon, media.gps_lon),
                    exif_json=COALESCE(excluded.exif_json, media.exif_json),
                    companion_of=excluded.companion_of, indexed_at=excluded.indexed_at,
                    scan_token=excluded.scan_token"#,
            params![
                item.id,
                item.device_id,
                item.object_id,
                item.parent_id,
                item.path,
                item.name,
                item.ext,
                item.mime,
                item.media_type.as_str(),
                item.size.map(|v| v as i64),
                item.width.map(|v| v as i64),
                item.height.map(|v| v as i64),
                item.duration_ms,
                item.taken_at,
                item.taken_tz,
                item.created_at,
                item.modified_at,
                item.hash,
                item.camera,
                item.lens,
                item.gps_lat,
                item.gps_lon,
                item.exif_json,
                item.companion_of,
                item.indexed_at,
                scan_token
            ],
        )?;
        Ok(())
    }

    pub fn upsert_media_batch(&self, items: &[MediaItem], scan_token: &str) -> AppResult<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                r#"INSERT INTO media (id, device_id, object_id, parent_id, path, name, ext, mime,
                        media_type, size, width, height, duration_ms, taken_at, taken_tz,
                        created_at, modified_at, hash, camera, lens, gps_lat, gps_lon, exif_json,
                        companion_of, indexed_at, scan_token)
                   VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,
                           ?20,?21,?22,?23,?24,?25,?26)
                   ON CONFLICT(id) DO UPDATE SET
                        parent_id=excluded.parent_id, path=excluded.path, name=excluded.name,
                        ext=excluded.ext, mime=excluded.mime, media_type=excluded.media_type,
                        size=excluded.size,
                        companion_of=excluded.companion_of,
                        taken_at=COALESCE(media.taken_at, excluded.taken_at),
                        modified_at=COALESCE(excluded.modified_at, media.modified_at),
                        indexed_at=excluded.indexed_at, scan_token=excluded.scan_token"#,
            )?;
            for item in items {
                stmt.execute(params![
                    item.id,
                    item.device_id,
                    item.object_id,
                    item.parent_id,
                    item.path,
                    item.name,
                    item.ext,
                    item.mime,
                    item.media_type.as_str(),
                    item.size.map(|v| v as i64),
                    item.width.map(|v| v as i64),
                    item.height.map(|v| v as i64),
                    item.duration_ms,
                    item.taken_at,
                    item.taken_tz,
                    item.created_at,
                    item.modified_at,
                    item.hash,
                    item.camera,
                    item.lens,
                    item.gps_lat,
                    item.gps_lon,
                    item.exif_json,
                    item.companion_of,
                    item.indexed_at,
                    scan_token
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn finish_scan(&self, device_id: &str, scan_token: &str) -> AppResult<u64> {
        let conn = self.conn.lock();
        let removed = conn.execute(
            "DELETE FROM media WHERE device_id = ?1 AND (scan_token IS NULL OR scan_token <> ?2)",
            params![device_id, scan_token],
        )?;
        Ok(removed as u64)
    }

    pub fn update_media_hash(
        &self,
        media_id: &str,
        hash: &str,
        exif_json: Option<&str>,
        camera: Option<&str>,
        lens: Option<&str>,
        gps: Option<(f64, f64)>,
    ) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE media SET hash = ?2,
                exif_json = COALESCE(?3, exif_json),
                camera = COALESCE(?4, camera),
                lens = COALESCE(?5, lens),
                gps_lat = COALESCE(?6, gps_lat),
                gps_lon = COALESCE(?7, gps_lon)
             WHERE id = ?1",
            params![
                media_id,
                hash,
                exif_json,
                camera,
                lens,
                gps.map(|g| g.0),
                gps.map(|g| g.1)
            ],
        )?;
        Ok(())
    }

    /// Store EXIF-derived fields without touching hashes or original files.
    pub fn update_media_exif(
        &self,
        media_id: &str,
        exif_json: Option<&str>,
        camera: Option<&str>,
        lens: Option<&str>,
        gps: Option<(f64, f64)>,
    ) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE media SET exif_json = COALESCE(?2, exif_json),
                camera = COALESCE(?3, camera),
                lens = COALESCE(?4, lens),
                gps_lat = COALESCE(?5, gps_lat),
                gps_lon = COALESCE(?6, gps_lon)
             WHERE id = ?1",
            params![
                media_id,
                exif_json,
                camera,
                lens,
                gps.map(|g| g.0),
                gps.map(|g| g.1)
            ],
        )?;
        Ok(())
    }

    /// Record why a metadata field could not be read (or what was inferred).
    /// Notes are append-only evidence, never shown as verified EXIF.
    pub fn append_media_note(&self, media_id: &str, note: &str) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO media_notes(media_id, note, created_at) VALUES (?1, ?2, ?3)",
            params![media_id, note, now_unix()],
        )?;
        Ok(())
    }

    pub fn media_notes(&self, media_id: &str) -> AppResult<Vec<String>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT note FROM media_notes WHERE media_id = ?1 ORDER BY created_at ASC LIMIT 50",
        )?;
        let rows = stmt
            .query_map(params![media_id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Companion files (Live Photo video, AAE sidecar, XMP) that belong to a
    /// primary media item.
    pub fn companions_of(&self, media_id: &str) -> AppResult<Vec<MediaItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {MEDIA_COLUMNS} FROM media WHERE companion_of = ?1 ORDER BY name ASC"
        ))?;
        let rows = stmt
            .query_map(params![media_id], row_to_media)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn update_media_technical(
        &self,
        media_id: &str,
        width: Option<u32>,
        height: Option<u32>,
        taken_at: Option<i64>,
        taken_tz: Option<i32>,
        duration_ms: Option<i64>,
    ) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE media SET width = COALESCE(?2, width), height = COALESCE(?3, height),
                taken_at = COALESCE(?4, taken_at), taken_tz = COALESCE(?5, taken_tz),
                duration_ms = COALESCE(?6, duration_ms)
             WHERE id = ?1",
            params![
                media_id,
                width.map(|v| v as i64),
                height.map(|v| v as i64),
                taken_at,
                taken_tz,
                duration_ms
            ],
        )?;
        Ok(())
    }

    /// Remove media rows after the backend deleted the originals.
    pub fn delete_media(&self, ids: &[String]) -> AppResult<u64> {
        if ids.is_empty() {
            return Ok(0);
        }
        let conn = self.conn.lock();
        let tx = conn.unchecked_transaction()?;
        let mut removed = 0u64;
        for id in ids {
            removed += tx.execute("DELETE FROM media WHERE id = ?1", params![id])? as u64;
            // Companions sharing this item's id as companion_of lose the link.
            tx.execute(
                "UPDATE media SET companion_of = NULL WHERE companion_of = ?1",
                params![id],
            )?;
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn get_media(&self, id: &str) -> AppResult<Option<MediaItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!("SELECT {MEDIA_COLUMNS} FROM media WHERE id = ?1"))?;
        let item = stmt.query_row(params![id], row_to_media).optional()?;
        Ok(item)
    }

    pub fn get_media_by_object(
        &self,
        device_id: &str,
        object_id: &str,
    ) -> AppResult<Option<MediaItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {MEDIA_COLUMNS} FROM media WHERE device_id = ?1 AND object_id = ?2"
        ))?;
        let item = stmt
            .query_row(params![device_id, object_id], row_to_media)
            .optional()?;
        Ok(item)
    }

    pub fn find_by_hash(
        &self,
        hash: &str,
        exclude_device: Option<&str>,
    ) -> AppResult<Vec<MediaItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {MEDIA_COLUMNS} FROM media WHERE hash = ?1 LIMIT 50"
        ))?;
        let items = stmt
            .query_map(params![hash], row_to_media)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(items
            .into_iter()
            .filter(|m| Some(m.device_id.as_str()) != exclude_device)
            .collect())
    }

    pub fn find_by_name_size(
        &self,
        device_id: &str,
        name: &str,
        size: Option<u64>,
    ) -> AppResult<Option<MediaItem>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {MEDIA_COLUMNS} FROM media WHERE device_id = ?1 AND name = ?2 ORDER BY indexed_at DESC LIMIT 1"
        ))?;
        let mut item = stmt
            .query_row(params![device_id, name], row_to_media)
            .optional()?;
        if let (Some(found), Some(expected)) = (&item, size) {
            if found.size != Some(expected) {
                item = None;
            }
        }
        Ok(item)
    }

    pub fn query_media(&self, filter: &MediaFilter) -> AppResult<MediaPage> {
        let limit = filter.limit.unwrap_or(120).clamp(1, 500);
        let offset = filter.offset.unwrap_or(0);
        let mut where_parts: Vec<String> = Vec::new();
        let mut args: Vec<Value> = Vec::new();

        if !filter.device_ids.is_empty() {
            let placeholders = vec!["?"; filter.device_ids.len()].join(",");
            where_parts.push(format!("device_id IN ({placeholders})"));
            for id in &filter.device_ids {
                args.push(Value::Text(id.clone()));
            }
        }
        if let Some(kind) = filter.media_type.as_deref() {
            if kind != "all" && !kind.is_empty() {
                if kind == "live" {
                    where_parts.push(
                        "(media_type = 'live_photo' OR id IN (SELECT companion_of FROM media WHERE companion_of IS NOT NULL))"
                            .into(),
                    );
                } else {
                    where_parts.push("media_type = ?".into());
                    args.push(Value::Text(kind.to_string()));
                }
            }
        }
        if let Some(year) = filter.year {
            where_parts.push("taken_at >= ? AND taken_at < ?".into());
            let start = chrono::NaiveDate::from_ymd_opt(year, 1, 1)
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|d| d.and_utc().timestamp())
                .unwrap_or(0);
            let end = chrono::NaiveDate::from_ymd_opt(year + 1, 1, 1)
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|d| d.and_utc().timestamp())
                .unwrap_or(i64::MAX);
            args.push(Value::Integer(start));
            args.push(Value::Integer(end));
        }
        if let Some(month) = filter.month {
            // SQLite strftime on unixepoch keeps this portable and fast enough.
            where_parts.push("CAST(strftime('%m', taken_at, 'unixepoch') AS INTEGER) = ?".into());
            args.push(Value::Integer(month as i64));
        }
        if let Some(search) = filter
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            where_parts.push("name LIKE ? ESCAPE '\\'".into());
            let escaped = search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            args.push(Value::Text(format!("%{escaped}%")));
        }
        if let Some(album) = filter.album_path.as_deref().filter(|s| !s.is_empty()) {
            where_parts.push("path LIKE ? ESCAPE '\\'".into());
            let escaped = album
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            args.push(Value::Text(format!("{escaped}%")));
        }
        if filter.only_duplicates {
            where_parts.push(
                "hash IS NOT NULL AND hash IN (SELECT hash FROM media WHERE hash IS NOT NULL GROUP BY hash HAVING COUNT(*) > 1)"
                    .into(),
            );
        }

        let where_sql = if where_parts.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", where_parts.join(" AND "))
        };

        let order_sql = match filter.sort.as_str() {
            "taken_asc" => "ORDER BY COALESCE(taken_at, modified_at, 0) ASC, name ASC",
            "name_asc" => "ORDER BY name COLLATE NOCASE ASC",
            "name_desc" => "ORDER BY name COLLATE NOCASE DESC",
            "size_desc" => "ORDER BY COALESCE(size, 0) DESC",
            "size_asc" => "ORDER BY COALESCE(size, 0) ASC",
            "added_desc" => "ORDER BY indexed_at DESC",
            _ => "ORDER BY COALESCE(taken_at, modified_at, 0) DESC, name ASC",
        };

        let conn = self.conn.lock();
        let total: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM media {where_sql}"),
            params_from_iter(args.iter()),
            |r| r.get(0),
        )?;
        let total = total.max(0) as u64;

        let mut sql =
            format!("SELECT {MEDIA_COLUMNS} FROM media {where_sql} {order_sql} LIMIT ? OFFSET ?");
        let mut data_args = args.clone();
        data_args.push(Value::Integer(limit as i64));
        data_args.push(Value::Integer(offset as i64));
        if filter.only_duplicates {
            sql = format!(
                "SELECT {MEDIA_COLUMNS} FROM media {where_sql} {order_sql} LIMIT ? OFFSET ?"
            );
        }

        let mut stmt = conn.prepare(&sql)?;
        let items = stmt
            .query_map(params_from_iter(data_args.iter()), row_to_media)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(MediaPage {
            items,
            total,
            offset,
            limit,
        })
    }

    pub fn media_facets(&self, device_id: &str) -> AppResult<LibraryFacets> {
        let conn = self.conn.lock();
        let mut facets = LibraryFacets {
            device_id: device_id.to_string(),
            total: 0,
            photos: 0,
            videos: 0,
            raw: 0,
            live_photos: 0,
            other: 0,
            total_bytes: 0,
            without_hash: 0,
            duplicates: 0,
            years: Vec::new(),
            last_indexed_at: None,
        };
        conn.query_row(
            r#"SELECT COUNT(*),
                      COALESCE(SUM(CASE WHEN media_type='photo' THEN 1 ELSE 0 END), 0),
                      COALESCE(SUM(CASE WHEN media_type='video' THEN 1 ELSE 0 END), 0),
                      COALESCE(SUM(CASE WHEN media_type='raw' THEN 1 ELSE 0 END), 0),
                      COALESCE(SUM(CASE WHEN media_type='live_photo' THEN 1 ELSE 0 END), 0),
                      COALESCE(SUM(CASE WHEN media_type NOT IN ('photo','video','raw','live_photo') THEN 1 ELSE 0 END), 0),
                      COALESCE(SUM(size), 0),
                      COALESCE(SUM(CASE WHEN hash IS NULL THEN 1 ELSE 0 END), 0),
                      MAX(indexed_at)
               FROM media WHERE device_id = ?1"#,
            params![device_id],
            |r| {
                facets.total = col_u64(r, 0)?;
                facets.photos = col_u64(r, 1)?;
                facets.videos = col_u64(r, 2)?;
                facets.raw = col_u64(r, 3)?;
                facets.live_photos = col_u64(r, 4)?;
                facets.other = col_u64(r, 5)?;
                facets.total_bytes = col_u64(r, 6)?;
                facets.without_hash = col_u64(r, 7)?;
                facets.last_indexed_at = r.get(8)?;
                Ok(())
            },
        )?;
        let duplicate_items: i64 = conn.query_row(
            r#"SELECT COALESCE(SUM(cnt - 1), 0) FROM (
                   SELECT COUNT(*) AS cnt FROM media
                   WHERE device_id = ?1 AND hash IS NOT NULL AND hash <> ''
                   GROUP BY hash HAVING COUNT(*) > 1)"#,
            params![device_id],
            |r| r.get(0),
        )?;
        facets.duplicates = duplicate_items.max(0) as u64;

        let mut stmt = conn.prepare(
            r#"SELECT CAST(strftime('%Y', taken_at, 'unixepoch') AS INTEGER) AS y,
                      COUNT(*), COALESCE(SUM(size), 0)
               FROM media
               WHERE device_id = ?1 AND taken_at IS NOT NULL
               GROUP BY y ORDER BY y DESC"#,
        )?;
        facets.years = stmt
            .query_map(params![device_id], |r| {
                Ok(YearFacet {
                    year: r.get(0)?,
                    count: col_u64(r, 1)?,
                    bytes: col_u64(r, 2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(facets)
    }

    pub fn duplicates(&self, device_id: Option<&str>) -> AppResult<Vec<DuplicateGroup>> {
        let conn = self.conn.lock();
        let device_filter = match device_id {
            Some(_) => "AND device_id = ?1",
            None => "",
        };
        let sql = format!(
            r#"SELECT hash, COALESCE(MAX(size), 0), COUNT(*), COUNT(DISTINCT device_id)
               FROM media WHERE hash IS NOT NULL AND hash <> '' {device_filter}
               GROUP BY hash HAVING COUNT(*) > 1 ORDER BY COUNT(*) DESC LIMIT 500"#
        );
        let mut stmt = conn.prepare(&sql)?;
        let groups_base = if let Some(id) = device_id {
            stmt.query_map(params![id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    col_u64(r, 1)?,
                    col_u64(r, 2)?,
                    col_u64(r, 3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    col_u64(r, 1)?,
                    col_u64(r, 2)?,
                    col_u64(r, 3)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?
        };
        drop(stmt);

        let mut items_stmt = conn.prepare(&format!(
            "SELECT {MEDIA_COLUMNS} FROM media WHERE hash = ?1 LIMIT 20"
        ))?;
        let mut groups = Vec::new();
        for (hash, size, count, device_count) in groups_base {
            let items = items_stmt
                .query_map(params![hash], row_to_media)?
                .collect::<Result<Vec<_>, _>>()?;
            groups.push(DuplicateGroup {
                hash,
                size,
                count,
                device_count,
                items,
            });
        }
        Ok(groups)
    }

    pub fn compare_devices(&self, a: &str, b: &str) -> AppResult<CompareReport> {
        let conn = self.conn.lock();
        let name_a = conn
            .query_row("SELECT name FROM devices WHERE id=?1", params![a], |r| {
                r.get(0)
            })
            .unwrap_or_else(|_| a.to_string());
        let name_b = conn
            .query_row("SELECT name FROM devices WHERE id=?1", params![b], |r| {
                r.get(0)
            })
            .unwrap_or_else(|_| b.to_string());
        let (count_a, bytes_a): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(size),0) FROM media WHERE device_id=?1",
            params![a],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let count_a = count_a.max(0) as u64;
        let (count_b, bytes_b): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(size),0) FROM media WHERE device_id=?1",
            params![b],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let count_b = count_b.max(0) as u64;
        let shared: i64 = conn.query_row(
            r#"SELECT COUNT(*) FROM (
                   SELECT hash FROM media WHERE device_id=?1 AND hash IS NOT NULL
                   INTERSECT
                   SELECT hash FROM media WHERE device_id=?2 AND hash IS NOT NULL)"#,
            params![a, b],
            |r| r.get(0),
        )?;
        let shared = shared.max(0) as u64;
        let only_a = count_a.saturating_sub(shared);
        let only_b = count_b.saturating_sub(shared);

        let mut stmt = conn.prepare(
            r#"WITH ya AS (
                   SELECT CAST(strftime('%Y', taken_at, 'unixepoch') AS INTEGER) y, COUNT(*) c
                   FROM media WHERE device_id=?1 AND taken_at IS NOT NULL GROUP BY y),
               yb AS (
                   SELECT CAST(strftime('%Y', taken_at, 'unixepoch') AS INTEGER) y, COUNT(*) c
                   FROM media WHERE device_id=?2 AND taken_at IS NOT NULL GROUP BY y)
               SELECT COALESCE(ya.y, yb.y) AS y, COALESCE(ya.c,0), COALESCE(yb.c,0)
               FROM ya FULL OUTER JOIN yb ON ya.y = yb.y
               ORDER BY y DESC"#,
        )?;
        let years = stmt
            .query_map(params![a, b], |r| {
                Ok(CompareYearRow {
                    year: r.get(0)?,
                    count_a: r.get::<_, i64>(1)? as u64,
                    count_b: r.get::<_, i64>(2)? as u64,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(CompareReport {
            device_a: a.to_string(),
            device_b: b.to_string(),
            name_a,
            name_b,
            count_a,
            count_b,
            bytes_a: bytes_a.max(0) as u64,
            bytes_b: bytes_b.max(0) as u64,
            shared_hashes: shared,
            only_a,
            only_b,
            years,
            note: "Comparison is based on indexed items and BLAKE3 hashes computed so far. Items without a hash cannot be matched.".into(),
        })
    }

    // -------------------------------------------------------------- transfers

    pub fn create_group(&self, group: &TransferGroup) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            r#"INSERT INTO transfer_groups (id, label, source_device_id, source_device_name,
                    dest_device_id, dest_device_name, created_at)
               VALUES (?1,?2,?3,?4,?5,?6,?7)"#,
            params![
                group.id,
                group.label,
                group.source_device_id,
                group.source_device_name,
                group.dest_device_id,
                group.dest_device_name,
                group.created_at
            ],
        )?;
        Ok(())
    }

    pub fn insert_transfer(&self, t: &TransferRecord) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            r#"INSERT INTO transfers (id, group_id, source_device_id, source_device_name,
                    source_object_id, source_name, dest_device_id, dest_device_name,
                    dest_parent_id, dest_object_id, dest_name, dest_path, media_type, size,
                    transferred, status, error_code, error_message, blake3_source, blake3_dest,
                    verified, attempts, conflict_policy, created_at, started_at, finished_at,
                    speed_bps)
               VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,
                       ?20,?21,?22,?23,?24,?25,?26,?27)"#,
            params![
                t.id,
                t.group_id,
                t.source_device_id,
                t.source_device_name,
                t.source_object_id,
                t.source_name,
                t.dest_device_id,
                t.dest_device_name,
                t.dest_parent_id,
                t.dest_object_id,
                t.dest_name,
                t.dest_path,
                t.media_type.as_str(),
                t.size as i64,
                t.transferred as i64,
                t.status.as_str(),
                t.error_code,
                t.error_message,
                t.blake3_source,
                t.blake3_dest,
                t.verified as i64,
                t.attempts as i64,
                t.conflict_policy.as_str(),
                t.created_at,
                t.started_at,
                t.finished_at,
                t.speed_bps as i64
            ],
        )?;
        Ok(())
    }

    pub fn update_transfer(&self, t: &TransferRecord) -> AppResult<()> {
        let conn = self.conn.lock();
        conn.execute(
            r#"UPDATE transfers SET dest_object_id=?2, dest_name=?3, dest_path=?4,
                    transferred=?5, status=?6, error_code=?7, error_message=?8,
                    blake3_source=?9, blake3_dest=?10, verified=?11, attempts=?12,
                    started_at=?13, finished_at=?14, speed_bps=?15
               WHERE id=?1"#,
            params![
                t.id,
                t.dest_object_id,
                t.dest_name,
                t.dest_path,
                t.transferred as i64,
                t.status.as_str(),
                t.error_code,
                t.error_message,
                t.blake3_source,
                t.blake3_dest,
                t.verified as i64,
                t.attempts as i64,
                t.started_at,
                t.finished_at,
                t.speed_bps as i64
            ],
        )?;
        Ok(())
    }

    pub fn get_transfer(&self, id: &str) -> AppResult<Option<TransferRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM transfers WHERE id = ?1",
            TRANSFER_COLUMNS
        ))?;
        Ok(stmt.query_row(params![id], row_to_transfer).optional()?)
    }

    pub fn list_transfers(
        &self,
        limit: u32,
        offset: u32,
        status: Option<&str>,
        search: Option<&str>,
    ) -> AppResult<Vec<TransferRecord>> {
        let conn = self.conn.lock();
        let mut parts: Vec<String> = Vec::new();
        let mut args: Vec<Value> = Vec::new();
        if let Some(status) = status.filter(|s| !s.is_empty() && *s != "all") {
            if status == "active" {
                parts.push(
                    "status IN ('queued','preparing','downloading','uploading','verifying','paused')"
                        .into(),
                );
            } else {
                parts.push("status = ?".into());
                args.push(Value::Text(status.to_string()));
            }
        }
        if let Some(search) = search.filter(|s| !s.trim().is_empty()) {
            parts.push("(source_name LIKE ? OR dest_name LIKE ?)".into());
            let like = format!("%{}%", search.trim());
            args.push(Value::Text(like.clone()));
            args.push(Value::Text(like));
        }
        let where_sql = if parts.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", parts.join(" AND "))
        };
        args.push(Value::Integer(limit.clamp(1, 1000) as i64));
        args.push(Value::Integer(offset as i64));
        let mut stmt = conn.prepare(&format!(
            "SELECT {TRANSFER_COLUMNS} FROM transfers {where_sql} ORDER BY created_at DESC LIMIT ? OFFSET ?"
        ))?;
        let rows = stmt
            .query_map(params_from_iter(args.iter()), row_to_transfer)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn interrupted_transfers(&self) -> AppResult<Vec<TransferRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {TRANSFER_COLUMNS} FROM transfers WHERE status IN ('queued','preparing','downloading','uploading','verifying','paused') ORDER BY created_at ASC"
        ))?;
        let rows = stmt
            .query_map([], row_to_transfer)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn mark_interrupted(&self) -> AppResult<u64> {
        let conn = self.conn.lock();
        let changed = conn.execute(
            "UPDATE transfers SET status='paused', error_code='app_closed', error_message='PhotoBridge was closed before the transfer finished' WHERE status IN ('preparing','downloading','uploading','verifying')",
            [],
        )?;
        Ok(changed as u64)
    }

    /// Groups with live counters computed from their items, so the History and
    /// Transfers screens never show stale totals.
    pub fn list_groups(&self, limit: u32, offset: u32) -> AppResult<Vec<TransferGroup>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            r#"SELECT g.id, g.label, g.source_device_id, g.source_device_name,
                      g.dest_device_id, g.dest_device_name, g.created_at,
                      COUNT(t.id),
                      SUM(CASE WHEN t.status='completed' THEN 1 ELSE 0 END),
                      SUM(CASE WHEN t.status IN ('failed','needs_attention') THEN 1 ELSE 0 END),
                      SUM(CASE WHEN t.status='skipped' THEN 1 ELSE 0 END),
                      COALESCE(SUM(t.size),0),
                      COALESCE(SUM(t.transferred),0)
               FROM transfer_groups g
               LEFT JOIN transfers t ON t.group_id = g.id
               GROUP BY g.id
               ORDER BY g.created_at DESC
               LIMIT ?1 OFFSET ?2"#,
        )?;
        let rows = stmt
            .query_map(params![limit.clamp(1, 500) as i64, offset as i64], |r| {
                Ok(TransferGroup {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    source_device_id: r.get(2)?,
                    source_device_name: r.get(3)?,
                    dest_device_id: r.get(4)?,
                    dest_device_name: r.get(5)?,
                    created_at: r.get(6)?,
                    total_items: col_u64(r, 7)? as u32,
                    completed_items: col_u64(r, 8)? as u32,
                    failed_items: col_u64(r, 9)? as u32,
                    skipped_items: col_u64(r, 10)? as u32,
                    total_bytes: col_u64(r, 11)?,
                    transferred_bytes: col_u64(r, 12)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_group(&self, id: &str) -> AppResult<Option<TransferGroup>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            r#"SELECT g.id, g.label, g.source_device_id, g.source_device_name,
                      g.dest_device_id, g.dest_device_name, g.created_at,
                      COUNT(t.id),
                      SUM(CASE WHEN t.status='completed' THEN 1 ELSE 0 END),
                      SUM(CASE WHEN t.status IN ('failed','needs_attention') THEN 1 ELSE 0 END),
                      SUM(CASE WHEN t.status='skipped' THEN 1 ELSE 0 END),
                      COALESCE(SUM(t.size),0),
                      COALESCE(SUM(t.transferred),0)
               FROM transfer_groups g
               LEFT JOIN transfers t ON t.group_id = g.id
               WHERE g.id = ?1
               GROUP BY g.id"#,
        )?;
        let group = stmt
            .query_row(params![id], |r| {
                Ok(TransferGroup {
                    id: r.get(0)?,
                    label: r.get(1)?,
                    source_device_id: r.get(2)?,
                    source_device_name: r.get(3)?,
                    dest_device_id: r.get(4)?,
                    dest_device_name: r.get(5)?,
                    created_at: r.get(6)?,
                    total_items: col_u64(r, 7)? as u32,
                    completed_items: col_u64(r, 8)? as u32,
                    failed_items: col_u64(r, 9)? as u32,
                    skipped_items: col_u64(r, 10)? as u32,
                    total_bytes: col_u64(r, 11)?,
                    transferred_bytes: col_u64(r, 12)?,
                })
            })
            .optional()?;
        Ok(group)
    }

    pub fn transfer_summary(&self) -> AppResult<TransferSummary> {
        let conn = self.conn.lock();
        let mut s = TransferSummary::default();
        conn.query_row(
            r#"SELECT
                 COALESCE(SUM(CASE WHEN status IN ('preparing','downloading','uploading','verifying') THEN 1 ELSE 0 END),0),
                 COALESCE(SUM(CASE WHEN status='queued' THEN 1 ELSE 0 END),0),
                 COALESCE(SUM(CASE WHEN status='completed' THEN 1 ELSE 0 END),0),
                 COALESCE(SUM(CASE WHEN status IN ('failed','needs_attention') THEN 1 ELSE 0 END),0),
                 COALESCE(SUM(size),0),
                 COALESCE(SUM(transferred),0),
                 COALESCE(SUM(speed_bps),0)
               FROM transfers WHERE status NOT IN ('skipped','canceled')"#,
            [],
            |r| {
                s.active = col_u64(r, 0)? as u32;
                s.queued = col_u64(r, 1)? as u32;
                s.completed = col_u64(r, 2)? as u32;
                s.failed = col_u64(r, 3)? as u32;
                s.total_bytes = col_u64(r, 4)?;
                s.transferred_bytes = col_u64(r, 5)?;
                s.speed_bps = col_u64(r, 6)?;
                Ok(())
            },
        )?;
        Ok(s)
    }

    pub fn clear_history(&self, keep_active: bool) -> AppResult<u64> {
        let conn = self.conn.lock();
        let sql = if keep_active {
            "DELETE FROM transfers WHERE status IN ('completed','failed','canceled','skipped','needs_attention')"
        } else {
            "DELETE FROM transfers"
        };
        let removed = conn.execute(sql, [])?;
        if !keep_active {
            conn.execute("DELETE FROM transfer_groups", [])?;
        }
        Ok(removed as u64)
    }

    pub fn prune_history(&self, older_than_days: u32) -> AppResult<u64> {
        let cutoff = now_unix() - (older_than_days as i64) * 86_400;
        let conn = self.conn.lock();
        let removed = conn.execute(
            "DELETE FROM transfers WHERE created_at < ?1 AND status IN ('completed','failed','canceled','skipped')",
            params![cutoff],
        )?;
        Ok(removed as u64)
    }

    // ---------------------------------------------------------------- settings

    pub fn load_settings(&self) -> AppResult<Settings> {
        let conn = self.conn.lock();
        let raw: Option<String> = conn
            .query_row("SELECT value FROM settings WHERE key='settings'", [], |r| {
                r.get(0)
            })
            .optional()?;
        match raw {
            Some(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            None => Ok(Settings::default()),
        }
    }

    pub fn save_settings(&self, settings: &Settings) -> AppResult<()> {
        let json = serde_json::to_string(settings)?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![json],
        )?;
        Ok(())
    }
}

const TRANSFER_COLUMNS: &str = "id, group_id, source_device_id, source_device_name, source_object_id, \
    source_name, dest_device_id, dest_device_name, dest_parent_id, dest_object_id, dest_name, \
    dest_path, media_type, size, transferred, status, error_code, error_message, blake3_source, \
    blake3_dest, verified, attempts, conflict_policy, created_at, started_at, finished_at, speed_bps";

fn col_u64(row: &Row<'_>, idx: usize) -> rusqlite::Result<u64> {
    Ok(row.get::<_, i64>(idx)?.max(0) as u64)
}

fn row_to_media(row: &Row<'_>) -> rusqlite::Result<MediaItem> {
    let media_type: String = row.get(8)?;
    Ok(MediaItem {
        id: row.get(0)?,
        device_id: row.get(1)?,
        object_id: row.get(2)?,
        parent_id: row.get(3)?,
        path: row.get(4)?,
        name: row.get(5)?,
        ext: row.get(6)?,
        mime: row.get(7)?,
        media_type: MediaType::from_str(&media_type),
        size: row.get::<_, Option<i64>>(9)?.map(|v| v.max(0) as u64),
        width: row.get::<_, Option<i64>>(10)?.map(|v| v as u32),
        height: row.get::<_, Option<i64>>(11)?.map(|v| v as u32),
        duration_ms: row.get(12)?,
        taken_at: row.get(13)?,
        taken_tz: row.get(14)?,
        created_at: row.get(15)?,
        modified_at: row.get(16)?,
        hash: row.get(17)?,
        camera: row.get(18)?,
        lens: row.get(19)?,
        gps_lat: row.get(20)?,
        gps_lon: row.get(21)?,
        exif_json: row.get(22)?,
        companion_of: row.get(23)?,
        indexed_at: row.get(24)?,
        has_thumbnail: false,
        is_duplicate: false,
    })
}

fn row_to_transfer(row: &Row<'_>) -> rusqlite::Result<TransferRecord> {
    let status: String = row.get(15)?;
    let policy: String = row.get(22)?;
    let media_type: String = row.get(12)?;
    Ok(TransferRecord {
        id: row.get(0)?,
        group_id: row.get(1)?,
        source_device_id: row.get(2)?,
        source_device_name: row.get(3)?,
        source_object_id: row.get(4)?,
        source_name: row.get(5)?,
        dest_device_id: row.get(6)?,
        dest_device_name: row.get(7)?,
        dest_parent_id: row.get(8)?,
        dest_object_id: row.get(9)?,
        dest_name: row.get(10)?,
        dest_path: row.get(11)?,
        media_type: MediaType::from_str(&media_type),
        size: row.get::<_, i64>(13)?.max(0) as u64,
        transferred: row.get::<_, i64>(14)?.max(0) as u64,
        status: TransferStatus::from_str(&status),
        error_code: row.get(16)?,
        error_message: row.get(17)?,
        blake3_source: row.get(18)?,
        blake3_dest: row.get(19)?,
        verified: row.get::<_, i64>(20)? != 0,
        attempts: row.get::<_, i64>(21)?.max(0) as u32,
        conflict_policy: ConflictPolicy::from_str(&policy),
        created_at: row.get(23)?,
        started_at: row.get(24)?,
        finished_at: row.get(25)?,
        speed_bps: row.get::<_, i64>(26)?.max(0) as u64,
    })
}

pub fn db_error(err: rusqlite::Error) -> AppError {
    AppError::database(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_item(device: &str, object: &str, name: &str, taken: i64) -> MediaItem {
        MediaItem {
            id: Db::media_id(device, object),
            device_id: device.into(),
            object_id: object.into(),
            parent_id: Some("storage".into()),
            path: Some("DCIM/Camera".into()),
            name: name.into(),
            ext: Some("jpg".into()),
            mime: Some("image/jpeg".into()),
            media_type: MediaType::Photo,
            size: Some(1024),
            width: Some(4000),
            height: Some(3000),
            duration_ms: None,
            taken_at: Some(taken),
            taken_tz: Some(60),
            created_at: None,
            modified_at: Some(taken),
            hash: None,
            camera: Some("Test Camera".into()),
            lens: None,
            gps_lat: None,
            gps_lon: None,
            exif_json: None,
            companion_of: None,
            indexed_at: now_unix(),
            has_thumbnail: false,
            is_duplicate: false,
        }
    }

    #[test]
    fn media_roundtrip_and_filters() {
        let db = Db::open_in_memory().unwrap();
        let token = db.begin_scan_token().unwrap();
        let items = [
            sample_item("d1", "1", "IMG_1.jpg", 1_700_000_000),
            sample_item("d1", "2", "IMG_2.jpg", 1_600_000_000),
            sample_item("d2", "3", "VID_1.mp4", 1_700_000_000),
        ];
        db.upsert_media_batch(&items[..2], &token).unwrap();
        db.upsert_media_batch(&items[2..], &token).unwrap();
        let facets = db.media_facets("d1").unwrap();
        assert_eq!(facets.total, 2);
        let page = db
            .query_media(&MediaFilter {
                device_ids: vec!["d1".into()],
                media_type: None,
                year: Some(2023),
                month: None,
                search: None,
                album_path: None,
                sort: "taken_desc".into(),
                limit: Some(10),
                offset: Some(0),
                only_duplicates: false,
            })
            .unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].name, "IMG_1.jpg");
    }

    #[test]
    fn scan_removes_stale_rows() {
        let db = Db::open_in_memory().unwrap();
        let token1 = db.begin_scan_token().unwrap();
        db.upsert_media_batch(&[sample_item("d1", "1", "a.jpg", 1)], &token1)
            .unwrap();
        let token2 = db.begin_scan_token().unwrap();
        db.upsert_media_batch(&[sample_item("d1", "2", "b.jpg", 2)], &token2)
            .unwrap();
        let removed = db.finish_scan("d1", &token2).unwrap();
        assert_eq!(removed, 1);
        assert_eq!(db.media_facets("d1").unwrap().total, 1);
    }

    #[test]
    fn settings_roundtrip() {
        let db = Db::open_in_memory().unwrap();
        let settings = Settings {
            max_parallel_transfers: 4,
            language: "es".into(),
            ..Settings::default()
        };
        db.save_settings(&settings).unwrap();
        let loaded = db.load_settings().unwrap();
        assert_eq!(loaded.max_parallel_transfers, 4);
        assert_eq!(loaded.language, "es");
    }

    #[test]
    fn transfer_lifecycle() {
        let db = Db::open_in_memory().unwrap();
        let now = now_unix();
        let group = TransferGroup {
            id: "g1".into(),
            label: "Test".into(),
            source_device_name: "Phone".into(),
            dest_device_name: "Phone 2".into(),
            source_device_id: "d1".into(),
            dest_device_id: "d2".into(),
            total_items: 1,
            completed_items: 0,
            failed_items: 0,
            skipped_items: 0,
            total_bytes: 10,
            transferred_bytes: 0,
            created_at: now,
        };
        db.create_group(&group).unwrap();
        let mut t = TransferRecord {
            id: "t1".into(),
            group_id: "g1".into(),
            source_device_id: "d1".into(),
            source_device_name: "Phone".into(),
            source_object_id: "1".into(),
            source_name: "a.jpg".into(),
            dest_device_id: "d2".into(),
            dest_device_name: "Phone 2".into(),
            dest_parent_id: None,
            dest_object_id: None,
            dest_name: None,
            dest_path: None,
            media_type: MediaType::Photo,
            size: 10,
            transferred: 0,
            status: TransferStatus::Queued,
            error_code: None,
            error_message: None,
            blake3_source: None,
            blake3_dest: None,
            verified: false,
            attempts: 0,
            conflict_policy: ConflictPolicy::KeepBoth,
            created_at: now,
            started_at: None,
            finished_at: None,
            speed_bps: 0,
        };
        db.insert_transfer(&t).unwrap();
        t.status = TransferStatus::Completed;
        t.transferred = 10;
        t.verified = true;
        db.update_transfer(&t).unwrap();
        let loaded = db.get_transfer("t1").unwrap().unwrap();
        assert_eq!(loaded.status, TransferStatus::Completed);
        assert!(loaded.verified);
        assert_eq!(db.transfer_summary().unwrap().completed, 1);
    }

    #[test]
    fn large_library_paginates_in_chronological_order() {
        // 12k rows stand in for a large phone library. The point is that the
        // UI can page through it without the database returning everything.
        let db = Db::open_in_memory().unwrap();
        let token = db.begin_scan_token().unwrap();
        let total: u32 = 12_000;
        let items: Vec<MediaItem> = (0..total)
            .map(|i| {
                let mut item = sample_item(
                    "big",
                    &format!("obj-{i}"),
                    &format!("IMG_{i:05}.jpg"),
                    1_600_000_000 + i as i64,
                );
                if i % 4 == 0 {
                    item.media_type = MediaType::Video;
                    item.ext = Some("mp4".into());
                }
                item
            })
            .collect();
        for chunk in items.chunks(2_000) {
            db.upsert_media_batch(chunk, &token).unwrap();
        }
        db.finish_scan("big", &token).unwrap();

        let facets = db.media_facets("big").unwrap();
        assert_eq!(facets.total, total as u64);
        assert_eq!(facets.videos, (total / 4) as u64);

        let mut seen: u32 = 0;
        let mut offset: u32 = 0;
        let mut last: Option<i64> = None;
        loop {
            let page = db
                .query_media(&MediaFilter {
                    device_ids: vec!["big".into()],
                    media_type: None,
                    year: None,
                    month: None,
                    search: None,
                    album_path: None,
                    sort: "taken_desc".into(),
                    limit: Some(500),
                    offset: Some(offset),
                    only_duplicates: false,
                })
                .unwrap();
            if page.items.is_empty() {
                break;
            }
            assert!(page.items.len() <= 500);
            assert_eq!(page.total, total as u64);
            for item in &page.items {
                if let (Some(previous), Some(current)) = (last, item.taken_at) {
                    assert!(previous >= current, "descending order was broken");
                }
                last = item.taken_at;
            }
            seen += page.items.len() as u32;
            offset += page.items.len() as u32;
            if offset >= total {
                break;
            }
        }
        assert_eq!(seen, total);
    }
}
