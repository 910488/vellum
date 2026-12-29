use crate::chat_fallback::ChatFallbackSettings;
use crate::error::AppResult;
use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub fn get_chat_fallback_settings(state: State<'_, AppState>) -> AppResult<ChatFallbackSettings> {
    Ok(state.chat_fallback_settings())
}

#[tauri::command]
pub fn set_chat_fallback_settings(
    settings: ChatFallbackSettings,
    state: State<'_, AppState>,
) -> AppResult<ChatFallbackSettings> {
    state.set_chat_fallback_settings(settings)?;
    Ok(state.chat_fallback_settings())
}
