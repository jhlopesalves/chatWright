//! Stable persistence interface backed by focused SQLite domain modules.
//!
//! Callers use these re-exports; transaction ownership stays with domain operations.

mod assistants;
mod connection;
mod conversations;
mod folders;
mod messages;
mod models;
mod search;
mod settings;
pub(crate) mod surfaces;
mod tool_runs;
pub use surfaces::{create_surface, validate_activity_source, MessageSurface};
mod usage;
pub use tool_runs::{request_tool_run, update_tool_run};

#[cfg(test)]
mod test_support;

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
pub use messages::insert_user_request;
pub use messages::{
    draft_message, finish_message, generation_history, generation_result, insert_message,
    list_messages, message_page, GenerationResult, HistoryInput, Message, MessageOutcome,
    MessagePage, MessagePageInput,
};
pub use models::{list_models, replace_models, Model};
pub use search::{search_conversations, SearchResult};
pub use settings::{save_settings, set_setting, setting, web_settings};
pub use usage::{usage, ModelUsage, UsageSummary};
