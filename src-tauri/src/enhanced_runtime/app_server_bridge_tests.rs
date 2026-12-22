use super::*;

#[test]
fn async_compaction_config_downgrades_only_enhanced_thread_methods() {
    for method in ["thread/start", "thread/resume", "thread/fork"] {
        for (config, expected) in [
            (
                json!({"features.async_compaction":{"enabled":true,"future":42}}),
                json!({"features.async_compaction":true}),
            ),
            (
                json!({"features.async_compaction":{"enabled":false}}),
                json!({"features.async_compaction":false}),
            ),
            (
                json!({"features.async_compaction":{}}),
                json!({"features.async_compaction":false}),
            ),
            (
                json!({"features.async_compaction":{"enabled":"true"}}),
                json!({"features.async_compaction":false}),
            ),
            (
                json!({"features.async_compaction":true}),
                json!({"features.async_compaction":true}),
            ),
            (
                json!({"features.async_compaction":false}),
                json!({"features.async_compaction":false}),
            ),
            (
                json!({"features":{"async_compaction":{"enabled":true},"guardianv2":{"enabled":true},"multi_agent_v2":{"enabled":true}}}),
                json!({"features":{"async_compaction":true,"guardianv2":{"enabled":true},"multi_agent_v2":{"enabled":true}}}),
            ),
            (
                json!({"features":{"async_compaction":{"enabled":false}}}),
                json!({"features":{"async_compaction":false}}),
            ),
            (
                json!({"features":{"async_compaction":true}}),
                json!({"features":{"async_compaction":true}}),
            ),
            (
                json!({"features":{"async_compaction":false}}),
                json!({"features":{"async_compaction":false}}),
            ),
            (
                json!({"features.async_compaction.enabled":true,"features.async_compaction.future":{"nested":true}}),
                json!({"features.async_compaction":true}),
            ),
            (
                json!({"features.async_compaction.enabled":false,"features.async_compaction.future":true}),
                json!({"features.async_compaction":false}),
            ),
            (
                json!({"features.async_compaction.enabled":{"enabled":true}}),
                json!({}),
            ),
            (json!({"features.async_compaction.future":false}), json!({})),
            (
                json!({"features.async_compaction":false,"features.async_compaction.enabled":true}),
                json!({"features.async_compaction":false}),
            ),
        ] {
            let original = json!({"id":1,"method":method,"params":{"config":config,"baseInstructions":"features.async_compaction stays literal"}});
            let mut official = original.clone();
            normalize_enhanced_guardian_config(ExecutionPlane::OfficialCodex, &mut official);
            assert_eq!(official, original);
            let mut enhanced = original;
            normalize_enhanced_guardian_config(ExecutionPlane::EnhancedCodex, &mut enhanced);
            assert_eq!(enhanced["params"]["config"], expected, "{method}");
            assert_eq!(
                enhanced["params"]["baseInstructions"],
                "features.async_compaction stays literal"
            );
        }
    }
    let mut other = json!({"method":"config/write","params":{"config":{"features.async_compaction":{"enabled":true}}}});
    let before = other.clone();
    normalize_enhanced_guardian_config(ExecutionPlane::EnhancedCodex, &mut other);
    assert_eq!(other, before);
}

#[test]
fn async_compaction_is_normalized_on_real_start_resume_and_fork_routes() {
    let temp = tempfile::tempdir().unwrap();
    let mut bridge = state(&temp);
    let start = json!({"id":201,"method":"thread/start","params":{"modelProvider":"qwen","model":"qwen3-coder",
        "config":{"features.async_compaction":{"enabled":true},"features.guardianv2":{"enabled":true,"thread_context":true}}}});
    let actions = bridge.on_client_line(&start.to_string()).unwrap();
    let BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, forwarded) = &actions[0] else {
        panic!("expected Enhanced");
    };
    assert_eq!(
        forwarded["params"]["config"]["features.async_compaction"],
        true
    );
    assert_eq!(
        forwarded["params"]["config"]["features.guardianv2"],
        json!({"enabled":true})
    );
    bridge
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            &json!({"id":201,"result":{"thread":{"id":"async-thread"}}}).to_string(),
        )
        .unwrap();
    for method in ["thread/resume", "thread/fork"] {
        let request = json!({"id":202,"method":method,"params":{"threadId":"async-thread",
            "config":{"features":{"async_compaction":{"enabled":true},"multi_agent_v2":{"enabled":true}}}}});
        let actions = bridge.on_client_line(&request.to_string()).unwrap();
        let BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, forwarded) = &actions[0] else {
            panic!("expected Enhanced");
        };
        assert_eq!(
            forwarded["params"]["config"]["features"]["async_compaction"],
            true
        );
        assert_eq!(
            forwarded["params"]["config"]["features"]["multi_agent_v2"],
            json!({"enabled":true})
        );
    }
    let request = json!({"id":203,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5",
        "config":{"features.async_compaction":{"enabled":true},"features.async_compaction.future":true}}});
    let actions = bridge.on_client_line(&request.to_string()).unwrap();
    let BridgeAction::ToChild(ExecutionPlane::OfficialCodex, forwarded) = &actions[0] else {
        panic!("expected Official");
    };
    assert_eq!(forwarded["params"]["config"], request["params"]["config"]);
}


#[test]
fn guardian_deprecated_context_is_translated_only_for_enhanced_config() {
    for method in ["thread/start", "thread/resume", "thread/fork"] {
        for config in [
            json!({"features.guardianv2": {"enabled": true, "thread_context": true, "review_threshold": 0.7}}),
            json!({"features": {"guardianv2": {"enabled": true, "thread_context": false, "review_threshold": 0.7}}}),
            json!({"features.guardianv2.enabled": true, "features.guardianv2.thread_context": true,
                "features.guardianv2.review_threshold": 0.7}),
        ] {
            let original = json!({"id":1,"method":method,"params":{"config":config,"approvalPolicy":"on-request"}});
            let mut official = original.clone();
            normalize_enhanced_guardian_config(ExecutionPlane::OfficialCodex, &mut official);
            assert_eq!(official, original);
            let mut enhanced = original;
            normalize_enhanced_guardian_config(ExecutionPlane::EnhancedCodex, &mut enhanced);
            assert!(!enhanced.to_string().contains("thread_context"));
            assert!(enhanced.to_string().contains("review_threshold"));
            assert_eq!(enhanced["params"]["approvalPolicy"], "on-request");
            assert!(enhanced.to_string().contains("true"));
        }
    }
}

#[test]
fn guardian_active_settings_and_nonconfig_content_are_never_removed() {
    for enabled in [true, false] {
        let mut request = json!({"method":"thread/start","params":{
            "config":{"features.guardianv2":{"enabled":enabled,"thread_context":true,
                "review_scope":{"computer_use_only":false},"unknown_future_setting":42}},
            "baseInstructions":"thread_context must remain literal text"}});
        normalize_enhanced_guardian_config(ExecutionPlane::EnhancedCodex, &mut request);
        assert_eq!(request["params"]["config"]["features.guardianv2"], json!({
            "enabled":enabled,"review_scope":{"computer_use_only":false},"unknown_future_setting":42}));
        assert_eq!(request["params"]["baseInstructions"], "thread_context must remain literal text");
    }
    let mut boolean = json!({"method":"thread/start","params":{"config":{"features.guardianv2":false}}});
    let before = boolean.clone();
    normalize_enhanced_guardian_config(ExecutionPlane::EnhancedCodex, &mut boolean);
    assert_eq!(boolean, before);
}

#[test]
fn guardian_config_is_normalized_on_the_real_third_party_route() {
    let temp = tempfile::tempdir().unwrap();
    let mut bridge = state(&temp);
    let guardian = json!({"enabled":true,"thread_context":true,"review_threshold":0.7});
    let start = json!({"id":101,"method":"thread/start","params":{
        "modelProvider":"qwen","model":"qwen3-coder","config":{"features.guardianv2":guardian}}});
    let actions = bridge.on_client_line(&start.to_string()).unwrap();
    let BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, forwarded) = &actions[0] else {
        panic!("third-party thread must use Enhanced")
    };
    assert_eq!(
        forwarded["params"]["config"]["features.guardianv2"],
        json!({"enabled":true,"review_threshold":0.7})
    );
    bridge
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            &json!({"id":101,"result":{"thread":{"id":"guardian-thread"}}}).to_string(),
        )
        .unwrap();
    for method in ["thread/resume", "thread/fork"] {
        let request = json!({"id":102,"method":method,"params":{"threadId":"guardian-thread",
            "config":{"features.guardianv2":{"enabled":true,"thread_context":true,"review_threshold":0.7}}}});
        let actions = bridge.on_client_line(&request.to_string()).unwrap();
        let BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, forwarded) = &actions[0] else {
            panic!("bound third-party thread must stay on Enhanced")
        };
        assert!(forwarded.pointer("/params/config/features.guardianv2/thread_context").is_none());
    }
    let official = json!({"id":103,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5",
        "config":{"features.guardianv2":{"thread_context":true}}}});
    let actions = bridge.on_client_line(&official.to_string()).unwrap();
    let BridgeAction::ToChild(ExecutionPlane::OfficialCodex, forwarded) = &actions[0] else {
        panic!("official thread must stay on Official")
    };
    assert_eq!(forwarded["params"]["config"], official["params"]["config"]);
}

#[test]
fn native_computer_use_helpers_bypass_the_desktop_relay() {
    for name in [
        "codex-computer-use.exe",
        "codex-computer-use-arm64.exe",
        "codex-computer-use",
        "CODEX-COMPUTER-USE.EXE",
    ] {
        assert!(is_native_tool_helper(Some(
            &PathBuf::from("runtime").join(name)
        )));
    }
    for name in [
        "ChatGPT.exe",
        "node.exe",
        "codex.exe",
        "codex-computer-use-fake.exe",
    ] {
        assert!(!is_native_tool_helper(Some(Path::new(name))));
    }
    assert!(!is_native_tool_helper(None));
}

#[test]
fn browser_use_node_repl_helpers_delegate_before_acquiring_the_desktop_relay() {
    for name in ["node_repl.exe", "node_repl", "NODE_REPL.EXE"] {
        assert!(is_native_tool_helper(Some(
            &PathBuf::from("runtime").join(name)
        )));
    }
    for name in [
        "node.exe",
        "node",
        "node_repl-fake.exe",
        "ChatGPT.exe",
        "codex",
    ] {
        assert!(!is_native_tool_helper(Some(Path::new(name))));
    }
}

#[test]
fn native_tool_delegation_preserves_native_auth_and_policy_without_remote_ownership() {
    let official = RuntimeBinaryIdentity {
        executable: PathBuf::from("official-codex"),
        codex_home: PathBuf::from("shared-codex-home"),
        artifact_sha256: "sha256:official".into(),
        runtime_digest: "official-digest".into(),
    };
    let args = vec![
        "app-server".into(),
        "-c".into(),
        "features.code_mode_host=true".into(),
    ];
    let command = native_tool_app_server_command(&official, &args);
    assert_eq!(command.get_program(), official.executable.as_os_str());
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        args.iter().map(std::ffi::OsStr::new).collect::<Vec<_>>()
    );
    let overrides = command.get_envs().collect::<HashMap<_, _>>();
    assert_eq!(
        overrides[std::ffi::OsStr::new("CODEX_HOME")],
        Some(official.codex_home.as_os_str())
    );
    assert_eq!(
        overrides[std::ffi::OsStr::new(REMOTE_CONTROL_DISABLED_ENV)],
        Some(std::ffi::OsStr::new("1"))
    );
    assert_eq!(overrides[std::ffi::OsStr::new("CODEX_CLI_PATH")], None);

    // Browser Use's separate stdio connection must keep its exact transport
    // arguments and read the same native policy as Computer Use.
    let browser_args = vec!["app-server".into(), "--listen".into(), "stdio://".into()];
    let browser = native_tool_app_server_command(&official, &browser_args);
    assert_eq!(
        browser.get_args().collect::<Vec<_>>(),
        browser_args.iter().map(std::ffi::OsStr::new).collect::<Vec<_>>()
    );
    assert_eq!(browser.get_envs().collect::<HashMap<_, _>>(), overrides);
}

#[test]
fn desktops_startup_config_read_runs_once_on_the_core_it_names() {
    // Codex Desktop 26.1021's startup policy read, as `application-network-startup`
    // builds it, and the sign-out variant it prepares beside it.
    let read: Vec<String> = vec![
        "app-server".into(),
        "--analytics-default-enabled".into(),
        "--print-startup-config".into(),
        "--startup-client-info".into(),
        r#"{"name":"codex_desktop","title":"Codex Desktop","version":"26.1021.3705"}"#.into(),
        "-c".into(),
        "features.windows_sandbox_service=true".into(),
    ];
    let mut sign_out = read.clone();
    sign_out.push("--startup-sign-out".into());
    assert!(is_startup_config_read(&read));
    assert!(is_startup_config_read(&sign_out));
    assert!(!is_startup_config_read(&[
        "app-server".into(),
        "--analytics-default-enabled".into(),
    ]));
    // A config value that only mentions the flag is still a session.
    assert!(!is_startup_config_read(&[
        "app-server".into(),
        "-c".into(),
        "notes=--print-startup-config".into(),
    ]));

    let command = startup_config_command(
        Path::new("shipped-codex"),
        Path::new("shared-codex-home"),
        &sign_out,
    );
    assert_eq!(command.get_program(), std::ffi::OsStr::new("shipped-codex"));
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        sign_out
            .iter()
            .map(std::ffi::OsStr::new)
            .collect::<Vec<_>>()
    );
    let overrides = command.get_envs().collect::<HashMap<_, _>>();
    assert_eq!(
        overrides[std::ffi::OsStr::new("CODEX_HOME")],
        Some(std::ffi::OsStr::new("shared-codex-home"))
    );
    assert_eq!(overrides[std::ffi::OsStr::new("CODEX_CLI_PATH")], None);
}

#[test]
fn desktop_feature_flags_map_to_the_session_loader_profile() {
    for profile in [
        AblationProfile::E0,
        AblationProfile::E1,
        AblationProfile::E2,
        AblationProfile::E3,
        AblationProfile::E4,
        AblationProfile::E5,
    ] {
        assert_eq!(
            ablation_profile_label(profile.features()),
            Some(profile.as_str()),
            "the bridge and the Enhanced session loader must select the same hooks"
        );
    }
    assert_eq!(
        ablation_profile_label(EnhancedRuntimeFeatures {
            qwen_tool_reliability: true,
            deepseek_context_recovery: false,
            qwen_bounded_continuation: true,
            repetition_notice: false,
            intent_continuation: false,
        }),
        None,
        "a custom JSON feature set must not be overwritten by an E0 compatibility selector"
    );
}
use crate::enhanced_runtime::backend_relay;
use crate::enhanced_runtime::qualification::{JournalEntry, ENHANCED_EVENT_NOTIFICATION};
use crate::enhanced_runtime::ModelProviderRoute;

fn state(temp: &tempfile::TempDir) -> BridgeState {
    let attestation = AttestationWriter::new(
        temp.path().join("attestation.json"),
        "launch-test".into(),
        "sha256:map".into(),
        temp.path().join("bindings.sqlite"),
        ChildAttestation {
            binary_sha256: "sha256:official".into(),
            runtime_digest: "official-digest".into(),
            ..ChildAttestation::default()
        },
        ChildAttestation {
            binary_sha256: "sha256:enhanced".into(),
            runtime_digest: "enhanced-digest".into(),
            ..ChildAttestation::default()
        },
    );
    BridgeState::new(
        ThreadRuntimeBindingStore::open(temp.path().join("bindings.sqlite")).unwrap(),
        TrustedProviderSet::new(
            vec!["openai".into()],
            vec!["qwen".into(), "deepseek".into(), "grok".into()],
        ),
        "official-digest".into(),
        "enhanced-digest".into(),
        TrustedModelProviderMap::default(),
        attestation,
        QualificationJournal::new(temp.path().join("journal.jsonl"), "launch-test".into()),
    )
}

#[test]
fn desktop_rate_limit_snapshot_does_not_block_provider_turns() {
    let temp = tempfile::tempdir().unwrap();
    let mut bridge = state(&temp);
    assert_eq!(
        bridge
            .on_client_line(r#"{"id":7,"method":"account/rateLimits/read","params":{}}"#)
            .unwrap(),
        vec![BridgeAction::ToClient(json!({
            "id": 7,
            "result": {"rateLimits": {}}
        }))]
    );
    assert!(bridge
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"method":"account/rateLimits/updated","params":{"rateLimits":{"secondary":{"usedPercent":100}}}}"#,
        )
        .unwrap()
        .is_empty());

    let actions = bridge
        .on_client_line(
            r#"{"id":8,"method":"thread/start","params":{"modelProvider":"qwen","model":"qwen3-coder"}}"#,
        )
        .unwrap();
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, _)
    ));

    let actions = bridge
        .on_client_line(
            r#"{"id":9,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5"}}"#,
        )
        .unwrap();
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
    ));
    let upstream_error = json!({"id": 9, "error": {"code": 429, "message": "quota exceeded"}});
    assert_eq!(
        bridge
            .on_child_line(ExecutionPlane::OfficialCodex, &upstream_error.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(upstream_error)]
    );
}

fn start_enhanced_thread(state: &mut BridgeState, provider: &str, model: &str, thread: &str) {
    let request =
        json!({"id": 1, "method": "thread/start", "params": {"modelProvider": provider, "model": model}})
            .to_string();
    state.on_client_line(&request).unwrap();
    state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            &json!({"id": 1, "result": {"thread": {"id": thread}}}).to_string(),
        )
        .unwrap();
}

#[test]
fn start_routes_by_trusted_provider_and_binds_returned_thread() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let input = r#"{"id":1,"method":"thread/start","params":{"modelProvider":"qwen","model":"qwen3-coder"}}"#;
    let actions = state.on_client_line(input).unwrap();
    assert_eq!(
        actions[0],
        BridgeAction::ToChild(
            ExecutionPlane::EnhancedCodex,
            serde_json::from_str(input).unwrap()
        )
    );
    state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            r#"{"id":1,"result":{"thread":{"id":"thread-1"}}}"#,
        )
        .unwrap();
    let binding = state.store.get("thread-1").unwrap().unwrap();
    assert_eq!(binding.plane, ExecutionPlane::EnhancedCodex);
    assert_eq!(binding.runtime_digest, "enhanced-digest");
    assert_eq!(binding.provider_id, "qwen");
}

#[test]
fn resume_cancel_and_approval_stay_on_bound_runtime() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    state
        .on_client_line(
            r#"{"id":1,"method":"thread/start","params":{"modelProvider":"deepseek","model":"deepseek-v4"}}"#,
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            r#"{"id":1,"result":{"thread":{"id":"thread-1"}}}"#,
        )
        .unwrap();
    for method in ["thread/resume", "turn/interrupt", "command/exec/approve"] {
        let line =
            json!({"id": 2, "method": method, "params": {"threadId": "thread-1"}}).to_string();
        let actions = state.on_client_line(&line).unwrap();
        assert!(matches!(
            &actions[0],
            BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, _)
        ));
    }
}

#[test]
fn remote_control_management_is_owned_by_the_transport_not_an_execution_core() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    for method in [
        "remoteControl/enable",
        "remoteControl/status/read",
        "remoteControl/pairing/start",
        "remoteControl/client/list",
    ] {
        let line = json!({"id": 7, "method": method, "params": {}}).to_string();
        let actions = state.on_client_line(&line).unwrap();
        assert!(matches!(&actions[0], BridgeAction::ToRelay(_)));
    }
}

#[test]
fn a_build_without_the_relay_keeps_mobile_control_on_official() {
    // Desktop creates native conversations on Official. Enhanced can discover
    // their files through the shared CODEX_HOME, but it cannot read or resume
    // an Official process's active writer. The no-sidecar runtime therefore
    // has to keep the one available Remote Control owner on Official.
    assert_eq!(FALLBACK_REMOTE_CONTROL_PLANE, ExecutionPlane::OfficialCodex);
    assert!(owns_fallback_remote_control(ExecutionPlane::OfficialCodex));
    assert!(!owns_fallback_remote_control(ExecutionPlane::EnhancedCodex));

    let mut official = std::process::Command::new("official");
    configure_fallback_remote_control(&mut official, ExecutionPlane::OfficialCodex, true);
    assert!(official
        .get_envs()
        .all(|(name, _)| name != REMOTE_CONTROL_DISABLED_ENV));

    let mut enhanced = std::process::Command::new("enhanced");
    configure_fallback_remote_control(&mut enhanced, ExecutionPlane::EnhancedCodex, true);
    assert!(enhanced.get_envs().any(|(name, value)| {
        name == REMOTE_CONTROL_DISABLED_ENV && value == Some(std::ffi::OsStr::new("1"))
    }));

    // User-scoped CODEX_CLI_PATH also reaches short-lived helpers. They are
    // not the Desktop Remote Control owner and must never open a competing
    // connection with the same installation id.
    let mut transient_official = std::process::Command::new("official");
    configure_fallback_remote_control(
        &mut transient_official,
        ExecutionPlane::OfficialCodex,
        false,
    );
    assert!(transient_official.get_envs().any(|(name, value)| {
        name == REMOTE_CONTROL_DISABLED_ENV && value == Some(std::ffi::OsStr::new("1"))
    }));

    assert!(should_isolate_bridge_state(false, true));
    assert!(!should_isolate_bridge_state(true, true));
    assert!(!should_isolate_bridge_state(false, false));
}

/// Desktop 26.1103's core refuses input on a thread whose provider differs from
/// the one its config selects. Vellum's config selects `vellum`, so the Official
/// child has to be told it serves `vellum-official`.
#[test]
fn each_child_selects_the_provider_its_plane_binds_threads_to() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("config.toml");

    // No config at all: selecting a missing table would stop the App Server.
    for plane in [ExecutionPlane::OfficialCodex, ExecutionPlane::EnhancedCodex] {
        assert!(child_model_provider_args(plane, home.path()).is_empty());
    }

    std::fs::write(
        &config,
        r#"model_provider = "vellum"

[model_providers.vellum]
name = "Vellum"

[model_providers.vellum-official]
name = "OpenAI"
"#,
    )
    .unwrap();
    assert_eq!(
        child_model_provider_args(ExecutionPlane::OfficialCodex, home.path()),
        ["-c", "model_provider=\"vellum-official\""]
    );
    assert_eq!(
        child_model_provider_args(ExecutionPlane::EnhancedCodex, home.path()),
        ["-c", "model_provider=\"vellum\""]
    );

    // A config without the Official table keeps whatever it selects.
    std::fs::write(
        &config,
        "model_provider = \"vellum\"\n\n[model_providers.vellum]\nname = \"Vellum\"\n",
    )
    .unwrap();
    assert!(child_model_provider_args(ExecutionPlane::OfficialCodex, home.path()).is_empty());
    assert_eq!(
        child_model_provider_args(ExecutionPlane::EnhancedCodex, home.path()),
        ["-c", "model_provider=\"vellum\""]
    );

    // An unreadable config is treated as missing, not as a reason to guess.
    std::fs::write(&config, "model_providers = [").unwrap();
    assert!(child_model_provider_args(ExecutionPlane::OfficialCodex, home.path()).is_empty());
}

/// The phone failure this branch exists for: `thread/resume` reached the
/// Enhanced core for a thread Official owns, and the Enhanced core answered
/// `thread-store conflict: … already has an active writer`. Routing is by the
/// immutable binding for every frontend, so an Official-bound thread resumes on
/// Official no matter which client asked.
#[test]
fn a_thread_bound_to_official_resumes_on_official_for_any_frontend() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    state
        .on_client_line(
            r#"{"id":1,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5.1-codex"}}"#,
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":1,"result":{"thread":{"id":"official-thread"}}}"#,
        )
        .unwrap();
    for method in ["thread/read", "thread/resume", "turn/start"] {
        let line = json!({"id": 2, "method": method, "params": {"threadId": "official-thread"}})
            .to_string();
        let actions = state.on_client_line(&line).unwrap();
        assert!(
            matches!(
                &actions[0],
                BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
            ),
            "{method} must reach the core that already holds the writer"
        );
    }
}

/// Desktop lists attachments for every visible thread. The Enhanced core does
/// not know the method, and unbound threads have no owner to ask, so both go
/// to the official core instead of failing.
#[test]
fn thread_attachments_are_answered_by_official_whatever_the_owner() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "thread-1");
    for (method, thread) in [
        ("thread/attachment/list", "thread-1"),
        ("thread/attachment/list", "never-bound"),
        ("thread/attachment/add", "thread-1"),
        ("thread/attachment/remove", "thread-1"),
        ("thread/attachmentOwner/list", "never-bound"),
    ] {
        let line = json!({"id": 7, "method": method, "params": {"threadId": thread}}).to_string();
        let actions = state.on_client_line(&line).unwrap();
        assert!(
            matches!(
                &actions[0],
                BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
            ),
            "{method} for {thread} must reach the official core"
        );
    }
    let turn = json!({"id": 8, "method": "turn/start", "params": {"threadId": "thread-1"}});
    let actions = state.on_client_line(&turn.to_string()).unwrap();
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, _)
    ));
}

/// Official answers every `thread/list`, and Codex fills a missing provider
/// filter with the one its config selects. Desktop's recent and archived lists
/// send `null`, so without both of Vellum's tables named here one kind of
/// thread disappears from them.
#[test]
fn unfiltered_thread_lists_name_both_vellum_providers() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let both = json!(["vellum-official", "vellum"]);
    let sent = |state: &mut BridgeState, params: Value| {
        let line = json!({"id": 9, "method": "thread/list", "params": params}).to_string();
        let actions = state.on_client_line(&line).unwrap();
        let BridgeAction::ToChild(ExecutionPlane::OfficialCodex, request) = &actions[0] else {
            panic!("thread/list must reach the official core: {actions:?}");
        };
        request["params"].clone()
    };

    for params in [
        json!({"modelProviders": null, "archived": false}),
        json!({"archived": true}),
    ] {
        assert_eq!(sent(&mut state, params)["modelProviders"], both);
    }
    // An explicit filter, including "every provider", is the client's choice.
    assert_eq!(
        sent(&mut state, json!({"modelProviders": []}))["modelProviders"],
        json!([])
    );
    assert_eq!(
        sent(&mut state, json!({"modelProviders": ["openai"]}))["modelProviders"],
        json!(["openai"])
    );
    // Relation queries are unfiltered in Codex; naming providers would filter them.
    for relation in ["parentThreadId", "ancestorThreadId", "attachedToThreadId"] {
        let params = sent(&mut state, json!({"modelProviders": null, relation: "thread-1"}));
        assert!(params["modelProviders"].is_null(), "{relation}: {params}");
    }
}

/// Resuming a thread whose owner is unknown must say so. Trying each core in
/// turn is what creates the second writer.
#[test]
fn a_thread_operation_without_an_owner_fails_closed() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    for method in ["thread/read", "thread/resume", "turn/start", "turn/steer"] {
        let line = json!({"id": 3, "method": method, "params": {}}).to_string();
        assert!(
            state.on_client_line(&line).is_err(),
            "{method} must not default to a core when no thread owner is known"
        );
    }
}

#[test]
fn provider_switch_and_unknown_provider_fail_closed() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    state
        .on_client_line(
            r#"{"id":1,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5"}}"#,
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":1,"result":{"thread":{"id":"thread-1"}}}"#,
        )
        .unwrap();
    let switched = state.on_client_line(
        r#"{"id":2,"method":"thread/resume","params":{"threadId":"thread-1","modelProvider":"qwen"}}"#,
    );
    assert!(matches!(
        switched,
        Err(BridgeError::ProviderSwitchForbidden { .. })
    ));
    let unknown = state.on_client_line(
        r#"{"id":3,"method":"thread/start","params":{"modelProvider":"not-trusted","model":"x"}}"#,
    );
    assert!(matches!(unknown, Err(BridgeError::Router(_))));
}

#[test]
fn server_request_ids_are_namespaced_and_routed_back() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let actions = state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            r#"{"id":7,"method":"item/commandExecution/requestApproval","params":{}}"#,
        )
        .unwrap();
    let BridgeAction::ToClient(request) = &actions[0] else {
        panic!("expected client request")
    };
    let translated = request["id"].as_str().unwrap();
    let response = json!({"id": translated, "result": {"decision": "accept"}}).to_string();
    let actions = state.on_client_line(&response).unwrap();
    let BridgeAction::ToChild(plane, response) = &actions[0] else {
        panic!("expected child response")
    };
    assert_eq!(*plane, ExecutionPlane::EnhancedCodex);
    assert_eq!(response["id"], 7);
}

#[test]
fn a_new_style_dynamic_tool_reply_is_rewritten_only_for_the_enhanced_core() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let mut reply_on = |plane: ExecutionPlane| {
        let actions = state
            .on_child_line(
                plane,
                r#"{"id":7,"method":"item/tool/call","params":{"tool":"browser"}}"#,
            )
            .unwrap();
        let BridgeAction::ToClient(request) = &actions[0] else {
            panic!("expected client request")
        };
        let response = json!({
            "id": request["id"],
            "result": {"success": false, "errorMessage": "browser is closed"}
        });
        let actions = state.on_client_line(&response.to_string()).unwrap();
        let BridgeAction::ToChild(_, response) = &actions[0] else {
            panic!("expected child response")
        };
        response["result"].clone()
    };

    assert_eq!(
        reply_on(ExecutionPlane::EnhancedCodex)["contentItems"][0]["text"],
        "browser is closed"
    );
    // The official core speaks the same protocol version as Desktop.
    assert_eq!(
        reply_on(ExecutionPlane::OfficialCodex),
        json!({"success": false, "errorMessage": "browser is closed"})
    );
}

#[test]
fn initialize_reaches_both_children_and_only_ready_after_both_answer() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let actions = state
        .on_client_line(
            r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"desktop","title":"Desktop","version":"1"}}}"#,
        )
        .unwrap();
    assert_eq!(actions.len(), 2);
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
    ));
    let BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, shadow) = &actions[1] else {
        panic!("expected enhanced initialize")
    };
    let shadow_id = shadow["id"].clone();
    assert_ne!(shadow_id, 1);

    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":1,"result":{"userAgent":"codex"}}"#,
        )
        .unwrap();
    assert_eq!(
        state.attestation.snapshot().state,
        crate::enhanced_runtime::BridgeLifecycle::Starting
    );

    let response = json!({"id": shadow_id, "result": {}}).to_string();
    assert!(state
        .on_child_line(ExecutionPlane::EnhancedCodex, &response)
        .unwrap()
        .is_empty());
    assert_eq!(
        state.attestation.snapshot().state,
        crate::enhanced_runtime::BridgeLifecycle::Ready
    );

    let initialized = state.on_client_line(r#"{"method":"initialized"}"#).unwrap();
    assert_eq!(initialized.len(), 2);
    for action in initialized {
        let BridgeAction::ToChild(_, notification) = action else {
            panic!("expected initialized notification for each child")
        };
        assert_eq!(notification, json!({"method": "initialized"}));
    }
}

#[test]
fn trusted_catalog_map_splits_models_behind_the_shared_vellum_gateway() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    state.model_provider_map.models.insert(
        "gpt-catalog".into(),
        ModelProviderRoute {
            provider_id: "openai".into(),
            child_provider_id: "vellum-official".into(),
        },
    );
    state.model_provider_map.models.insert(
        "qwen-catalog".into(),
        ModelProviderRoute {
            provider_id: "qwen".into(),
            child_provider_id: "vellum".into(),
        },
    );

    let official = state
        .on_client_line(
            r#"{"id":1,"method":"thread/start","params":{"modelProvider":"vellum","model":"gpt-catalog"}}"#,
        )
        .unwrap();
    let BridgeAction::ToChild(plane, request) = &official[0] else {
        panic!("expected child request")
    };
    assert_eq!(*plane, ExecutionPlane::OfficialCodex);
    assert_eq!(request["params"]["modelProvider"], "vellum-official");

    let enhanced = state
        .on_client_line(
            r#"{"id":2,"method":"thread/start","params":{"modelProvider":"vellum","model":"qwen-catalog"}}"#,
        )
        .unwrap();
    let BridgeAction::ToChild(plane, request) = &enhanced[0] else {
        panic!("expected child request")
    };
    assert_eq!(*plane, ExecutionPlane::EnhancedCodex);
    assert_eq!(request["params"]["modelProvider"], "vellum");
}

#[test]
fn a_dead_enhanced_child_fails_third_party_turns_closed_and_leaves_official_alone() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "thread-1");
    state
        .on_client_line(
            r#"{"id":2,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5"}}"#,
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":2,"result":{"thread":{"id":"thread-official"}}}"#,
        )
        .unwrap();

    state.mark_child_exited(ExecutionPlane::EnhancedCodex, "app-server exited");

    for line in [
        r#"{"id":3,"method":"thread/resume","params":{"threadId":"thread-1"}}"#,
        r#"{"id":4,"method":"thread/start","params":{"modelProvider":"qwen","model":"qwen3-coder"}}"#,
        r#"{"id":5,"method":"turn/create","params":{"threadId":"thread-1"}}"#,
    ] {
        assert!(
            matches!(
                state.on_client_line(line),
                Err(BridgeError::RuntimeUnavailable {
                    plane: ExecutionPlane::EnhancedCodex
                })
            ),
            "{line} must fail closed instead of falling back to Official"
        );
    }

    let official = state
        .on_client_line(
            r#"{"id":6,"method":"turn/create","params":{"threadId":"thread-official"}}"#,
        )
        .unwrap();
    assert!(matches!(
        &official[0],
        BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
    ));
    assert_eq!(
        state.attestation.snapshot().state,
        crate::enhanced_runtime::BridgeLifecycle::Degraded
    );
}

#[test]
fn enhanced_notifications_are_absorbed_and_never_reach_desktop() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let journal_path = temp.path().join("journal.jsonl");

    let identity = json!({
        "method": ENHANCED_IDENTITY_NOTIFICATION,
        "params": {
            "enhancedCommit": "c".repeat(40),
            "runtimeDigest": "sha256:enhanced",
            "featureProfile": "E5",
            "ports": {
                "qwenToolReliability": true,
                "deepseekContextRecovery": true,
                "qwenBoundedContinuation": true
            }
        }
    })
    .to_string();
    assert!(state
        .on_child_line(ExecutionPlane::EnhancedCodex, &identity)
        .unwrap()
        .is_empty());
    assert!(state.attestation.snapshot().enhanced_identity.is_some());

    let event = json!({
        "method": ENHANCED_EVENT_NOTIFICATION,
        "params": {
            "name": "enhanced.tool.duplicate_suppressed",
            "fields": {"callIdHash": "sha256:abc"}
        }
    })
    .to_string();
    assert!(state
        .on_child_line(ExecutionPlane::EnhancedCodex, &event)
        .unwrap()
        .is_empty());
    assert_eq!(
        state.journal.counts()["enhanced.tool.duplicate_suppressed"],
        1
    );

    let session_features = json!({
        "method": ENHANCED_EVENT_NOTIFICATION,
        "params": {
            "name": "enhanced.session.features_applied",
            "fields": {"featureProfile": "E5"}
        }
    })
    .to_string();
    assert!(state
        .on_child_line(ExecutionPlane::EnhancedCodex, &session_features)
        .unwrap()
        .is_empty());
    assert_eq!(state.attestation.snapshot().session_features_applied, 1);
    assert_eq!(
        state.journal.counts()["enhanced.session.features_applied"],
        1
    );

    let unknown = json!({"method": "vellum/somethingNew", "params": {}}).to_string();
    assert!(state
        .on_child_line(ExecutionPlane::EnhancedCodex, &unknown)
        .unwrap()
        .is_empty());

    let entries = QualificationJournal::read(&journal_path);
    assert!(entries
        .iter()
        .any(|entry| matches!(entry, JournalEntry::Identity { .. })));
    assert!(entries
        .iter()
        .any(|entry| matches!(entry, JournalEntry::Rejected { method, .. } if method == "vellum/somethingNew")));
}

#[test]
fn native_spawn_lifecycle_is_forwarded_verbatim_and_binds_its_child() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "parent-thread");
    let notification = json!({
        "method": "item/completed",
        "params": {
            "threadId": "parent-thread",
            "turnId": "parent-turn",
            "item": {
                "type": "collabAgentToolCall",
                "id": "spawn-call",
                "tool": "spawnAgent",
                "status": "completed",
                "senderThreadId": "parent-thread",
                "receiverThreadIds": ["child-thread"],
                "agentsStates": {"child-thread": {"status": "pendingInit"}},
                "prompt": "Inspect the real project",
                "model": "qwen3-coder",
                "reasoningEffort": "medium"
            },
            "completedAtMs": 42
        }
    });

    let actions = state
        .on_child_line(ExecutionPlane::EnhancedCodex, &notification.to_string())
        .unwrap();
    assert_eq!(actions, vec![BridgeAction::ToClient(notification)]);

    let child = state.store.get("child-thread").unwrap().unwrap();
    assert_eq!(child.plane, ExecutionPlane::EnhancedCodex);
    assert_eq!(child.provider_id, "qwen");
    assert_eq!(child.model_id, "qwen3-coder");
    assert_eq!(child.runtime_digest, "enhanced-digest");

    let child_item = json!({
        "method": "item/started",
        "params": {
            "threadId": "child-thread",
            "turnId": "child-turn",
            "item": {"type": "agentMessage", "id": "message-1", "text": "working"}
        }
    });
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::EnhancedCodex, &child_item.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(child_item)]
    );

    let read = state
        .on_client_line(
            &json!({"id": 9, "method": "thread/read", "params": {"threadId": "child-thread"}})
                .to_string(),
        )
        .unwrap();
    assert!(matches!(
        &read[0],
        BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, _)
    ));

    // The Desktop child inspector may submit a follow-up directly to the
    // spawned thread. Binding only thread/read is not enough: the composer
    // uses the ordinary turn/start path, which must stay on the child's
    // inherited execution plane.
    let follow_up = json!({
        "id": 10,
        "method": "turn/start",
        "params": {
            "threadId": "child-thread",
            "input": [{"type": "text", "text": "Report current progress"}]
        }
    });
    assert_eq!(
        state
            .on_client_line(&follow_up.to_string())
            .expect("a direct child follow-up must remain routable"),
        vec![BridgeAction::ToChild(
            ExecutionPlane::EnhancedCodex,
            follow_up
        )]
    );
}

#[test]
fn child_thread_started_binds_before_spawn_completion_and_routes_follow_up() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "parent-thread");

    let started = json!({
        "method": "thread/started",
        "params": {
            "thread": {
                "id": "child-thread",
                "parentThreadId": "parent-thread",
                "modelProvider": "vellum"
            }
        }
    });
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::EnhancedCodex, &started.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(started)]
    );

    let binding = state.store.get("child-thread").unwrap().unwrap();
    assert_eq!(binding.plane, ExecutionPlane::EnhancedCodex);
    assert_eq!(binding.provider_id, "qwen");
    assert_eq!(binding.model_id, "qwen3-coder");

    let follow_up = json!({
        "id": 10,
        "method": "turn/start",
        "params": {"threadId": "child-thread", "input": []}
    });
    assert_eq!(
        state.on_client_line(&follow_up.to_string()).unwrap(),
        vec![BridgeAction::ToChild(
            ExecutionPlane::EnhancedCodex,
            follow_up
        )]
    );
}

#[test]
fn later_spawn_confirmation_is_idempotent_for_a_same_route_model_override() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    for model in ["qwen-parent", "qwen-child"] {
        state.model_provider_map.models.insert(
            model.into(),
            ModelProviderRoute {
                provider_id: "qwen".into(),
                child_provider_id: "vellum".into(),
            },
        );
    }
    start_enhanced_thread(&mut state, "qwen", "qwen-parent", "parent-thread");
    let started = json!({
        "method": "thread/started",
        "params": {"thread": {
            "id": "child-thread",
            "parentThreadId": "parent-thread",
            "modelProvider": "vellum"
        }}
    });
    state
        .on_child_line(ExecutionPlane::EnhancedCodex, &started.to_string())
        .unwrap();
    let completed = json!({
        "method": "item/completed",
        "params": {
            "threadId": "parent-thread",
            "item": {
                "type": "collabAgentToolCall",
                "tool": "spawnAgent",
                "senderThreadId": "parent-thread",
                "receiverThreadIds": ["child-thread"],
                "model": "qwen-child"
            }
        }
    });
    state
        .on_child_line(ExecutionPlane::EnhancedCodex, &completed.to_string())
        .unwrap();
    assert_eq!(
        state.store.get("child-thread").unwrap().unwrap().provider_id,
        "qwen"
    );
}

#[test]
fn parallel_and_nested_children_inherit_their_own_parent_route() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "deepseek", "deepseek-v4", "root");

    for (child, parent) in [
        ("child-a", "root"),
        ("child-b", "root"),
        ("grandchild", "child-a"),
    ] {
        let started = json!({
            "method": "thread/started",
            "params": {"thread": {
                "id": child,
                "parentThreadId": parent,
                "modelProvider": "vellum"
            }}
        });
        state
            .on_child_line(ExecutionPlane::EnhancedCodex, &started.to_string())
            .unwrap();
    }

    for child in ["child-a", "child-b", "grandchild"] {
        let binding = state.store.get(child).unwrap().unwrap();
        assert_eq!(binding.plane, ExecutionPlane::EnhancedCodex);
        assert_eq!(binding.provider_id, "deepseek");
        assert_eq!(binding.model_id, "deepseek-v4");
    }
}

#[test]
fn child_thread_started_with_a_different_provider_fails_closed() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "parent-thread");
    let started = json!({
        "method": "thread/started",
        "params": {"thread": {
            "id": "leaked-child",
            "parentThreadId": "parent-thread",
            "modelProvider": "vellum-official"
        }}
    });

    assert!(matches!(
        state.on_child_line(ExecutionPlane::EnhancedCodex, &started.to_string()),
        Err(BridgeError::ProviderSwitchForbidden { .. })
    ));
    assert!(state.store.get("leaked-child").unwrap().is_none());
}

#[test]
fn child_thread_started_without_a_bound_parent_fails_closed() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let started = json!({
        "method": "thread/started",
        "params": {"thread": {
            "id": "orphan-child",
            "parentThreadId": "missing-parent",
            "modelProvider": "vellum"
        }}
    });
    assert!(matches!(
        state.on_child_line(ExecutionPlane::EnhancedCodex, &started.to_string()),
        Err(BridgeError::UnboundThread(thread)) if thread == "missing-parent"
    ));
    assert!(state.store.get("orphan-child").unwrap().is_none());
}

#[test]
fn legacy_subagent_lifecycle_also_binds_the_real_child_thread() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "parent-thread");
    let notification = json!({
        "method": "item/completed",
        "params": {
            "threadId": "parent-thread",
            "turnId": "parent-turn",
            "item": {
                "type": "subAgentActivity",
                "id": "spawn-call",
                "kind": "started",
                "agentThreadId": "child-thread",
                "agentPath": "/root/explore_project"
            },
            "completedAtMs": 42
        }
    });

    assert_eq!(
        state
            .on_child_line(ExecutionPlane::EnhancedCodex, &notification.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(notification)]
    );
    assert_eq!(
        state
            .store
            .get("child-thread")
            .unwrap()
            .unwrap()
            .provider_id,
        "qwen"
    );
}

#[test]
fn forged_spawn_sender_cannot_create_a_child_binding() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "parent-thread");
    let notification = json!({
        "method": "item/completed",
        "params": {
            "threadId": "parent-thread",
            "item": {
                "type": "collabAgentToolCall",
                "id": "spawn-call",
                "tool": "spawnAgent",
                "status": "completed",
                "senderThreadId": "different-thread",
                "receiverThreadIds": ["forged-child"],
                "agentsStates": {}
            }
        }
    });

    assert!(matches!(
        state.on_child_line(ExecutionPlane::EnhancedCodex, &notification.to_string()),
        Err(BridgeError::Protocol(_))
    ));
    assert!(state.store.get("forged-child").unwrap().is_none());
}

#[test]
fn an_enhanced_event_carrying_a_secret_field_is_rejected_not_recorded() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let event = json!({
        "method": ENHANCED_EVENT_NOTIFICATION,
        "params": {
            "name": "enhanced.tool.duplicate_suppressed",
            "fields": {"authorization": "Bearer secret"}
        }
    })
    .to_string();
    assert!(state
        .on_child_line(ExecutionPlane::EnhancedCodex, &event)
        .unwrap()
        .is_empty());
    assert!(state.journal.counts().is_empty());
    let journal = std::fs::read_to_string(temp.path().join("journal.jsonl")).unwrap();
    assert!(!journal.contains("Bearer secret"));
}

#[test]
fn only_legacy_resume_without_routing_hints_discovers_official() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);

    // A new thread never guesses Official when neither trusted routing
    // authority can classify it.
    let start_line = r#"{"id":1,"method":"thread/start","params":{"model":"unmapped-model"}}"#;
    assert!(matches!(
        state.on_client_line(start_line),
        Err(BridgeError::MissingRoutingAuthority)
    ));

    // A pre-bridge Official thread is the sole compatibility exception.
    let resume_line =
        r#"{"id":2,"method":"thread/resume","params":{"threadId":"thread-unbound-1"}}"#;
    let actions = state.on_client_line(resume_line).unwrap();
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
    ));

    // Failed discovery is not an immutable binding.
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":2,"error":{"code":-32000,"message":"thread not found"}}"#,
        )
        .unwrap();
    assert!(state.store.get("thread-unbound-1").unwrap().is_none());

    let unknown_model_resume = r#"{"id":3,"method":"thread/resume","params":{"threadId":"thread-unbound-2","model":"unknown-third-party"}}"#;
    assert!(matches!(
        state.on_client_line(unknown_model_resume),
        Err(BridgeError::MissingRoutingAuthority)
    ));
}

#[test]
fn mapped_third_party_start_without_model_provider_routes_enhanced() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let model = "mapped-qwen".to_string();
    state.model_provider_map.models.insert(
        model.clone(),
        ModelProviderRoute {
            provider_id: "qwen".into(),
            child_provider_id: "vellum".into(),
        },
    );
    let line = json!({"id": 8, "method": "thread/start", "params": {"model": model}});
    let actions = state.on_client_line(&line.to_string()).unwrap();
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, _)
    ));
}

/// Desktop naming the built-in `openai` provider still lands on the Official
/// plane, but never on the built-in table: that table reaches ChatGPT with the
/// Codex install's own `auth.json`, so a turn on it would ignore the account
/// Vellum has selected and stay invisible to usage and quota.
#[test]
fn start_with_openai_model_provider_routes_to_official_through_vellum() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let line =
        r#"{"id":1,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5.5"}}"#;
    let actions = state.on_client_line(line).unwrap();
    assert_eq!(
        actions[0],
        BridgeAction::ToChild(
            ExecutionPlane::OfficialCodex,
            json!({"id": 1, "method": "thread/start", "params": {"model": "gpt-5.5", "modelProvider": "vellum-official"}})
        )
    );
}

/// The bug this exists to stop: a thread created seconds before a restart, on
/// the Official plane, so Vellum's own in-flight counter read zero and the
/// restart went ahead. What the bridge sees has to reach the attestation.
#[test]
fn a_streaming_turn_is_open_from_the_request_until_the_completed_notification() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "thread-1");
    assert_eq!(state.attestation.snapshot().open_turns, 0);

    state
        .on_client_line(
            &json!({"id": 2, "method": "turn/start", "params": {"threadId": "thread-1"}})
                .to_string(),
        )
        .unwrap();
    assert_eq!(state.attestation.snapshot().open_turns, 1);
    assert!(state.attestation.snapshot().has_open_turn());

    // `turn/start` only acknowledges. The turn is still running.
    state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            &json!({"id": 2, "result": {}}).to_string(),
        )
        .unwrap();
    assert_eq!(state.attestation.snapshot().open_turns, 1);

    state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            &json!({"method": "turn/completed", "params": {"threadId": "thread-1"}}).to_string(),
        )
        .unwrap();
    assert_eq!(state.attestation.snapshot().open_turns, 0);
}

/// `turn/create` carries the whole turn in its response, so that response is
/// the end of it and there is no notification to wait for.
#[test]
fn a_blocking_turn_closes_when_its_own_response_arrives() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "thread-1");
    state
        .on_client_line(
            &json!({"id": 2, "method": "turn/create", "params": {"threadId": "thread-1"}})
                .to_string(),
        )
        .unwrap();
    assert_eq!(state.attestation.snapshot().open_turns, 1);
    state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            &json!({"id": 2, "result": {"turn": {"status": "completed"}}}).to_string(),
        )
        .unwrap();
    assert_eq!(state.attestation.snapshot().open_turns, 0);
}

/// A turn that was refused never ran. Counting it would refuse every restart
/// from then on, which is a worse failure than the one being fixed.
#[test]
fn a_refused_turn_does_not_leave_the_bridge_looking_busy() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "thread-1");
    state
        .on_client_line(
            &json!({"id": 2, "method": "turn/start", "params": {"threadId": "thread-1"}})
                .to_string(),
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::EnhancedCodex,
            &json!({"id": 2, "error": {"code": -32000, "message": "refused"}}).to_string(),
        )
        .unwrap();
    assert_eq!(state.attestation.snapshot().open_turns, 0);
}

/// A dead child cannot still be mid-turn, but the other plane can.
#[test]
fn a_dead_child_takes_only_its_own_turns_with_it() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    start_enhanced_thread(&mut state, "qwen", "qwen3-coder", "thread-1");
    state
        .on_client_line(
            &json!({"id": 5, "method": "thread/start", "params": {"modelProvider": "openai", "model": "gpt-5.6-sol"}})
                .to_string(),
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            &json!({"id": 5, "result": {"thread": {"id": "thread-official"}}}).to_string(),
        )
        .unwrap();
    for (id, thread) in [(6, "thread-1"), (7, "thread-official")] {
        state
            .on_client_line(
                &json!({"id": id, "method": "turn/start", "params": {"threadId": thread}})
                    .to_string(),
            )
            .unwrap();
    }
    assert_eq!(state.attestation.snapshot().open_turns, 2);

    state.mark_child_exited(ExecutionPlane::EnhancedCodex, "died");
    assert_eq!(
        state.attestation.snapshot().open_turns,
        1,
        "the Official turn is still running"
    );
}

#[test]
fn account_read_names_the_live_relay_as_desktops_backend() {
    let temp = tempfile::tempdir().unwrap();
    let mut bridge = state(&temp);
    let account = |id: u64| {
        json!({"id": id, "result": {
            "account": {"type": "chatgpt"},
            "workspaceRouting": {"chatgptAccountId": "acct", "backendOrigin": "https://chatgpt.com"}
        }})
    };
    let read = |bridge: &mut BridgeState, id: u64| {
        bridge
            .on_client_line(&json!({"id": id, "method": "account/read", "params": {}}).to_string())
            .unwrap();
        let actions = bridge
            .on_child_line(ExecutionPlane::OfficialCodex, &account(id).to_string())
            .unwrap();
        let BridgeAction::ToClient(response) = &actions[0] else {
            panic!("account/read answers Desktop")
        };
        response["result"]["workspaceRouting"]["backendOrigin"].clone()
    };

    // Not adopted by Desktop, or nothing advertised: untouched.
    assert_eq!(read(&mut bridge, 1), "https://chatgpt.com");
    let advertisement = backend_relay::advertisement_path(temp.path());
    bridge.backend_relay = Some(advertisement.clone());
    assert_eq!(read(&mut bridge, 2), "https://chatgpt.com");

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    backend_relay::advertise(
        temp.path(),
        &backend_relay::RelayAdvertisement {
            origin: "https://localhost:8000".into(),
            port: listener.local_addr().unwrap().port(),
            certificate_sha256: "00".into(),
        },
    )
    .unwrap();
    assert_eq!(read(&mut bridge, 3), "https://localhost:8000");

    // Only account/read responses are rewritten.
    let actions = bridge
        .on_child_line(ExecutionPlane::OfficialCodex, &account(4).to_string())
        .unwrap();
    let BridgeAction::ToClient(response) = &actions[0] else {
        panic!("response passes through")
    };
    assert_eq!(
        response["result"]["workspaceRouting"]["backendOrigin"],
        "https://chatgpt.com"
    );
}

#[test]
fn bridge_without_enhanced_routes_all_models_to_official_and_preserves_backend_rewrite() {
    let temp = tempfile::tempdir().unwrap();
    let mut bridge = state(&temp);
    bridge.enhanced_digest.clear();
    bridge.providers = TrustedProviderSet::new(vec!["openai".into(), "qwen".into()], Vec::new());
    bridge
        .attestation
        .mark_exited(ExecutionPlane::EnhancedCodex);
    let initialize = bridge
        .on_client_line(r#"{"id":1,"method":"initialize","params":{}}"#)
        .unwrap();
    assert_eq!(initialize.len(), 1);
    assert!(matches!(
        initialize[0],
        BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
    ));
    bridge
        .on_child_line(ExecutionPlane::OfficialCodex, r#"{"id":1,"result":{}}"#)
        .unwrap();
    assert_eq!(
        bridge.attestation.snapshot().state,
        crate::enhanced_runtime::BridgeLifecycle::Degraded
    );
    for (id, provider) in [(2, "openai"), (3, "qwen")] {
        let actions = bridge.on_client_line(&json!({"id":id,"method":"thread/start","params":{"model":"model","modelProvider":provider}}).to_string()).unwrap();
        assert!(matches!(
            actions[0],
            BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)
        ));
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    backend_relay::advertise(
        temp.path(),
        &backend_relay::RelayAdvertisement {
            origin: "https://localhost".into(),
            port: listener.local_addr().unwrap().port(),
            certificate_sha256: "00".into(),
        },
    )
    .unwrap();
    bridge.backend_relay = Some(backend_relay::advertisement_path(temp.path()));
    bridge
        .on_client_line(r#"{"id":4,"method":"account/read","params":{}}"#)
        .unwrap();
    let actions = bridge.on_child_line(ExecutionPlane::OfficialCodex, r#"{"id":4,"result":{"account":{"type":"chatgpt"},"workspaceRouting":{"chatgptAccountId":"fixture","backendOrigin":"https://chatgpt.com"}}}"#).unwrap();
    let BridgeAction::ToClient(response) = &actions[0] else {
        panic!("response")
    };
    assert_eq!(
        response["result"]["workspaceRouting"]["backendOrigin"],
        "https://localhost"
    );
}

const REFUSED_SWITCH_FROM_OPENAI: &str = "failed to load configuration: Cannot change this thread's model provider from `openai` to `vellum-official` on resume.";

fn resume_and_refuse_switch(state: &mut BridgeState, id: u64, thread: &str) {
    state
        .on_client_line(
            &json!({"id": id, "method": "thread/resume", "params": {"threadId": thread, "modelProvider": "openai"}})
                .to_string(),
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            &json!({"id": id, "error": {"code": -32600, "message": REFUSED_SWITCH_FROM_OPENAI}})
                .to_string(),
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            &json!({"id": id, "result": {"thread": {"id": thread, "modelProvider": "openai"}}})
                .to_string(),
        )
        .unwrap();
}

/// Codex 0.171 keeps a thread on the table it was saved under. A thread Desktop
/// recorded on the built-in `openai` table before Vellum must still open even
/// when the bridge cannot move it (this state knows no Official CODEX_HOME), so
/// the bridge resends the resume without a provider, and that thread's
/// sub-agents may stay on the same table.
#[test]
fn a_pre_vellum_openai_thread_resumes_on_its_saved_table_when_official_refuses_the_switch() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let resume = json!({
        "id": 7,
        "method": "thread/resume",
        "params": {"threadId": "legacy-thread", "modelProvider": "openai"}
    });
    assert_eq!(
        state.on_client_line(&resume.to_string()).unwrap(),
        vec![BridgeAction::ToChild(
            ExecutionPlane::OfficialCodex,
            json!({
                "id": 7,
                "method": "thread/resume",
                "params": {"threadId": "legacy-thread", "modelProvider": "vellum-official"}
            })
        )]
    );

    let refused =
        json!({"id": 7, "error": {"code": -32600, "message": REFUSED_SWITCH_FROM_OPENAI}});
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::OfficialCodex, &refused.to_string())
            .unwrap(),
        vec![BridgeAction::ToChild(
            ExecutionPlane::OfficialCodex,
            json!({"id": 7, "method": "thread/resume", "params": {"threadId": "legacy-thread"}})
        )]
    );
    assert!(state.store.get("legacy-thread").unwrap().is_none());

    let resumed =
        json!({"id": 7, "result": {"thread": {"id": "legacy-thread", "modelProvider": "openai"}}});
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::OfficialCodex, &resumed.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(resumed)]
    );
    let binding = state.store.get("legacy-thread").unwrap().unwrap();
    assert_eq!(binding.plane, ExecutionPlane::OfficialCodex);

    for (child, parent) in [
        ("legacy-child", "legacy-thread"),
        ("legacy-grandchild", "legacy-child"),
    ] {
        let started = json!({
            "method": "thread/started",
            "params": {"thread": {"id": child, "parentThreadId": parent, "modelProvider": "openai"}}
        });
        assert_eq!(
            state
                .on_child_line(ExecutionPlane::OfficialCodex, &started.to_string())
                .unwrap(),
            vec![BridgeAction::ToClient(started)]
        );
        assert!(state.store.get(child).unwrap().is_some());
    }
}

/// Once bound, the same thread resumes with Desktop's own `openai` hint and no
/// refusal, so its table is read from Official's answer, not from a resend.
#[test]
fn a_bound_openai_thread_resumed_after_a_restart_still_admits_its_sub_agents() {
    let temp = tempfile::tempdir().unwrap();
    {
        let mut first = state(&temp);
        resume_and_refuse_switch(&mut first, 1, "legacy-thread");
    }
    let mut state = state(&temp);
    let resume = json!({
        "id": 2,
        "method": "thread/resume",
        "params": {"threadId": "legacy-thread", "modelProvider": "openai"}
    });
    assert_eq!(
        state.on_client_line(&resume.to_string()).unwrap(),
        vec![BridgeAction::ToChild(ExecutionPlane::OfficialCodex, resume)]
    );
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":2,"result":{"thread":{"id":"legacy-thread","modelProvider":"openai"}}}"#,
        )
        .unwrap();

    let started = json!({
        "method": "thread/started",
        "params": {"thread": {
            "id": "legacy-child",
            "parentThreadId": "legacy-thread",
            "modelProvider": "openai"
        }}
    });
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::OfficialCodex, &started.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(started)]
    );
}

#[test]
fn only_the_builtin_openai_refusal_is_resent_and_routed_threads_keep_their_children() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    state
        .on_client_line(
            r#"{"id":3,"method":"thread/resume","params":{"threadId":"other-thread","modelProvider":"openai"}}"#,
        )
        .unwrap();
    let refused = json!({"id": 3, "error": {
        "code": -32600,
        "message": "failed to load configuration: Cannot change this thread's model provider from `vellum` to `vellum-official` on resume."
    }});
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::OfficialCodex, &refused.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(refused)]
    );
    assert!(state.store.get("other-thread").unwrap().is_none());

    state
        .on_client_line(
            r#"{"id":4,"method":"thread/start","params":{"modelProvider":"openai","model":"gpt-5.1-codex"}}"#,
        )
        .unwrap();
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":4,"result":{"thread":{"id":"routed-thread","modelProvider":"vellum-official"}}}"#,
        )
        .unwrap();
    let leaked = json!({
        "method": "thread/started",
        "params": {"thread": {
            "id": "leaked-child",
            "parentThreadId": "routed-thread",
            "modelProvider": "openai"
        }}
    });
    assert!(matches!(
        state.on_child_line(ExecutionPlane::OfficialCodex, &leaked.to_string()),
        Err(BridgeError::ProviderSwitchForbidden { .. })
    ));
    assert!(state.store.get("leaked-child").unwrap().is_none());
}

/// A CODEX_HOME holding an older and the current state database, each with the
/// given `threads` rows.
fn codex_home_with_threads(temp: &tempfile::TempDir, threads: &[(&str, &str)]) -> PathBuf {
    let home = temp.path().join("codex-home");
    std::fs::create_dir_all(&home).unwrap();
    for version in [4, 5] {
        let connection =
            rusqlite::Connection::open(home.join(format!("state_{version}.sqlite"))).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE threads (id TEXT PRIMARY KEY, model_provider TEXT NOT NULL)",
            )
            .unwrap();
        for (id, provider) in threads {
            connection
                .execute(
                    "INSERT INTO threads VALUES (?1, ?2)",
                    rusqlite::params![id, provider],
                )
                .unwrap();
        }
    }
    home
}

fn saved_provider(home: &Path, version: u32, thread: &str) -> String {
    rusqlite::Connection::open(home.join(format!("state_{version}.sqlite")))
        .unwrap()
        .query_row(
            "SELECT model_provider FROM threads WHERE id = ?1",
            [thread],
            |row| row.get(0),
        )
        .unwrap()
}

fn refuse_switch(state: &mut BridgeState, id: u64) -> Vec<BridgeAction> {
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            &json!({"id": id, "error": {"code": -32600, "message": REFUSED_SWITCH_FROM_OPENAI}})
                .to_string(),
        )
        .unwrap()
}

/// The refusal is answered by moving the thread's saved provider, so the
/// thread resumes on Vellum's table and its turns follow Vellum's account
/// choice and quota pool like any thread started under Vellum.
#[test]
fn a_pre_vellum_openai_thread_moves_to_vellum_official_when_official_refuses() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let home = codex_home_with_threads(
        &temp,
        &[("legacy-thread", "openai"), ("other-thread", "openai")],
    );
    state.official_codex_home = Some(home.clone());
    let named = json!({
        "id": 7,
        "method": "thread/resume",
        "params": {"threadId": "legacy-thread", "modelProvider": "vellum-official"}
    });
    assert_eq!(
        state
            .on_client_line(
                r#"{"id":7,"method":"thread/resume","params":{"threadId":"legacy-thread","modelProvider":"openai"}}"#
            )
            .unwrap(),
        vec![BridgeAction::ToChild(
            ExecutionPlane::OfficialCodex,
            named.clone()
        )]
    );

    assert_eq!(
        refuse_switch(&mut state, 7),
        vec![BridgeAction::ToChild(ExecutionPlane::OfficialCodex, named)]
    );
    assert_eq!(saved_provider(&home, 5, "legacy-thread"), "vellum-official");
    assert_eq!(saved_provider(&home, 5, "other-thread"), "openai");
    assert_eq!(saved_provider(&home, 4, "legacy-thread"), "openai");
    assert!(
        QualificationJournal::read(&temp.path().join("journal.jsonl"))
            .iter()
            .any(|entry| matches!(
                entry,
                JournalEntry::ThreadProviderMoved { thread_id, from, to, database, .. }
                    if thread_id == "legacy-thread"
                        && from == "openai"
                        && to == "vellum-official"
                        && database.ends_with("state_5.sqlite")
            ))
    );

    let resumed = json!({"id": 7, "result": {"thread": {
        "id": "legacy-thread",
        "modelProvider": "vellum-official"
    }}});
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::OfficialCodex, &resumed.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(resumed)]
    );
    assert_eq!(
        state.store.get("legacy-thread").unwrap().unwrap().plane,
        ExecutionPlane::OfficialCodex
    );

    // Its sub-agents now follow the route like any Vellum thread's.
    let child = |id: &str, provider: &str| {
        json!({
            "method": "thread/started",
            "params": {"thread": {"id": id, "parentThreadId": "legacy-thread", "modelProvider": provider}}
        })
        .to_string()
    };
    assert!(matches!(
        state.on_child_line(
            ExecutionPlane::OfficialCodex,
            &child("direct-child", "openai")
        ),
        Err(BridgeError::ProviderSwitchForbidden { .. })
    ));
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            &child("routed-child", "vellum-official"),
        )
        .unwrap();
    assert!(state.store.get("routed-child").unwrap().is_some());
}

/// Whatever goes wrong after the move, the thread still opens on the table it
/// was saved under, and a thread that is not there is never touched.
#[test]
fn a_thread_that_cannot_be_moved_or_is_still_refused_opens_on_its_saved_table() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let home = codex_home_with_threads(&temp, &[("legacy-thread", "openai")]);
    state.official_codex_home = Some(home.clone());
    let unnamed = |id: u64, thread: &str| {
        BridgeAction::ToChild(
            ExecutionPlane::OfficialCodex,
            json!({"id": id, "method": "thread/resume", "params": {"threadId": thread}}),
        )
    };

    // Official still refuses after the move.
    state
        .on_client_line(
            r#"{"id":1,"method":"thread/resume","params":{"threadId":"legacy-thread","modelProvider":"openai"}}"#,
        )
        .unwrap();
    assert!(matches!(
        refuse_switch(&mut state, 1).as_slice(),
        [BridgeAction::ToChild(ExecutionPlane::OfficialCodex, _)]
    ));
    assert_eq!(saved_provider(&home, 5, "legacy-thread"), "vellum-official");
    assert_eq!(
        refuse_switch(&mut state, 1),
        vec![unnamed(1, "legacy-thread")]
    );
    // The row goes back to the table Codex is actually serving it on.
    assert_eq!(saved_provider(&home, 5, "legacy-thread"), "openai");
    let moves = QualificationJournal::read(&temp.path().join("journal.jsonl"))
        .into_iter()
        .filter_map(|entry| match entry {
            JournalEntry::ThreadProviderMoved { from, to, .. } => Some((from, to)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        moves,
        vec![
            ("openai".to_string(), "vellum-official".to_string()),
            ("vellum-official".to_string(), "openai".to_string())
        ]
    );

    // A thread the state database does not hold on `openai`.
    state
        .on_client_line(
            r#"{"id":2,"method":"thread/resume","params":{"threadId":"unknown-thread","modelProvider":"openai"}}"#,
        )
        .unwrap();
    assert_eq!(
        refuse_switch(&mut state, 2),
        vec![unnamed(2, "unknown-thread")]
    );
    assert_eq!(saved_provider(&home, 4, "legacy-thread"), "openai");
}

/// Desktop offers a model as soon as Vellum republishes the catalog. The
/// bridge started before that must route it once Vellum has moved the
/// launch's map, instead of refusing every new thread until a restart.
#[test]
fn a_model_ticked_after_the_bridge_started_routes_once_the_launch_map_moves() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    let map_path = temp.path().join("model-provider-map.json");
    let mut map = TrustedModelProviderMap::default();
    map.models.insert(
        "vlm-qwen-fast".into(),
        ModelProviderRoute {
            provider_id: "qwen".into(),
            child_provider_id: "vellum".into(),
        },
    );
    map.write(&map_path).unwrap();
    let official = temp.path().join("official.exe");
    std::fs::write(&official, b"official").unwrap();
    let manifest = |launch_id: &str, map_sha256: String| LaunchManifestV1 {
        schema_version: super::super::launch_manifest::LAUNCH_MANIFEST_SCHEMA_VERSION,
        launch_id: launch_id.into(),
        created_at: 1,
        official: RuntimeBinaryIdentity {
            artifact_sha256: "sha256:official".into(),
            executable: official.clone(),
            runtime_digest: "official-digest".into(),
            codex_home: temp.path().join("home"),
        },
        enhanced: None,
        model_provider_map_sha256: map_sha256,
        model_provider_map_path: map_path.clone(),
        binding_db: temp.path().join("bindings.sqlite"),
        official_provider_ids: vec!["openai".into()],
        third_party_provider_ids: vec!["qwen".into()],
        feature_profile: super::super::FEATURE_DEFAULTS_MVP.into(),
        enhanced_commit: String::new(),
        attestation_path: temp.path().join("attestation.json"),
        qualification_journal_path: temp.path().join("journal.jsonl"),
        relay: None,
        official_successors: Vec::new(),
        official_helpers: Vec::new(),
    };
    let manifest_path = temp.path().join("launch-manifest.json");
    state.launch_manifest_path = Some(manifest_path.clone());
    state.launch_id = "launch-test".into();
    state.model_provider_map_sha256 = "sha256:map".into();
    let start = r#"{"id":1,"method":"thread/start","params":{"model":"vlm-qwen-fast"}}"#;

    // Another launch's map, or a file that is not the one the manifest names,
    // is never taken.
    let real = super::super::launch_manifest::sha256_file(&map_path).unwrap();
    manifest("launch-other", real.clone())
        .write(&manifest_path)
        .unwrap();
    assert!(matches!(
        state.on_client_line(start),
        Err(BridgeError::MissingRoutingAuthority)
    ));
    manifest("launch-test", "sha256:not-this-file".into())
        .write(&manifest_path)
        .unwrap();
    assert!(matches!(
        state.on_client_line(start),
        Err(BridgeError::MissingRoutingAuthority)
    ));

    manifest("launch-test", real).write(&manifest_path).unwrap();
    let actions = state.on_client_line(start).unwrap();
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, _)
    ));
}

fn codex_home_with_saved_models(
    temp: &tempfile::TempDir,
    threads: &[(&str, &str, &str)],
) -> PathBuf {
    let home = temp.path().join("codex-home-models");
    std::fs::create_dir_all(&home).unwrap();
    let connection = rusqlite::Connection::open(home.join("state_5.sqlite")).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, model_provider TEXT NOT NULL, model TEXT)",
        )
        .unwrap();
    for (id, provider, model) in threads {
        connection
            .execute(
                "INSERT INTO threads VALUES (?1, ?2, ?3)",
                rusqlite::params![id, provider, model],
            )
            .unwrap();
    }
    home
}

fn refuse_switch_from(state: &mut BridgeState, id: u64, saved: &str) -> Vec<BridgeAction> {
    state
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            &json!({"id": id, "error": {"code": -32600, "message": format!(
                "Cannot change this thread's model provider from `{saved}` to `vellum-official` on resume."
            )}})
            .to_string(),
        )
        .unwrap()
}

/// A third-party thread the bridge never bound (started by the Codex CLI, or
/// any client other than Desktop) arrives as a bare resume and was sent to
/// Official on `vellum-official`. Codex refused, and Desktop could never open
/// the thread. The bridge now resumes it on the route of the model it was
/// saved with.
#[test]
fn an_unbound_third_party_thread_resumes_on_the_route_it_was_saved_under() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    state.model_provider_map.models.insert(
        "vlm-qwen-fast".into(),
        ModelProviderRoute {
            provider_id: "qwen".into(),
            child_provider_id: "vellum".into(),
        },
    );
    state.official_codex_home = Some(codex_home_with_saved_models(
        &temp,
        &[("cli-thread", "vellum", "vlm-qwen-fast")],
    ));

    let first = state
        .on_client_line(r#"{"id":9,"method":"thread/resume","params":{"threadId":"cli-thread"}}"#)
        .unwrap();
    assert!(matches!(
        &first[0],
        BridgeAction::ToChild(ExecutionPlane::OfficialCodex, request)
            if request["params"]["modelProvider"] == "vellum-official"
    ));

    let resent = refuse_switch_from(&mut state, 9, "vellum");
    assert_eq!(
        resent,
        vec![BridgeAction::ToChild(
            ExecutionPlane::EnhancedCodex,
            json!({
                "id": 9,
                "method": "thread/resume",
                "params": {
                    "threadId": "cli-thread",
                    "model": "vlm-qwen-fast",
                    "modelProvider": "vellum"
                }
            })
        )]
    );

    let resumed =
        json!({"id": 9, "result": {"thread": {"id": "cli-thread", "modelProvider": "vellum"}}});
    assert_eq!(
        state
            .on_child_line(ExecutionPlane::EnhancedCodex, &resumed.to_string())
            .unwrap(),
        vec![BridgeAction::ToClient(resumed)]
    );
    let binding = state.store.get("cli-thread").unwrap().unwrap();
    assert_eq!(binding.provider_id, "qwen");
    assert_eq!(binding.model_id, "vlm-qwen-fast");
}

/// Without a route for the saved model there is nothing trusted to resume the
/// thread on, so Desktop gets the refusal exactly as before. The same holds
/// when the route serves a different table than the one the thread is on.
#[test]
fn an_unbound_thread_whose_saved_model_has_no_matching_route_keeps_the_refusal() {
    let temp = tempfile::tempdir().unwrap();
    let mut state = state(&temp);
    state.model_provider_map.models.insert(
        "vlm-qwen-fast".into(),
        ModelProviderRoute {
            provider_id: "qwen".into(),
            child_provider_id: "vellum".into(),
        },
    );
    state.official_codex_home = Some(codex_home_with_saved_models(
        &temp,
        &[
            ("unmapped-thread", "vellum", "vlm-gone"),
            ("other-table-thread", "elsewhere", "vlm-qwen-fast"),
        ],
    ));

    for (id, thread, saved) in [
        (11, "unmapped-thread", "vellum"),
        (12, "other-table-thread", "elsewhere"),
    ] {
        state
            .on_client_line(
                &json!({"id": id, "method": "thread/resume", "params": {"threadId": thread}})
                    .to_string(),
            )
            .unwrap();
        let answer = refuse_switch_from(&mut state, id, saved);
        assert!(
            matches!(&answer[..], [BridgeAction::ToClient(value)] if value.get("error").is_some()),
            "{thread}: {answer:?}"
        );
        assert!(state.store.get(thread).unwrap().is_none());
    }
}

fn bridge_only_with_qwen_route(temp: &tempfile::TempDir) -> BridgeState {
    let mut bridge = state(temp);
    bridge.enhanced_digest.clear();
    bridge.providers = TrustedProviderSet::new(vec!["openai".into(), "qwen".into()], Vec::new());
    bridge
        .attestation
        .mark_exited(ExecutionPlane::EnhancedCodex);
    bridge.model_provider_map.models.insert(
        "vlm-qwen".into(),
        ModelProviderRoute {
            provider_id: "qwen".into(),
            child_provider_id: "vellum".into(),
        },
    );
    bridge
}

/// Desktop let the user continue an Official thread on a third-party model,
/// then "fork" failed with "bound to provider openai-official; switching to
/// 806-2 requires a new thread" -- although a fork is that new thread. The
/// fork now binds to the model it asks for when both run in the same Codex.
#[test]
fn forking_an_official_thread_onto_a_third_party_model_binds_the_fork_to_that_route() {
    let temp = tempfile::tempdir().unwrap();
    let mut bridge = bridge_only_with_qwen_route(&temp);
    bridge
        .on_client_line(
            r#"{"id":1,"method":"thread/start","params":{"model":"gpt-6","modelProvider":"openai"}}"#,
        )
        .unwrap();
    bridge
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":1,"result":{"thread":{"id":"official-thread"}}}"#,
        )
        .unwrap();

    let actions = bridge
        .on_client_line(
            r#"{"id":2,"method":"thread/fork","params":{"threadId":"official-thread","model":"vlm-qwen"}}"#,
        )
        .unwrap();
    assert!(matches!(
        &actions[0],
        BridgeAction::ToChild(ExecutionPlane::OfficialCodex, request)
            if request["params"]["modelProvider"] == "vellum"
    ));
    bridge
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":2,"result":{"thread":{"id":"forked-thread"}}}"#,
        )
        .unwrap();
    let fork = bridge.store.get("forked-thread").unwrap().unwrap();
    assert_eq!(fork.provider_id, "qwen");
    assert_eq!(fork.model_id, "vlm-qwen");
    let source = bridge.store.get("official-thread").unwrap().unwrap();
    assert_eq!(source.provider_id, "openai");
}

/// With an Enhanced core the third-party route runs in a different Codex
/// than the Official thread's history, so the fork still fails closed.
#[test]
fn forking_across_planes_still_fails_closed() {
    let temp = tempfile::tempdir().unwrap();
    let mut bridge = state(&temp);
    bridge.model_provider_map.models.insert(
        "vlm-qwen".into(),
        ModelProviderRoute {
            provider_id: "qwen".into(),
            child_provider_id: "vellum".into(),
        },
    );
    bridge
        .on_client_line(
            r#"{"id":1,"method":"thread/start","params":{"model":"gpt-6","modelProvider":"openai"}}"#,
        )
        .unwrap();
    bridge
        .on_child_line(
            ExecutionPlane::OfficialCodex,
            r#"{"id":1,"result":{"thread":{"id":"official-thread"}}}"#,
        )
        .unwrap();
    let forked = bridge.on_client_line(
        r#"{"id":2,"method":"thread/fork","params":{"threadId":"official-thread","model":"vlm-qwen"}}"#,
    );
    assert!(matches!(
        forked,
        Err(BridgeError::ProviderSwitchForbidden { .. })
    ));
}
