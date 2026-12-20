// 标志位是数据库与前端共享的约定；部分位在查询里用字面量表达，保留命名以便阅读。
#![allow(dead_code)]

use serde::{Deserialize, Serialize};

/* 资产标志位 */
pub const FAVORITE: i64 = 1;
pub const HIDDEN: i64 = 2;
pub const STACK_COVER: i64 = 4;
pub const SIDECAR: i64 = 8;
pub const PANORAMA: i64 = 16;
pub const LIVE: i64 = 32;

/// 一条媒体记录（数据库行 + 前端 DTO）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Asset {
    pub id: String,
    pub root_id: i64,
    pub path: String,
    pub file_name: String,
    pub stem: String,
    pub rel_dir: String,
    /// image | video | raw
    pub kind: String,
    pub ext: String,
    pub size: i64,
    pub mtime: i64,
    /// 内容指纹（缩略图缓存键）
    pub fingerprint: String,
    /// 本地朴素时间 YYYY-MM-DDTHH:MM:SS，永不为空
    pub taken_at: String,
    /// exif | filename | modified
    pub taken_src: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub duration_ms: Option<i64>,
    pub codec: Option<String>,
    pub camera: Option<String>,
    /// dji | apple | gopro | insta360 | camera | other
    pub device: String,
    pub flags: i64,
    pub thumb_state: String,
    pub stack_id: Option<String>,
    pub missing: i64,
    pub has_exif: bool,
    /// 当前编辑参数 hash；空表示未编辑
    pub edit_hash: String,
    pub edited: bool,
}

impl Asset {
    pub fn has(&self, flag: i64) -> bool {
        self.flags & flag != 0
    }
}/// 时间流分桶（年 / 月）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    pub year: String,
    pub month: String,
    pub count: i64,
    pub videos: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counted {
    pub key: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineIndex {
    pub buckets: Vec<Bucket>,
    pub total: i64,
    pub videos: i64,
    pub photos: i64,
    pub raw: i64,
    pub devices: Vec<Counted>,
    pub years: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub items: Vec<Asset>,
    pub next_cursor: Option<String>,
    pub total: i64,
}

/// 查看器胶片条按序号取的一段（offset 从 0 开始，顺序与 page 一致）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetWindow {
    pub items: Vec<Asset>,
    pub offset: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Root {
    pub id: i64,
    pub path: String,
    pub added_at: String,
    pub enabled: bool,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub cover_id: Option<String>,
    pub query_json: Option<String>,
    pub created_at: String,
    pub count: i64,
}

/// 查询条件（前端 → 后端）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filters {
    pub root_id: Option<i64>,
    pub kind: Option<String>,
    pub year: Option<String>,
    pub month: Option<String>,
    pub device: Option<String>,
    pub album_id: Option<String>,
    pub favorites: bool,
    pub hidden: bool,
    /// takenDesc（默认）| takenAsc | nameAsc | sizeDesc
    pub sort: String,
    /// 搜索串，支持 is: / year: / camera: / ext: 与普通词
    pub q: String,
}

impl Filters {
    /// 该筛选是否只针对某一个月（前端据此决定是否显示吸顶月头）
    pub fn is_month_scope(&self) -> bool {
        self.year.is_some() && self.month.is_some()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Neighbors {
    pub prev: Option<String>,
    pub next: Option<String>,
    pub position: i64,
    pub total: i64,
}
