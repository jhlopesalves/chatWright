//! Stable persistence interface backed by focused SQLite domain modules.
//!
//! Callers use these re-exports; transaction ownership stays with domain operations.

mod assistants;
mod connection;
mod conversations;
mod folders;
mod messages;
mod models;
#[cfg(any(test, feature = "experimental-sync"))]
pub(crate) mod portable;
mod search;
mod settings;
pub(crate) mod surfaces;
mod tool_runs;
pub use surfaces::{create_surface, validate_activity_source, MessageSurface};
mod usage;
pub use tool_runs::{request_tool_run, update_tool_run};

#[cfg(test)]
mod test_support;

#[cfg(test)]
#[path = "tests/conversation_patch.rs"]
mod conversation_patch;
#[cfg(test)]
#[path = "tests/turn_acceptance.rs"]
mod turn_acceptance;

pub use assistants::{
    delete_assistant, delete_assistant_with_conversations, get_assistant, list_assistants,
    save_assistant, Assistant, AssistantInput,
};
pub use connection::{new_id, now, open, valid_provider, with_db, AppResult, Db};
pub use conversations::start_chat_with_request;
pub use conversations::{
    branch_conversation, branch_with_edited_user_message, delete_conversation, get_conversation,
    list_conversations, update_conversation, Conversation, ConversationPatch, StartChatInput,
    StartedChat,
};
#[cfg(test)]
pub use conversations::{create_conversation, start_chat, start_chat_with_attachments};
pub use folders::{delete_folder, list_folders, save_folder, Folder};
#[cfg(test)]
pub use messages::insert_user_message;
pub use messages::{
    accept_generation_turn, draft_message, finish_message, generation_history, generation_result,
    list_messages, message_page, AcceptedTurn, GenerationResult, HistoryInput, Message,
    MessageOutcome, MessagePage, MessagePageInput, NewUserTurn,
};
#[cfg(test)]
pub use messages::{insert_message, insert_user_request};
#[cfg(test)]
pub use models::replace_models;
pub use models::{
    catalogue_credentials, list_models, replace_models_for_credentials, Model, CATALOGUE_REVISION,
};
pub use search::{search_conversations, SearchResult};
#[cfg(test)]
pub use settings::set_setting;
pub use settings::{remember_quick_route, save_settings, setting, web_settings};
pub use usage::{usage, ModelUsage, UsageSummary};
