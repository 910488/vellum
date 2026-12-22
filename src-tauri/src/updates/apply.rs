//! Apply gates. Updates never interrupt an in-progress turn, tool, or approval.

use serde::{Deserialize, Serialize};

use super::machine::UpdatePhase;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ApplyDecision {
    Allow,
    Wait { reason: String },
    Refuse { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopApplyInput {
    pub ui_open: bool,
    pub proxy_active_requests: u64,
    pub core_in_progress: bool,
    pub observation_available: bool,
}

pub fn desktop_may_apply(input: &DesktopApplyInput) -> ApplyDecision {
    if input.ui_open {
        return ApplyDecision::Wait {
            reason: "waitingForRestart".into(),
        };
    }
    if !input.observation_available {
        return ApplyDecision::Wait {
            reason: "observationUnavailable".into(),
        };
    }
    if input.proxy_active_requests > 0 {
        return ApplyDecision::Wait {
            reason: "proxyBusy".into(),
        };
    }
    if input.core_in_progress {
        return ApplyDecision::Wait {
            reason: "coreBusy".into(),
        };
    }
    ApplyDecision::Allow
}

/// Finishing a download must not clear restart reasons. The function is the
/// shipped predicate used by the engine after `stage`.
pub fn download_does_not_clear_restart_reasons(
    before: &[String],
    after: &[String],
    after_phase: UpdatePhase,
) -> bool {
    let staged = matches!(
        after_phase,
        UpdatePhase::WaitingForRestart | UpdatePhase::WaitingForIdle | UpdatePhase::Staged
    );
    staged && before == after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_ui_never_auto_closes_for_desktop() {
        let decision = desktop_may_apply(&DesktopApplyInput {
            ui_open: true,
            proxy_active_requests: 0,
            core_in_progress: false,
            observation_available: true,
        });
        assert_eq!(
            decision,
            ApplyDecision::Wait {
                reason: "waitingForRestart".into()
            }
        );
    }

    #[test]
    fn unknown_proxy_work_keeps_desktop_staged() {
        let decision = desktop_may_apply(&DesktopApplyInput {
            ui_open: false,
            proxy_active_requests: 0,
            core_in_progress: false,
            observation_available: false,
        });
        assert_eq!(
            decision,
            ApplyDecision::Wait {
                reason: "observationUnavailable".into()
            }
        );
    }

    #[test]
    fn download_complete_keeps_restart_reasons() {
        let reasons = vec!["catalogRestored".into()];
        assert!(download_does_not_clear_restart_reasons(
            &reasons,
            &reasons,
            UpdatePhase::WaitingForRestart
        ));
    }
}
