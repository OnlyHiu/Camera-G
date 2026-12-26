//! catalog — SQLite 索引层
//!
//! 责任：资产行、库根、相册、时间流分桶与游标分页。
//! 不负责扫描与解码，那两件事在 `scanner` 与 `thumbs`。

pub mod model;

use model::*;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection};
use std::path::Path;
use std::sync::Mutex;

pub struct Db {
    conn: Mutex<Connection>,
    file: std::path::PathBuf,
}

const ASSET_COLUMNS: &str = "id, root_id, path, file_name, stem, rel_dir, kind, ext, size, mtime,
    fingerprint, taken_at, taken_src, width, height, duration_ms, codec, camera, device,
    flags, thumb_state, stack_id, missing, has_exif, edit_hash, edited";

/// 时间流 / 胶片条共用的排序：胶片条的 index 必须和 page 的分页顺序一致
fn asset_order(sort: &str) -> &'static str {
    match sort {
        "takenAsc" => "taken_at ASC, id ASC",
        "nameAsc" => "file_name COLLATE NOCASE ASC, id ASC",
        "sizeDesc" => "size DESC, id DESC",
        _ => "taken_at DESC, id DESC",
    }
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("无法创建数据目录: {e}"))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("打开索引失败: {e}"))?;
        conn.pragma_update(None, "journal_mode", "WAL").ok();
        conn.pragma_update(None, "synchronous", "NORMAL").ok();
        conn.pragma_update(None, "foreign_keys", "ON").ok();
        // 两万条以上的索引：给页缓存和 mmap 留足空间，避免分页查询反复读盘
        conn.pragma_update(None, "cache_size", -65536i64).ok();
        conn.pragma_update(None, "temp_store", "MEMORY").ok();
        conn.pragma_update(None, "mmap_size", 268435456i64).ok();
        migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            file: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    fn conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, String> {
        self.conn.lock().map_err(|_| "索引锁已损坏".to_string())
    }

    /* ---------------- 库根 ---------------- */

    pub fn ensure_root(&self, path: &str) -> Result<i64, String> {
        let conn = self.conn()?;
        let now = now_iso();
        conn.execute(
            "INSERT INTO root(path, added_at, enabled) VALUES (?1, ?2, 1)
             ON CONFLICT(path) DO UPDATE SET enabled = 1",
            params![path, now],
        )
        .map_err(|e| e.to_string())?;
        conn.query_row("SELECT id FROM root WHERE path = ?1", params![path], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    pub fn roots(&self) -> Result<Vec<Root>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT r.id, r.path, r.added_at, r.enabled,
                        (SELECT COUNT(*) FROM asset a WHERE a.root_id = r.id AND a.missing = 0 AND (a.flags & 8) = 0)
                 FROM root r ORDER BY r.added_at",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Root {
                    id: row.get(0)?,
                    path: row.get(1)?,
                    added_at: row.get(2)?,
                    enabled: row.get::<_, i64>(3)? != 0,
                    count: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn remove_root(&self, id: i64) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM asset WHERE root_id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM root WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /* ---------------- 扫描写入 ---------------- */

    pub fn begin_scan(&self, root_id: i64) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("UPDATE asset SET missing = 1 WHERE root_id = ?1", params![root_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn upsert_assets(&self, assets: &[Asset]) -> Result<(), String> {
        if assets.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO asset (
                        id, root_id, path, file_name, stem, rel_dir, kind, ext, size, mtime,
                        fingerprint, taken_at, taken_src, width, height, duration_ms, codec,
                        camera, device, flags, thumb_state, stack_id, missing, has_exif, updated_at
                     ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)
                     ON CONFLICT(path) DO UPDATE SET
                        root_id = excluded.root_id,
                        file_name = excluded.file_name,
                        stem = excluded.stem,
                        rel_dir = excluded.rel_dir,
                        kind = excluded.kind,
                        ext = excluded.ext,
                        size = excluded.size,
                        mtime = excluded.mtime,
                        fingerprint = excluded.fingerprint,
                        taken_at = excluded.taken_at,
                        taken_src = excluded.taken_src,
                        width = excluded.width,
                        height = excluded.height,
                        duration_ms = excluded.duration_ms,
                        codec = excluded.codec,
                        camera = excluded.camera,
                        device = excluded.device,
                        has_exif = excluded.has_exif,
                        missing = 0,
                        updated_at = excluded.updated_at",
                )
                .map_err(|e| e.to_string())?;

            let now = now_iso();
            for a in assets {
                stmt.execute(params![
                    a.id,
                    a.root_id,
                    a.path,
                    a.file_name,
                    a.stem,
                    a.rel_dir,
                    a.kind,
                    a.ext,
                    a.size,
                    a.mtime,
                    a.fingerprint,
                    a.taken_at,
                    a.taken_src,
                    a.width,
                    a.height,
                    a.duration_ms,
                    a.codec,
                    a.camera,
                    a.device,
                    a.flags,
                    a.thumb_state,
                    a.stack_id,
                    a.missing,
                    if a.has_exif { 1 } else { 0 },
                    now,
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn finish_scan(&self, root_id: i64) -> Result<(), String> {
        self.refresh_stacks(root_id)
    }

    /// 同主名配对（Live Photo / RAW+JPG），并把封面唯一化
    pub fn refresh_stacks(&self, root_id: i64) -> Result<(), String> {
        let mut conn = self.conn()?;

        // 先把本库根的堆叠关系清空（保留收藏与隐藏位）
        conn.execute(
            "UPDATE asset SET stack_id = NULL, flags = flags & ~4 & ~32 WHERE root_id = ?1",
            params![root_id],
        )
        .map_err(|e| e.to_string())?;

        let mut groups: Vec<(String, Vec<(String, String, String, Option<i64>, Option<i64>)>)> = {
            let mut stmt = conn
                .prepare(
                    "SELECT lower(stem), id, kind, ext, width, height
                     FROM asset
                     WHERE root_id = ?1 AND missing = 0 AND (flags & 8) = 0 AND stem <> ''
                     ORDER BY id",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![root_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                        row.get::<_, Option<i64>>(5)?,
                    ))
                })
                .map_err(|e| e.to_string())?;

            let mut map: std::collections::HashMap<
                String,
                Vec<(String, String, String, Option<i64>, Option<i64>)>,
            > = std::collections::HashMap::new();
            for row in rows {
                let (stem, id, kind, ext, w, h) = row.map_err(|e| e.to_string())?;
                map.entry(stem).or_default().push((id, kind, ext, w, h));
            }
            map.into_iter().filter(|(_, v)| v.len() > 1).collect()
        };
        groups.sort_by(|a, b| a.0.cmp(&b.0));

        // 配对写入放进一个事务：两万条逐条自动提交会把 WAL 刷到天荒地老
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        for (_stem, members) in groups {
            let rank = |kind: &str, ext: &str| -> i32 {
                match (kind, ext) {
                    ("image", "jpg") | ("image", "jpeg") => 0,
                    ("image", "png") | ("image", "heic") | ("image", "heif") => 1,
                    ("image", _) => 2,
                    ("video", _) => 3,
                    _ => 4,
                }
            };

            let cover = members
                .iter()
                .min_by_key(|(_, kind, ext, _, _)| rank(kind, ext))
                .cloned();
            let Some((cover_id, _cover_kind, _cover_ext, cw, ch)) = cover else {
                continue;
            };

            let has_video = members.iter().any(|(_, kind, _, _, _)| kind == "video");
            let has_image = members
                .iter()
                .any(|(_, kind, _, _, _)| kind == "image" || kind == "raw");
            let live = has_video && has_image;
            let panorama =
                matches!((cw, ch), (Some(w), Some(h)) if h > 0 && w as f64 / h as f64 > 2.2);

            for (id, _kind, _ext, _w, _h) in &members {
                let mut flags_extra = String::new();
                if id == &cover_id {
                    flags_extra.push_str(" | 4");
                    if live {
                        flags_extra.push_str(" | 32");
                    }
                    if panorama {
                        flags_extra.push_str(" | 16");
                    }
                }
                let sql = format!(
                    "UPDATE asset SET stack_id = ?1, flags = flags {} WHERE id = ?2",
                    flags_extra
                );
                tx.execute(&sql, params![cover_id, id])
                    .map_err(|e| e.to_string())?;
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /* ---------------- 查询 ---------------- */

    pub fn index(&self, filters: &Filters) -> Result<TimelineIndex, String> {
        let conn = self.conn()?;
        let mut values: Vec<Value> = Vec::new();
        let visible = self.where_clause(filters, &mut values);

        let mut stmt = conn
            .prepare(&format!(
                "SELECT substr(taken_at,1,4) AS y, substr(taken_at,6,2) AS m, COUNT(*),
                        SUM(CASE WHEN kind = 'video' THEN 1 ELSE 0 END)
                 FROM asset WHERE {visible}
                 GROUP BY y, m ORDER BY y DESC, m DESC"
            ))
            .map_err(|e| e.to_string())?;
        let buckets = stmt
            .query_map(params_from_iter(values.iter()), |row| {
                Ok(Bucket {
                    year: row.get(0)?,
                    month: row.get(1)?,
                    count: row.get(2)?,
                    videos: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(stmt);

        let mut values: Vec<Value> = Vec::new();
        let visible = self.where_clause(filters, &mut values);
        let mut stmt = conn
            .prepare(&format!(
                "SELECT COUNT(*),
                        SUM(CASE WHEN kind = 'video' THEN 1 ELSE 0 END),
                        SUM(CASE WHEN kind = 'image' THEN 1 ELSE 0 END),
                        SUM(CASE WHEN kind = 'raw' THEN 1 ELSE 0 END)
                 FROM asset WHERE {visible}"
            ))
            .map_err(|e| e.to_string())?;
        let (total, videos, photos, raw) = stmt
            .query_row(params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                ))
            })
            .map_err(|e| e.to_string())?;
        drop(stmt);

        let mut values: Vec<Value> = Vec::new();
        let visible = self.where_clause(filters, &mut values);
        let mut stmt = conn
            .prepare(&format!(
                "SELECT device, COUNT(*) FROM asset WHERE {visible} AND device <> ''
                 GROUP BY device ORDER BY COUNT(*) DESC"
            ))
            .map_err(|e| e.to_string())?;
        let devices = stmt
            .query_map(params_from_iter(values.iter()), |row| {
                Ok(Counted {
                    key: row.get(0)?,
                    count: row.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut years: Vec<String> = {
            // 年份列表不跟随 year/month 筛选，否则点了 2024 就再也看不到 2023 的入口。
            let mut year_filters = filters.clone();
            year_filters.year = None;
            year_filters.month = None;
            let mut yvalues: Vec<Value> = Vec::new();
            let ywhere = self.where_clause(&year_filters, &mut yvalues);
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT DISTINCT substr(taken_at,1,4) AS y FROM asset WHERE {ywhere} ORDER BY y DESC"
                ))
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params_from_iter(yvalues.iter()), |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
        };
        years.sort();
        years.reverse();

        Ok(TimelineIndex {
            buckets,
            total,
            videos,
            photos,
            raw,
            devices,
            years,
        })
    }

    pub fn page(&self, filters: &Filters, cursor: Option<&str>, limit: i64) -> Result<Page, String> {
        let conn = self.conn()?;
        let limit = limit.clamp(1, 500);
        let mut values: Vec<Value> = Vec::new();
        let mut visible = self.where_clause(filters, &mut values);

        let sort = filters.sort.as_str();
        let offset: i64 = match sort {
            "nameAsc" | "sizeDesc" => cursor
                .and_then(|c| c.strip_prefix("offset:"))
                .and_then(|c| c.parse::<i64>().ok())
                .unwrap_or(0),
            _ => 0,
        };

        if let Some(cur) = cursor {
            if !cur.starts_with("offset:") {
                if let Some((taken, id)) = cur.split_once('|') {
                    match sort {
                        "takenAsc" => {
                            visible.push_str(" AND (taken_at > ? OR (taken_at = ? AND id > ?))");
                        }
                        _ => {
                            visible.push_str(" AND (taken_at < ? OR (taken_at = ? AND id < ?))");
                        }
                    }
                    values.push(Value::Text(taken.to_string()));
                    values.push(Value::Text(taken.to_string()));
                    values.push(Value::Text(id.to_string()));
                }
            }
        }

        let order = asset_order(sort);

        let paged = sort == "nameAsc" || sort == "sizeDesc";
        if paged {
            values.push(Value::Integer(limit + 1));
            values.push(Value::Integer(offset));
        } else {
            values.push(Value::Integer(limit + 1));
        }

        let tail = if paged { " LIMIT ? OFFSET ?" } else { " LIMIT ?" };
        let sql = format!(
            "SELECT {} FROM asset WHERE {} ORDER BY {} {}",
            ASSET_COLUMNS, visible, order, tail
        );

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut items: Vec<Asset> = stmt
            .query_map(params_from_iter(values.iter()), row_to_asset)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let next_cursor = if items.len() as i64 > limit {
            items.truncate(limit as usize);
            match sort {
                "nameAsc" | "sizeDesc" => Some(format!("offset:{}", offset + limit)),
                _ => items.last().map(|a| format!("{}|{}", a.taken_at, a.id)),
            }
        } else {
            None
        };

        let mut count_values: Vec<Value> = Vec::new();
        let count_sql = format!(
            "SELECT COUNT(*) FROM asset WHERE {}",
            self.where_clause(filters, &mut count_values)
        );
        let total: i64 = conn
            .query_row(&count_sql, params_from_iter(count_values.iter()), |r| r.get(0))
            .map_err(|e| e.to_string())?;

        Ok(Page {
            items,
            next_cursor,
            total,
        })
    }

    /// 查看器胶片条：按当前筛选 / 排序取 [offset, offset + limit) 一段，可越过已加载的前 200 条。
    /// 排序与 `page` 共用 `asset_order`，这样 `neighbors().position` 就是这里的 0 基下标 + 1。
    pub fn window(&self, filters: &Filters, offset: i64, limit: i64) -> Result<AssetWindow, String> {
        let conn = self.conn()?;
        let mut count_values: Vec<Value> = Vec::new();
        let count_sql = format!(
            "SELECT COUNT(*) FROM asset WHERE {}",
            self.where_clause(filters, &mut count_values)
        );
        let total: i64 = conn
            .query_row(&count_sql, params_from_iter(count_values.iter()), |r| r.get(0))
            .map_err(|e| e.to_string())?;

        let offset = offset.clamp(0, total);
        let limit = limit.clamp(1, 500);
        let mut values: Vec<Value> = Vec::new();
        let visible = self.where_clause(filters, &mut values);
        values.push(Value::Integer(limit));
        values.push(Value::Integer(offset));
        let sql = format!(
            "SELECT {} FROM asset WHERE {} ORDER BY {} LIMIT ? OFFSET ?",
            ASSET_COLUMNS,
            visible,
            asset_order(filters.sort.as_str())
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let items: Vec<Asset> = stmt
            .query_map(params_from_iter(values.iter()), row_to_asset)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(AssetWindow {
            items,
            offset,
            total,
        })
    }

    pub fn asset(&self, id: &str) -> Result<Option<Asset>, String> {
        let conn = self.conn()?;
        let sql = format!("SELECT {} FROM asset WHERE id = ?1", ASSET_COLUMNS);
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![id], row_to_asset)
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(Ok(a)) => Ok(Some(a)),
            Some(Err(e)) => Err(e.to_string()),
            None => Ok(None),
        }
    }

    /// 按文件路径找资产：大小写不敏感，并容错 `/` 与 `\\` 混用。
    /// 资源管理器「打开方式」传来的路径不一定与扫描时写入的字符串逐字节相同。
    pub fn asset_by_path(&self, path: &str) -> Result<Option<Asset>, String> {
        let conn = self.conn()?;
        let sql = format!(
            "SELECT {} FROM asset
             WHERE path = ?1 COLLATE NOCASE
                OR REPLACE(path, '/', '\\') = REPLACE(?1, '/', '\\') COLLATE NOCASE
             LIMIT 1",
            ASSET_COLUMNS
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![path], row_to_asset)
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(Ok(a)) => Ok(Some(a)),
            Some(Err(e)) => Err(e.to_string()),
            None => Ok(None),
        }
    }

    pub fn root_id_by_path(&self, path: &str) -> Result<Option<i64>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT id FROM root WHERE path = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![path], |r| r.get::<_, i64>(0))
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(Ok(id)) => Ok(Some(id)),
            _ => Ok(None),
        }
    }

    /// 同名候选：资源管理器传来的长路径与早先扫描写入的 8.3 短路径字符串不同时，
    /// 由调用方用 `metadata::same_path` 判断是否同一个文件（Windows 路径可能同名多个目录）。
    pub fn assets_by_file_name(&self, name: &str) -> Result<Vec<Asset>, String> {
        let conn = self.conn()?;
        let sql = format!(
            "SELECT {} FROM asset WHERE file_name = ?1 COLLATE NOCASE",
            ASSET_COLUMNS
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![name], row_to_asset)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// 一次性取出某个库根（或全部）的资产，供整理台计算计划。
    ///
    /// 两万条也只有十几 MB，比逐条 IPC 传对象快得多。
    pub fn assets_for_root(&self, root_id: Option<i64>) -> Result<Vec<Asset>, String> {
        let conn = self.conn()?;
        let sql = match root_id {
            Some(_) => format!(
                "SELECT {} FROM asset WHERE root_id = ?1 AND missing = 0 AND (flags & 8) = 0",
                ASSET_COLUMNS
            ),
            None => format!(
                "SELECT {} FROM asset WHERE root_id > 0 AND missing = 0 AND (flags & 8) = 0",
                ASSET_COLUMNS
            ),
        };
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = match root_id {
            Some(id) => stmt.query_map(params![id], row_to_asset),
            None => stmt.query_map([], row_to_asset),
        }
        .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// 堆叠成员（用于详情面板）
    pub fn stack_members(&self, id: &str) -> Result<Vec<Asset>, String> {
        let conn = self.conn()?;
        let sql = format!(
            "SELECT {} FROM asset WHERE id = ?1 OR stack_id = ?1 ORDER BY id",
            ASSET_COLUMNS
        );
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![id], row_to_asset)
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn neighbors(&self, id: &str, filters: &Filters) -> Result<Neighbors, String> {
        // 顺序很重要：asset() 自己会拿一次锁。
        // 如果先拿 conn 再调 asset()，std::sync::Mutex 重入会死锁——
        // 表现就是「打开图片 / 视频直接卡死」，而且整个索引都被锁住。
        let Some(current) = self.asset(id)? else {
            return Ok(Neighbors {
                prev: None,
                next: None,
                position: 0,
                total: 0,
            });
        };

        let conn = self.conn()?;

        let mut values: Vec<Value> = Vec::new();
        let visible = self.where_clause(filters, &mut values);

        let asc = filters.sort == "takenAsc";
        let cmp_prev = if asc { "<" } else { ">" };
        let cmp_next = if asc { ">" } else { "<" };
        let order_prev = if asc { "DESC" } else { "ASC" };
        let order_next = if asc { "ASC" } else { "DESC" };

        let pick = |cmp: &str, order: &str| -> Result<Option<String>, String> {
            let mut v = values.clone();
            v.push(Value::Text(current.taken_at.clone()));
            v.push(Value::Text(current.taken_at.clone()));
            v.push(Value::Text(current.id.clone()));
            let sql = format!(
                "SELECT id FROM asset WHERE {} AND (taken_at {} ? OR (taken_at = ? AND id {} ?))
                 ORDER BY taken_at {}, id {} LIMIT 1",
                visible, cmp, cmp, order, order
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let mut rows = stmt
                .query_map(params_from_iter(v.iter()), |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            match rows.next() {
                Some(Ok(id)) => Ok(Some(id)),
                _ => Ok(None),
            }
        };

        let next = pick(cmp_next, order_next)?;
        let prev = pick(cmp_prev, order_prev)?;

        let total: i64 = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM asset WHERE {}", visible),
                params_from_iter(values.iter()),
                |r| r.get(0),
            )
            .unwrap_or(0);

        let count_sql = format!(
            "SELECT COUNT(*) FROM asset WHERE {} AND (taken_at > ? OR (taken_at = ? AND id >= ?))",
            visible
        );
        let mut v = values;
        v.push(Value::Text(current.taken_at.clone()));
        v.push(Value::Text(current.taken_at.clone()));
        v.push(Value::Text(current.id.clone()));
        let position: i64 = conn
            .query_row(&count_sql, params_from_iter(v.iter()), |r| r.get(0))
            .unwrap_or(0);

        Ok(Neighbors {
            prev,
            next,
            position,
            total,
        })
    }

    pub fn set_flag(&self, ids: &[String], flag: i64, on: bool) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut n = 0;
        {
            let sql = if on {
                "UPDATE asset SET flags = flags | ?1 WHERE id = ?2"
            } else {
                "UPDATE asset SET flags = (flags | ?1) & ~?1 WHERE id = ?2"
            };
            let mut stmt = tx.prepare(sql).map_err(|e| e.to_string())?;
            for id in ids {
                n += stmt.execute(params![flag, id]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn set_thumb_state(&self, id: &str, state: &str, err: Option<&str>) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE asset SET thumb_state = ?1, thumb_err = ?2 WHERE id = ?3",
            params![state, err, id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn reset_thumb_states(&self) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("UPDATE asset SET thumb_state = 'pending', thumb_err = NULL", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /* ---------------- 编辑参数 ---------------- */

    pub fn edit_get(&self, asset_id: &str) -> Result<Option<(String, String)>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare("SELECT params, hash FROM asset_edit WHERE asset_id = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt
            .query_map(params![asset_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        match rows.next() {
            Some(Ok(row)) => Ok(Some(row)),
            Some(Err(e)) => Err(e.to_string()),
            None => Ok(None),
        }
    }

    pub fn edit_save(&self, asset_id: &str, params_json: &str, hash: &str) -> Result<(), String> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO asset_edit(asset_id, params, hash, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(asset_id) DO UPDATE SET params = excluded.params, hash = excluded.hash,
                updated_at = excluded.updated_at",
            params![asset_id, params_json, hash, now_iso()],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE asset SET edit_hash = ?1, edited = ?2 WHERE id = ?3",
            params![hash, if hash.is_empty() { 0 } else { 1 }, asset_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn edit_reset(&self, asset_id: &str) -> Result<(), String> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM asset_edit WHERE asset_id = ?1", params![asset_id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE asset SET edit_hash = '', edited = 0 WHERE id = ?1",
            params![asset_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// 执行整理后回写路径（catalog 与整理台联动）
    pub fn rekey_path(&self, old_path: &str, new_path: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute(
            "UPDATE asset SET path = ?1, missing = 0 WHERE path = ?2",
            params![new_path, old_path],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /* ---------------- 相册 ---------------- */

    pub fn albums(&self) -> Result<Vec<Album>, String> {
        let conn = self.conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT a.id, a.name, a.kind, a.cover_id, a.query_json, a.created_at,
                        (SELECT COUNT(*) FROM album_item i WHERE i.album_id = a.id)
                 FROM album a ORDER BY a.sort, a.created_at",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Album {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    kind: row.get(2)?,
                    cover_id: row.get(3)?,
                    query_json: row.get(4)?,
                    created_at: row.get(5)?,
                    count: row.get(6)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn album_create(&self, name: &str) -> Result<Album, String> {
        let conn = self.conn()?;
        let created = now_iso();
        let id = crate::metadata::photo_id(&format!("album:{name}:{created}"));
        let sort: i64 = conn
            .query_row("SELECT COALESCE(MAX(sort), 0) + 1 FROM album", [], |r| r.get(0))
            .unwrap_or(1);
        conn.execute(
            "INSERT INTO album(id, name, kind, created_at, sort) VALUES (?1, ?2, 'manual', ?3, ?4)",
            params![id, name, created, sort],
        )
        .map_err(|e| e.to_string())?;
        Ok(Album {
            id,
            name: name.to_string(),
            kind: "manual".to_string(),
            cover_id: None,
            query_json: None,
            created_at: created,
            count: 0,
        })
    }

    pub fn album_rename(&self, id: &str, name: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("UPDATE album SET name = ?1 WHERE id = ?2", params![name, id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn album_delete(&self, id: &str) -> Result<(), String> {
        let conn = self.conn()?;
        conn.execute("DELETE FROM album_item WHERE album_id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM album WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn album_add(&self, album_id: &str, ids: &[String]) -> Result<usize, String> {
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut n = 0;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR IGNORE INTO album_item(album_id, asset_id, added_at)
                     VALUES (?1, ?2, ?3)",
                )
                .map_err(|e| e.to_string())?;
            let now = now_iso();
            for id in ids {
                n += stmt.execute(params![album_id, id, now]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn album_remove(&self, album_id: &str, ids: &[String]) -> Result<usize, String> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut n = 0;
        {
            let mut stmt = tx
                .prepare("DELETE FROM album_item WHERE album_id = ?1 AND asset_id = ?2")
                .map_err(|e| e.to_string())?;
            for id in ids {
                n += stmt.execute(params![album_id, id]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    /* ---------------- SQL 片段 ---------------- */

    fn where_clause(&self, f: &Filters, values: &mut Vec<Value>) -> String {
        let mut parts: Vec<String> = vec![
            // root_id = 0 是「从资源管理器直接打开」的散图：只要不进入相册时间流 / 胶片条 /
            // 整理台 / 邻居查找，但仍保留在 asset 表里供 thumb://、编辑、导出使用。
            "root_id > 0".to_string(),
            "missing = 0".to_string(),
            "(flags & 8) = 0".to_string(),
            "(stack_id IS NULL OR (flags & 4) != 0)".to_string(),
        ];

        if f.hidden {
            parts.push("(flags & 2) != 0".to_string());
        } else {
            parts.push("(flags & 2) = 0".to_string());
        }

        if f.favorites {
            parts.push("(flags & 1) != 0".to_string());
        }

        if let Some(root) = f.root_id {
            parts.push("root_id = ?".to_string());
            values.push(Value::Integer(root));
        }

        if let Some(kind) = f.kind.as_deref() {
            match kind {
                "video" => parts.push("kind = 'video'".to_string()),
                "raw" => parts.push("kind = 'raw'".to_string()),
                "pano" => parts.push("(flags & 16) != 0".to_string()),
                "live" => parts.push("(flags & 32) != 0".to_string()),
                "photo" => parts.push("kind IN ('image','raw')".to_string()),
                other if !other.is_empty() => {
                    parts.push("kind = ?".to_string());
                    values.push(Value::Text(other.to_string()));
                }
                _ => {}
            }
        }

        if let Some(device) = f.device.as_deref().filter(|d| !d.is_empty()) {
            parts.push("device = ?".to_string());
            values.push(Value::Text(device.to_string()));
        }

        if let Some(year) = f.year.as_deref().filter(|y| !y.is_empty()) {
            parts.push("substr(taken_at,1,4) = ?".to_string());
            values.push(Value::Text(year.to_string()));
        }

        if let Some(month) = f.month.as_deref().filter(|m| !m.is_empty()) {
            parts.push("substr(taken_at,6,2) = ?".to_string());
            values.push(Value::Text(month.to_string()));
        }

        if let Some(album) = f.album_id.as_deref().filter(|a| !a.is_empty()) {
            parts.push("id IN (SELECT asset_id FROM album_item WHERE album_id = ?)".to_string());
            values.push(Value::Text(album.to_string()));
        }

        for token in f.q.split_whitespace() {
            if let Some(rest) = token.strip_prefix("is:") {
                match rest {
                    "video" => parts.push("kind = 'video'".to_string()),
                    "raw" => parts.push("kind = 'raw'".to_string()),
                    "photo" => parts.push("kind IN ('image','raw')".to_string()),
                    "live" => parts.push("(flags & 32) != 0".to_string()),
                    "pano" => parts.push("(flags & 16) != 0".to_string()),
                    "fav" | "favorite" => parts.push("(flags & 1) != 0".to_string()),
                    "hidden" => parts.push("(flags & 2) != 0".to_string()),
                    _ => {}
                }
            } else if let Some(rest) = token.strip_prefix("year:") {
                parts.push("substr(taken_at,1,4) = ?".to_string());
                values.push(Value::Text(rest.to_string()));
            } else if let Some(rest) = token.strip_prefix("ext:") {
                parts.push("lower(ext) = ?".to_string());
                values.push(Value::Text(rest.trim_start_matches('.').to_lowercase()));
            } else if let Some(rest) = token.strip_prefix("camera:") {
                parts.push("lower(IFNULL(camera,'')) LIKE ?".to_string());
                values.push(Value::Text(format!("%{}%", rest.to_lowercase())));
            } else if let Some(rest) = token.strip_prefix("device:") {
                parts.push("lower(device) = ?".to_string());
                values.push(Value::Text(rest.to_lowercase()));
            } else if let Ok(month) = parse_month_token(token) {
                parts.push("substr(taken_at,1,7) = ?".to_string());
                values.push(Value::Text(month));
            } else {
                let like = format!("%{}%", token.to_lowercase());
                parts.push(
                    "(lower(file_name) LIKE ? OR lower(path) LIKE ? OR lower(IFNULL(camera,'')) LIKE ?)"
                        .to_string(),
                );
                values.push(Value::Text(like.clone()));
                values.push(Value::Text(like.clone()));
                values.push(Value::Text(like));
            }
        }

        parts.join(" AND ")
    }
}

fn row_to_asset(row: &rusqlite::Row<'_>) -> rusqlite::Result<Asset> {
    Ok(Asset {
        id: row.get(0)?,
        root_id: row.get(1)?,
        path: row.get(2)?,
        file_name: row.get(3)?,
        stem: row.get(4)?,
        rel_dir: row.get(5)?,
        kind: row.get(6)?,
        ext: row.get(7)?,
        size: row.get(8)?,
        mtime: row.get(9)?,
        fingerprint: row.get(10)?,
        taken_at: row.get(11)?,
        taken_src: row.get(12)?,
        width: row.get(13)?,
        height: row.get(14)?,
        duration_ms: row.get(15)?,
        codec: row.get(16)?,
        camera: row.get(17)?,
        device: row.get(18)?,
        flags: row.get(19)?,
        thumb_state: row.get(20)?,
        stack_id: row.get(21)?,
        missing: row.get(22)?,
        has_exif: row.get::<_, i64>(23)? != 0,
        edit_hash: row.get::<_, Option<String>>(24)?.unwrap_or_default(),
        edited: row.get::<_, i64>(25).unwrap_or(0) != 0,
    })
}

fn parse_month_token(token: &str) -> Result<String, ()> {
    let bytes = token.as_bytes();
    if bytes.len() == 7 && bytes[4] == b'-' && bytes[..4].iter().all(u8::is_ascii_digit) {
        let m = &token[5..];
        if m.parse::<u32>().map(|v| (1..=12).contains(&v)).unwrap_or(false) {
            return Ok(token.to_string());
        }
    }
    Err(())
}

fn now_iso() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn migrate(conn: &Connection) -> Result<(), String> {
    let version: i64 = conn
        .query_row(
            "SELECT COALESCE((SELECT CAST(v AS INTEGER) FROM meta WHERE k = 'schema_version'), 0)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);

    if version < 1 {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS root(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT UNIQUE NOT NULL,
                added_at TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1
            );
            CREATE TABLE IF NOT EXISTS asset(
                id TEXT PRIMARY KEY,
                root_id INTEGER NOT NULL,
                path TEXT NOT NULL UNIQUE,
                file_name TEXT NOT NULL,
                stem TEXT NOT NULL DEFAULT '',
                rel_dir TEXT NOT NULL DEFAULT '',
                kind TEXT NOT NULL,
                ext TEXT NOT NULL,
                size INTEGER NOT NULL,
                mtime INTEGER NOT NULL,
                fingerprint TEXT NOT NULL DEFAULT '',
                taken_at TEXT NOT NULL,
                taken_src TEXT NOT NULL,
                width INTEGER,
                height INTEGER,
                duration_ms INTEGER,
                codec TEXT,
                camera TEXT,
                device TEXT NOT NULL DEFAULT '',
                flags INTEGER NOT NULL DEFAULT 0,
                thumb_state TEXT NOT NULL DEFAULT 'pending',
                thumb_err TEXT,
                stack_id TEXT,
                missing INTEGER NOT NULL DEFAULT 0,
                has_exif INTEGER NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_asset_time ON asset(missing, taken_at DESC);
            CREATE INDEX IF NOT EXISTS idx_asset_kind ON asset(kind, taken_at DESC);
            CREATE INDEX IF NOT EXISTS idx_asset_device ON asset(device, taken_at DESC);
            CREATE INDEX IF NOT EXISTS idx_asset_stack ON asset(stack_id);
            CREATE INDEX IF NOT EXISTS idx_asset_stem ON asset(root_id, stem);

            CREATE TABLE IF NOT EXISTS album(
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL DEFAULT 'manual',
                cover_id TEXT,
                query_json TEXT,
                created_at TEXT NOT NULL,
                sort INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS album_item(
                album_id TEXT NOT NULL,
                asset_id TEXT NOT NULL,
                added_at TEXT NOT NULL,
                position INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY(album_id, asset_id)
            );
            CREATE TABLE IF NOT EXISTS sidecar(
                asset_id TEXT NOT NULL,
                path TEXT NOT NULL,
                kind TEXT NOT NULL,
                PRIMARY KEY(asset_id, path)
            );
            INSERT OR REPLACE INTO meta(k, v) VALUES ('schema_version', '1');
            "#,
        )
        .map_err(|e| format!("建表失败: {e}"))?;
    }

    if version < 2 {
        // v2：非破坏性编辑参数 + 素材上的编辑标记
        if !column_exists(conn, "asset", "edited")? {
            conn.execute("ALTER TABLE asset ADD COLUMN edited INTEGER NOT NULL DEFAULT 0", [])
                .map_err(|e| e.to_string())?;
        }
        if !column_exists(conn, "asset", "edit_hash")? {
            conn.execute(
                "ALTER TABLE asset ADD COLUMN edit_hash TEXT NOT NULL DEFAULT ''",
                [],
            )
            .map_err(|e| e.to_string())?;
        }
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS asset_edit(
                asset_id TEXT PRIMARY KEY,
                params TEXT NOT NULL,
                hash TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            INSERT OR REPLACE INTO meta(k, v) VALUES ('schema_version', '2');
            "#,
        )
        .map_err(|e| format!("编辑表创建失败: {e}"))?;
    }

    Ok(())
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?;
    for row in rows {
        if row.map_err(|e| e.to_string())? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::photo_id;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEQ: AtomicUsize = AtomicUsize::new(0);

    struct TempDb(std::path::PathBuf);
    impl TempDb {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "camerag-catalog-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).unwrap();
            TempDb(p)
        }
        fn db(&self) -> Db {
            Db::open(&self.0.join("catalog.db")).unwrap()
        }
    }
    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn asset(path: &str, taken: &str, kind: &str, flags: i64) -> Asset {
        let p = std::path::Path::new(path);
        Asset {
            id: photo_id(path),
            root_id: 1,
            path: path.to_string(),
            file_name: p.file_name().unwrap().to_string_lossy().to_string(),
            stem: p.file_stem().unwrap().to_string_lossy().to_string(),
            kind: kind.to_string(),
            ext: path.rsplit('.').next().unwrap_or("").to_string(),
            taken_at: taken.to_string(),
            device: "camera".to_string(),
            flags,
            has_exif: true,
            ..Asset::default()
        }
    }

    #[test]
    fn buckets_and_cursor_paging() {
        let t = TempDb::new();
        let db = t.db();
        db.upsert_assets(&[
            asset("D:/p/a.jpg", "2024-03-09T10:00:00", "image", 0),
            asset("D:/p/b.mp4", "2024-03-02T10:00:00", "video", 0),
            asset("D:/p/c.jpg", "2023-12-31T10:00:00", "image", 0),
        ])
        .unwrap();

        let index = db.index(&Filters::default()).unwrap();
        assert_eq!(index.total, 3);
        assert_eq!(index.videos, 1);
        assert_eq!(index.buckets.len(), 2);
        assert_eq!(index.buckets[0].year, "2024");
        assert_eq!(index.buckets[0].month, "03");
        assert_eq!(index.buckets[0].count, 2);

        let first = db.page(&Filters::default(), None, 2).unwrap();
        assert_eq!(first.items.len(), 2);
        assert_eq!(first.items[0].file_name, "a.jpg");
        assert!(first.next_cursor.is_some());

        let second = db
            .page(&Filters::default(), first.next_cursor.as_deref(), 2)
            .unwrap();
        assert_eq!(second.items.len(), 1);
        assert_eq!(second.items[0].file_name, "c.jpg");
        assert!(second.next_cursor.is_none());
    }

    #[test]
    fn filters_favorite_kind_and_search() {
        let t = TempDb::new();
        let db = t.db();
        db.upsert_assets(&[
            asset("D:/p/a.jpg", "2024-03-09T10:00:00", "image", FAVORITE),
            asset("D:/p/b.mp4", "2024-03-02T10:00:00", "video", 0),
        ])
        .unwrap();

        let fav = Filters {
            favorites: true,
            ..Default::default()
        };
        assert_eq!(db.page(&fav, None, 10).unwrap().total, 1);

        let video = Filters {
            kind: Some("video".into()),
            ..Default::default()
        };
        let page = db.page(&video, None, 10).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].file_name, "b.mp4");

        let search = Filters {
            q: "a.jpg".into(),
            ..Default::default()
        };
        assert_eq!(db.page(&search, None, 10).unwrap().total, 1);

        let year = Filters {
            q: "year:2023".into(),
            ..Default::default()
        };
        assert_eq!(db.page(&year, None, 10).unwrap().total, 0);

        let month = Filters {
            q: "2024-03".into(),
            ..Default::default()
        };
        assert_eq!(db.page(&month, None, 10).unwrap().total, 2);
    }

    #[test]
    fn albums_keep_membership() {
        let t = TempDb::new();
        let db = t.db();
        let a = asset("D:/p/a.jpg", "2024-03-09T10:00:00", "image", 0);
        let b = asset("D:/p/b.jpg", "2024-03-02T10:00:00", "image", 0);
        db.upsert_assets(&[a.clone(), b.clone()]).unwrap();

        let album = db.album_create("旅行").unwrap();
        assert_eq!(album.count, 0);

        let added = db.album_add(&album.id, &[a.id.clone(), b.id.clone()]).unwrap();
        assert_eq!(added, 2);
        db.album_add(&album.id, &[a.id.clone()]).unwrap();
        assert_eq!(db.albums().unwrap()[0].count, 2, "重复加入不应翻倍");

        let filters = Filters {
            album_id: Some(album.id.clone()),
            ..Default::default()
        };
        assert_eq!(db.page(&filters, None, 10).unwrap().total, 2);

        db.album_remove(&album.id, &[a.id.clone()]).unwrap();
        assert_eq!(db.page(&filters, None, 10).unwrap().total, 1);
    }

    /// 查看器的上一张 / 下一张：必须能重入安全地跑完（回归：曾因二次加锁死锁）
    #[test]
    fn neighbors_returns_prev_next_and_position() {
        let t = TempDb::new();
        let db = t.db();
        let a = asset("D:/p/a.jpg", "2024-03-09T10:00:00", "image", 0);
        let b = asset("D:/p/b.jpg", "2024-03-08T10:00:00", "image", 0);
        let c = asset("D:/p/c.jpg", "2024-03-07T10:00:00", "image", 0);
        db.upsert_assets(&[a.clone(), b.clone(), c.clone()]).unwrap();

        let around = db.neighbors(&b.id, &Filters::default()).unwrap();
        assert_eq!(around.total, 3);
        assert_eq!(around.position, 2);
        assert_eq!(around.prev.as_deref(), Some(a.id.as_str()));
        assert_eq!(around.next.as_deref(), Some(c.id.as_str()));

        let first = db.neighbors(&a.id, &Filters::default()).unwrap();
        assert!(first.prev.is_none());
        assert_eq!(first.position, 1);

        let missing = db.neighbors("nope", &Filters::default()).unwrap();
        assert_eq!(missing.total, 0);
        assert!(missing.prev.is_none() && missing.next.is_none());
    }

    /// 胶片条的数据窗口：可越过前 200 条分页，顺序必须和 page / neighbors 一致
    #[test]
    fn window_pages_through_whole_library_in_page_order() {
        let t = TempDb::new();
        let db = t.db();
        // 260 条：i 越大越新，所以默认 takenDesc 的顺序是 items[259], items[258], …
        let items: Vec<Asset> = (0..260)
            .map(|i| {
                asset(
                    &format!("D:/p/{i:03}.jpg"),
                    &format!("2024-01-01T00:{:02}:{:02}", i / 60, i % 60),
                    "image",
                    0,
                )
            })
            .collect();
        db.upsert_assets(&items).unwrap();

        let filters = Filters::default();
        let first_page = db.page(&filters, None, 200).unwrap();
        assert_eq!(first_page.items.len(), 200, "相册分页仍是每页 200 条");
        assert!(first_page.next_cursor.is_some());

        let all = db.window(&filters, 0, 500).unwrap();
        assert_eq!(all.total, 260);
        assert_eq!(all.items.len(), 260);
        assert_eq!(all.items[0].id, items[259].id);
        assert_eq!(all.items[59].id, items[200].id);
        assert_eq!(all.items[259].id, items[0].id);

        // 越过第 200 条：查到的必须是分页没加载过的 items[59] … items[0]
        let tail = db.window(&filters, 200, 80).unwrap();
        assert_eq!(tail.total, 260);
        assert_eq!(tail.offset, 200);
        assert_eq!(tail.items.len(), 60);
        assert_eq!(tail.items[0].id, items[59].id);
        assert_eq!(tail.items[59].id, items[0].id);
        assert!(first_page.items.iter().all(|p| !tail.items.iter().any(|w| w.id == p.id)));

        // neighbors().position 与 window 的 0 基下标对齐（第 250 张 = items[10]）
        let around = db.neighbors(&items[10].id, &filters).unwrap();
        assert_eq!(around.position, 250);
        let one = db.window(&filters, around.position - 1, 1).unwrap();
        assert_eq!(one.items.len(), 1);
        assert_eq!(one.items[0].id, items[10].id);

        // 反复往后取尾段与越界 / 负偏移 / 非法 limit 的收敛
        assert_eq!(db.window(&filters, 250, 100).unwrap().items.len(), 10);
        let past = db.window(&filters, 9999, 100).unwrap();
        assert!(past.items.is_empty());
        assert_eq!(past.offset, 260);
        assert_eq!(past.total, 260);
        let negative = db.window(&filters, -5, 10).unwrap();
        assert_eq!(negative.offset, 0);
        assert_eq!(negative.items[0].id, items[259].id);
        assert_eq!(db.window(&filters, 0, 0).unwrap().items.len(), 1);
    }

    /// 胶片条窗口要跟随当前筛选与排序，不能把藏起来的 / 别的年份也翻出来
    #[test]
    fn window_respects_filters_and_sort() {
        let t = TempDb::new();
        let db = t.db();
        db.upsert_assets(&[
            asset("D:/p/a.jpg", "2024-03-09T10:00:00", "image", FAVORITE),
            asset("D:/p/b.jpg", "2024-03-08T10:00:00", "image", HIDDEN),
            asset("D:/p/c.jpg", "2024-03-07T10:00:00", "image", 0),
            asset("D:/p/d.jpg", "2023-03-06T10:00:00", "image", 0),
            asset("D:/p/e.jpg", "2023-03-05T10:00:00", "image", FAVORITE),
        ])
        .unwrap();

        let visible = db.window(&Filters::default(), 0, 10).unwrap();
        assert_eq!(visible.total, 4, "隐藏项不计入窗口");
        assert_eq!(
            visible.items.iter().map(|a| a.file_name.as_str()).collect::<Vec<_>>(),
            vec!["a.jpg", "c.jpg", "d.jpg", "e.jpg"]
        );

        let favorites = Filters {
            favorites: true,
            ..Default::default()
        };
        let favs = db.window(&favorites, 0, 10).unwrap();
        assert_eq!(favs.total, 2);
        assert_eq!(
            favs.items.iter().map(|a| a.file_name.as_str()).collect::<Vec<_>>(),
            vec!["a.jpg", "e.jpg"]
        );

        let asc = Filters {
            sort: "takenAsc".into(),
            ..Default::default()
        };
        let oldest = db.window(&asc, 0, 2).unwrap();
        assert_eq!(
            oldest.items.iter().map(|a| a.file_name.as_str()).collect::<Vec<_>>(),
            vec!["e.jpg", "d.jpg"]
        );
        let page = db.page(&asc, None, 2).unwrap();
        assert_eq!(page.items[0].id, oldest.items[0].id);
        assert_eq!(page.items[1].id, oldest.items[1].id);
    }

    /// 年份索引必须列出全部年份；筛选只影响分桶与列表
    #[test]
    fn year_index_lists_all_years_even_when_filtered() {
        let t = TempDb::new();
        let db = t.db();
        db.upsert_assets(&[
            asset("D:/p/2024.jpg", "2024-03-09T10:00:00", "image", 0),
            asset("D:/p/2023.jpg", "2023-08-01T10:00:00", "image", 0),
            asset("D:/p/2021.jpg", "2021-01-01T10:00:00", "image", 0),
        ])
        .unwrap();

        let all = db.index(&Filters::default()).unwrap();
        assert_eq!(all.years, vec!["2024", "2023", "2021"]);

        let only_2024 = Filters {
            year: Some("2024".into()),
            ..Default::default()
        };
        let filtered = db.index(&only_2024).unwrap();
        assert_eq!(filtered.years, vec!["2024", "2023", "2021"], "年份入口不能被过滤掉");
        assert_eq!(filtered.buckets.len(), 1);
        assert_eq!(filtered.total, 1);
    }

    /// 编辑参数保存后要能读回，reset 后素材上的标记也要清掉
    #[test]
    fn edit_params_roundtrip_and_reset() {
        let t = TempDb::new();
        let db = t.db();
        db.upsert_assets(&[asset("D:/p/e.jpg", "2024-03-09T10:00:00", "image", 0)])
            .unwrap();
        let id = crate::metadata::photo_id("D:/p/e.jpg");

        assert!(db.edit_get(&id).unwrap().is_none());
        db.edit_save(&id, r#"{"version":1}"#, "abcd1234").unwrap();

        let (json, hash) = db.edit_get(&id).unwrap().unwrap();
        assert_eq!(json, r#"{"version":1}"#);
        assert_eq!(hash, "abcd1234");
        let stored = db.asset(&id).unwrap().unwrap();
        assert_eq!(stored.edit_hash, "abcd1234");
        assert!(stored.edited);

        db.edit_reset(&id).unwrap();
        assert!(db.edit_get(&id).unwrap().is_none());
        let stored = db.asset(&id).unwrap().unwrap();
        assert!(stored.edit_hash.is_empty());
        assert!(!stored.edited);
    }

    #[test]
    fn stack_hides_members_and_keeps_cover() {
        let t = TempDb::new();
        let db = t.db();
        let jpg = asset("D:/p/IMG_1.jpg", "2024-03-09T10:00:00", "image", 0);
        let raw = asset("D:/p/IMG_1.dng", "2024-03-09T10:00:01", "raw", 0);
        db.upsert_assets(&[jpg.clone(), raw.clone()]).unwrap();
        db.refresh_stacks(1).unwrap();

        let page = db.page(&Filters::default(), None, 10).unwrap();
        assert_eq!(page.total, 1, "堆叠只显示封面");
        assert_eq!(page.items[0].kind, "image", "JPG 优先作为封面");

        let members = db.stack_members(&jpg.id).unwrap();
        assert_eq!(members.len(), 2, "详情里能看到两个成员");
    }

    /// 两万条规模：写入、分桶、分页都要在毫秒级，否则相册一打开就卡
    #[test]
    fn index_scales_to_twenty_thousand() {
        use std::time::Instant;

        let t = TempDb::new();
        let db = t.db();

        let assets: Vec<Asset> = (0..20000)
            .map(|i| {
                let year = 2018 + (i % 7);
                let month = 1 + (i % 12);
                let day = 1 + (i % 28);
                asset(
                    &format!("D:/big/{i}.jpg"),
                    &format!("{year}-{month:02}-{day:02}T10:00:00"),
                    "image",
                    0,
                )
            })
            .collect();

        let t0 = Instant::now();
        db.upsert_assets(&assets).unwrap();
        let insert = t0.elapsed();

        let t1 = Instant::now();
        let index = db.index(&Filters::default()).unwrap();
        let page = db.page(&Filters::default(), None, 200).unwrap();
        let query = t1.elapsed();

        let t2 = Instant::now();
        let all = db.assets_for_root(None).unwrap();
        let scan = t2.elapsed();

        // 查看器每次打开都会调 neighbors：两万条下必须够快
        let t3 = Instant::now();
        let around = db.neighbors(&assets[100].id, &Filters::default()).unwrap();
        let neighbors = t3.elapsed();

        assert_eq!(index.total, 20000);
        assert_eq!(page.items.len(), 200);
        assert!(page.next_cursor.is_some());
        assert_eq!(all.len(), 20000);
        assert!(around.next.is_some());

        eprintln!(
            "20k: insert {:?}, index+page {:?}, assets_for_root {:?}, neighbors {:?}",
            insert, query, scan, neighbors
        );
        assert!(
            query.as_millis() < 1500,
            "20k 分桶与分页过慢: {:?}",
            query
        );
        assert!(
            neighbors.as_millis() < 300,
            "20k 查看器切图过慢: {:?}",
            neighbors
        );
    }
}
