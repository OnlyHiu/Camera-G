#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod commands;
mod edit;
mod executor;
mod metadata;
mod policy;
mod protocol;
mod scanner;
mod thumbs;
mod undo;

use scanner::AppState;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // 关键：协议回调默认在 WebView 的 UI 线程上执行。解码一张 24MP 照片要几百毫秒，
        // 同步做会让整个界面卡死，所以一律丢进阻塞线程池，生成完再 respond。
        .register_asynchronous_uri_scheme_protocol("thumb", |ctx, request, responder| {
            let inner = ctx.app_handle().state::<AppState>().shared();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(protocol::thumb(&inner, &request));
            });
        })
        .register_asynchronous_uri_scheme_protocol("media", |ctx, request, responder| {
            let inner = ctx.app_handle().state::<AppState>().shared();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(protocol::media(&inner, &request));
            });
        })
        .register_asynchronous_uri_scheme_protocol("edit", |ctx, request, responder| {
            let inner = ctx.app_handle().state::<AppState>().shared();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(protocol::edit_preview(&inner, &request));
            });
        })
        .setup(|app| {
            // CAMERAG_DATA_DIR 可把索引与缓存指到别的目录：
            // 用于便携模式，也避免开发 / 测试时碰到真实用户的库。
            let dir = match std::env::var_os("CAMERAG_DATA_DIR") {
                Some(custom) => std::path::PathBuf::from(custom),
                None => app
                    .path()
                    .app_data_dir()
                    .unwrap_or_else(|_| std::env::temp_dir().join("photosorter")),
            };
            std::fs::create_dir_all(&dir).ok();
            app.manage(AppState::new(dir)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // 整理台
            commands::scan_folder,
            commands::get_default_rules,
            commands::get_app_rules,
            commands::load_rules,
            commands::save_rules,
            commands::save_rules_to,
            commands::preview_sort,
            commands::preview_library,
            commands::execute_sort,
            commands::undo_last,
            commands::list_undo_batches,
            commands::load_image_thumbnail,
            commands::get_app_version,
            commands::template_variables,
            commands::parse_rules_text,
            commands::app_paths,
            commands::get_settings,
            commands::save_settings,
            commands::clear_cache,
            commands::default_rules_toml,
            commands::reveal_path,
            // 相册
            commands::library_roots,
            commands::library_add_root,
            commands::library_remove_root,
            commands::timeline_index,
            commands::assets_page,
            commands::asset_detail,
            commands::asset_stack,
            commands::asset_neighbors,
            commands::assets_window,
            commands::set_flag,
            commands::albums_list,
            commands::album_create,
            commands::album_rename,
            commands::album_delete,
            commands::album_add,
            commands::album_remove,
            commands::thumb_stats,
            commands::thumb_gc,
            commands::diagnose_file,
            commands::open_external,
            // 编辑
            commands::edit_get,
            commands::edit_save,
            commands::edit_reset,
            commands::edit_export,
            commands::save_video_frame,
        ])
        .run(tauri::generate_context!())
        .expect("启动 Camera G 失败");
}
