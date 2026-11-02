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
mod tool_runs;
mod usage;
pub use tool_runs::{request_tool_run, update_tool_run};

#[cfg(test)]
mod test_support;

pub use assistants::{
    delete_assistant, delete_assistant_with_conversations, get_assistant, list_assistants,
    save_assistant, Assistant, AssistantInput,
};
pub use connection::{new_id, now, open, valid_provider, with_db, AppResult, Db};
pub use conversations::{
    branch_conversation, branch_with_edited_user_message, delete_conversation, get_conversation,
    list_conversations, start_chat_with_attachments, update_conversation, Conversation,
    ConversationPatch, StartChatInput, StartedChat,
};
#[cfg(test)]
pub use conversations::{create_conversation, start_chat};
pub use folders::{delete_folder, list_folders, save_folder, Folder};
pub use messages::{
    draft_message, finish_message, generation_result, insert_message, insert_user_message,
    list_messages, message_page, GenerationResult, HistoryInput, Message, MessageOutcome,
    MessagePage, MessagePageInput,
};
pub use models::{list_models, replace_models, Model};
pub use search::{search_conversations, SearchResult};
pub use settings::{save_web_settings, set_setting, setting, web_settings};
pub use usage::{usage, ModelUsage, UsageSummary};
