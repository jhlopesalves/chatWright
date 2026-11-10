//! Native application startup and command registration.

mod attachments;
#[cfg(test)]
mod batch_c1_tests;
#[cfg(test)]
mod batch_c_tests;
#[cfg(test)]
mod branding_tests;
mod commands;
mod cost;
mod db;
mod extraction;
mod generation;
#[cfg(test)]
mod loop_tests;
mod orchestration;
mod providers;
mod state;
mod surface_tools;
mod surfaces;
mod tools;
mod web;

use generation::Generations;
use state::AppState;
use std::sync::{Arc, Mutex};
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let database = Arc::new(db::open(&dir.join("personal-chat.sqlite3"))?);
            let attachments = attachments::Store::new(dir.join("attachments"))?;
            attachments.startup_cleanup(&database)?;
            let client = reqwest::Client::builder().build()?;
            app.manage(AppState {
                tools: Arc::new(crate::surface_tools::registry(database.clone())?),
                db: database,
                attachments,
                client,
                generations: Arc::new(Mutex::new(Generations::default())),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::platform::artifact_execution_available,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::library::list_assistants,
            commands::library::save_assistant,
            commands::library::delete_assistant,
            commands::library::delete_assistant_with_conversations,
            commands::library::list_folders,
            commands::library::save_folder,
            commands::library::delete_folder,
            commands::conversations::list_conversations,
            commands::chat::start_chat,
            commands::conversations::update_conversation,
            commands::conversations::delete_conversation,
            commands::conversations::list_messages,
            commands::conversations::message_page,
            commands::conversations::generation_result,
            commands::conversations::search_conversations,
            commands::attachments::attachment_preview,
            commands::models::list_models,
            commands::models::refresh_models,
            commands::chat::quick_chat_route,
            commands::usage::usage_summary,
            commands::chat::send_chat,
            commands::chat::begin_chat_operation,
            commands::chat::release_chat_operation,
            commands::chat::stop_chat,
            commands::conversations::branch_conversation,
            commands::attachments::attachment_platform,
            commands::attachments::begin_attachment,
            commands::attachments::append_attachment,
            commands::attachments::append_attachment_base64,
            commands::attachments::finish_attachment,
            commands::attachments::abort_attachment,
            commands::attachments::discard_attachments,
            commands::attachments::attachment_image
        ])
        .run(tauri::generate_context!())
        .expect("Tauri application failed to start");
}
