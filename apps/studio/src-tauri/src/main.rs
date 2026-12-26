// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use sarvam_studio_tauri::commands::*;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Same folder as any app that embeds Studio (such as Sarvam Desktop), so teams open in either.
            let home = std::env::var_os("SARVAM_HOME")
                .filter(|v| !v.is_empty())
                .map(std::path::PathBuf::from)
                .unwrap_or(app.path().home_dir()?.join(".sarvam"));
            std::fs::create_dir_all(&home)?;
            app.manage(sarvam_studio_tauri::StudioHost::new(home));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            studio_list,
            studio_load,
            studio_save,
            studio_create,
            studio_delete,
            studio_resources,
            studio_create_skill,
            studio_get_skill,
            studio_update_skill,
            studio_skill_usage,
            studio_delete_skill,
            studio_set_token,
            studio_has_token,
            studio_has_api_key,
            studio_set_api_key,
            studio_deploy,
            studio_export_runnable,
            studio_undeploy,
            studio_status,
            studio_open_url,
            studio_import,
            studio_export,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sarvam Studio");
}
