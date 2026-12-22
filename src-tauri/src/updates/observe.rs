//! Live idle / apply observation. Predicates in `apply.rs` stay pure; this
//! module is how production fills them from the running host.

use crate::enhanced_runtime::live_bridge_attestation;
use crate::state::AppState;

use super::apply::DesktopApplyInput;

/// Codex turns the running bridge reports open. An absent bridge has none.
pub fn live_open_turns(state: &AppState) -> u32 {
    live_bridge_attestation(&state.data_root()).map_or(0, |item| item.open_turns)
}

pub fn desktop_apply_input(state: &AppState, ui_open: bool) -> DesktopApplyInput {
    let attestation = live_bridge_attestation(&state.data_root());
    DesktopApplyInput {
        ui_open,
        proxy_active_requests: state.active_requests(),
        core_in_progress: attestation
            .as_ref()
            .is_some_and(|item| item.has_open_turn()),
        observation_available: attestation.is_some() || !state.proxy_status().running,
    }
}
