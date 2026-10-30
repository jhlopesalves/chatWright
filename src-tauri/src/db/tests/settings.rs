use crate::db::{
    get_conversation, list_conversations, new_id, open, save_web_settings, set_setting, setting,
    start_chat, update_conversation, web_settings, ConversationPatch, StartChatInput,
};
use serde_json::json;

#[test]
fn web_preferences_validate_without_changing_other_settings_or_creating_chats() {
    let path =
        std::env::temp_dir().join(format!("personal-chat-web-settings-{}.sqlite3", new_id()));
    let database = open(&path).unwrap();
    set_setting(&database, "personal_instructions", "Keep this").unwrap();
    let valid = crate::web::WebSettings {
        openrouter_search_engine: "parallel".into(),
        max_tool_calls: 5,
    };
    save_web_settings(&database, &valid).unwrap();
    assert_eq!(web_settings(&database).unwrap(), valid);
    assert!(list_conversations(&database).unwrap().is_empty());
    for invalid in [
        crate::web::WebSettings {
            max_tool_calls: 100,
            ..valid.clone()
        },
        crate::web::WebSettings {
            openrouter_search_engine: "unsupported".into(),
            ..valid.clone()
        },
    ] {
        assert!(save_web_settings(&database, &invalid).is_err());
        assert_eq!(web_settings(&database).unwrap(), valid);
    }
    set_setting(&database, "max_web_tool_calls", "100").unwrap();
    assert_eq!(web_settings(&database).unwrap().max_tool_calls, 3);
    assert_eq!(
        web_settings(&database).unwrap().openrouter_search_engine,
        "parallel"
    );
    let input: StartChatInput = serde_json::from_value(
        json!({"providerId":"openai","modelId":"model","generationSettings":{}}),
    )
    .unwrap();
    assert_eq!(input.web_mode, "off");
    let chat = start_chat(&database, input, "First turn").unwrap();
    assert_eq!(chat.conversation.web_mode, "off");
    let bad_patch: ConversationPatch = serde_json::from_value(json!({"webMode":"on"})).unwrap();
    assert!(update_conversation(&database, &chat.conversation.id, bad_patch).is_err());
    assert_eq!(
        get_conversation(&database, &chat.conversation.id)
            .unwrap()
            .web_mode,
        "off"
    );
    assert_eq!(
        setting(&database, "personal_instructions")
            .unwrap()
            .as_deref(),
        Some("Keep this")
    );
    drop(database);
    std::fs::remove_file(path).unwrap();
}
