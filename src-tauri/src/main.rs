#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod catalog;
mod commands;
mod edit;
mod entry;
mod executor;
mod metadata;
mod policy;
mod protocol;
mod scanner;
mod thumbs;
mod undo;

use scanner::AppState;
use std::path::{Path, PathBuf};
use tauri::{Emitter, Manager};

/// 把命令行 / 单实例转发过来的文件路径压进队列，等前端来取。
fn queue_files(app: &tauri::AppHandle, files: Vec<PathBuf>) -> bool {
    if files.is_empty() {
        return false;
    }
    let queue = app.state::<entry::OpenQueue>();
    for path in files {
        queue.push(path.to_string_lossy().into_owned());
    }
    true
}

fn focus_main(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn main() {
    tauri::Builder::default()
        // 单实例必须最先注册：再次双击图片时，第二次启动的参数（argv 里带图片路径）
        // 会被转发给已在运行的窗口，而不是再开一个对着同一份 catalog.db 的进程。
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            queue_files(app, entry::file_args(&args, Path::new(&cwd)));
            let _ = app.emit("open-file", ());
            focus_main(app);
        }))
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
            app.manage(entry::OpenQueue::default());
            // 冷启动时双击文件 /「打开方式」会把图片路径作为第一个参数传进来。
            let cwd = std::env::current_dir().unwrap_or_default();
            let args: Vec<String> = std::env::args().collect();
            queue_files(app.handle(), entry::file_args(&args, &cwd));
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
            commands::open_file_path,
            commands::take_open_requests,
            commands::open_default_apps_settings,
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
