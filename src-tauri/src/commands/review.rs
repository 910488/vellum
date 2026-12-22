//! Review commands. The review logic lives in `crate::review`.

use crate::error::{AppError, AppResult};
use crate::model::{Finding, ReviewSettings, ReviewSettingsUpdate, ReviewStats};
use crate::probe::default_client;
use crate::review::{run_review_with_client, ReviewContext};
use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub fn get_review_settings(state: State<'_, AppState>) -> AppResult<ReviewSettings> {
    Ok(state.review_settings())
}

#[tauri::command]
pub fn set_review_settings(
    settings: ReviewSettings,
    state: State<'_, AppState>,
) -> AppResult<ReviewSettingsUpdate> {
    let canonical = state.set_review_settings(settings)?;
    let remote_hosts_pending_reapply =
        crate::remote::deployment::count_hosts_pending_review_reapply(&state) as u32;
    Ok(ReviewSettingsUpdate {
        settings: canonical,
        // The shared runtime always re-reads Auto Review policy from
        // `AppState` at the start of every request (`ReviewSettingsSource`),
        // so this is never provisional — the very next local Guardian
        // request already sees it, with no proxy restart.
        local_applied: true,
        remote_hosts_pending_reapply,
    })
}

#[tauri::command]
pub async fn get_review_stats(state: State<'_, AppState>) -> AppResult<ReviewStats> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut stats = state.usage_store().review_stats()?;
        let names = state.route_display_names();
        for provider in &mut stats.providers {
            crate::commands::overview::resolve_provider_name(
                &names,
                &provider.route_id,
                &mut provider.provider,
            );
        }
        Ok(stats)
    })
    .await
    .map_err(|error| crate::error::AppError::Message(format!("review stats task failed: {error}")))?
}

/// doc/06：跑一次自動審查。回排序去重後的 findings（沒問題就空）。
///
/// `content` 是要審的內容；`model` 空字串 → 用 ReviewSettings.model；
/// `endpoint` / `apiKey` 指定審查用的線路。
#[tauri::command(rename_all = "camelCase")]
pub async fn run_review(
    content: String,
    model: Option<String>,
    endpoint: Option<String>,
    api_key: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<Vec<Finding>> {
    // model 為空 → 退到設定檔的 model；再空就用同一條線路的模型。
    let model = model
        .filter(|m| !m.trim().is_empty())
        .or_else(|| {
            let m = state.review_settings().model;
            if m.trim().is_empty() {
                None
            } else {
                Some(m)
            }
        })
        .unwrap_or_else(|| state.current_route().map(|r| r.model).unwrap_or_default());

    let client = default_client()?;
    if endpoint.as_deref().is_none_or(str::is_empty) && state.proxy_status().running {
        let settings = state.review_settings();
        let selected = state
            .model_routes()
            .into_iter()
            .find(|candidate| {
                (settings.route_id.is_empty() || candidate.route_id == settings.route_id)
                    && (model.is_empty()
                        || candidate.catalog_id == model
                        || candidate.upstream_model.eq_ignore_ascii_case(&model))
            })
            .ok_or_else(|| AppError::Message("找不到自動審查所選的 provider／模型".into()))?;
        return crate::review::run_review_via_proxy(
            &client,
            &content,
            &selected.catalog_id,
            &state.data_root(),
        )
        .await;
    }
    let ctx = ReviewContext {
        content,
        model,
        endpoint: endpoint.unwrap_or_default(),
        api_key,
    };
    run_review_with_client(&client, &ctx).await
}
