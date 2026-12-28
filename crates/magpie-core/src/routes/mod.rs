pub mod agents;
pub mod bots;
pub mod capabilities;
pub mod collab;
pub mod computer_use;
pub mod ecosystem;
pub mod files;
pub mod gateway;
pub mod im;
pub mod kernel;
pub mod llm;
pub mod mesh;
pub mod pets_voice;
pub mod plugins;
pub mod projects;
pub mod sessions;
pub mod system;
pub mod usage;
pub mod workbench;
pub mod workflows;

use axum::routing::{delete, get, patch, post};
use axum::Router;

use crate::server::AppState;

pub fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/api/health", get(system::handle_health))
        .route(
            "/api/projects",
            get(projects::handle_list_projects).post(projects::handle_create_project),
        )
        .route(
            "/api/projects/{id}",
            get(projects::handle_get_project).delete(projects::handle_delete_project),
        )
        .route(
            "/api/agents/definitions",
            get(agents::handle_list_definitions).post(agents::handle_upsert_definition),
        )
        .route(
            "/api/agents/definitions/{id}",
            delete(agents::handle_delete_definition),
        )
        .route("/api/agents/instances", get(agents::handle_list_instances))
        .route(
            "/api/agents/instances/spawn",
            post(agents::handle_spawn_instance),
        )
        .route(
            "/api/agents/instances/{id}/stop",
            post(agents::handle_stop_instance),
        )
        .route(
            "/api/agents/instances/{id}/logs",
            get(agents::handle_instance_logs),
        )
        .route("/api/agents/runtimes", get(agents::handle_list_runtimes))
        .route(
            "/api/agents/instances/{id}/restart",
            post(agents::handle_restart_instance),
        )
        .route(
            "/api/agents/instances/{id}/send",
            post(agents::handle_send_instance_followup),
        )
        .route(
            "/api/llm/providers",
            get(llm::handle_list_llm_providers).post(llm::handle_upsert_llm_provider),
        )
        .route(
            "/api/llm/providers/{id}",
            delete(llm::handle_delete_llm_provider),
        )
        .route(
            "/api/llm/providers/{id}/test",
            post(llm::handle_test_llm_provider),
        )
        .route("/api/models/catalog", get(llm::handle_models_catalog))
        .route("/api/sessions/search", get(sessions::handle_search_sessions))
        .route("/api/sessions/create", post(sessions::handle_create_session))
        .route(
            "/api/sessions/{id}",
            patch(sessions::handle_update_session).delete(sessions::handle_delete_session),
        )
        .route("/api/sessions/{id}/fork", post(sessions::handle_fork_session))
        .route(
            "/api/sessions/{id}/attachments",
            get(sessions::handle_list_session_attachments)
                .post(sessions::handle_add_session_attachment),
        )
        .route(
            "/api/sessions/{id}/attachments/{att_id}",
            delete(sessions::handle_delete_session_attachment),
        )
        .route(
            "/api/sessions/{id}/transcript",
            get(sessions::handle_session_transcript),
        )
        .route(
            "/api/sessions/{id}/chat",
            post(sessions::handle_session_chat),
        )
        .route(
            "/api/sessions/{id}/model",
            post(sessions::handle_set_session_model),
        )
        .route(
            "/api/sessions/{id}/pty",
            post(sessions::handle_open_session_pty),
        )
        .route("/api/bridge/handshake", post(sessions::handle_handshake))
        .route("/api/mcp/{tool}", post(sessions::handle_mcp_tool))
        .route("/api/state", get(sessions::handle_state))
        .route("/api/hud-snapshot", get(sessions::handle_hud_snapshot))
        .route("/api/quotas", get(usage::handle_quotas))
        .route("/api/tokens", get(usage::handle_tokens))
        .route("/api/tokens/series", get(usage::handle_tokens_series))
        .route("/api/recommendations", get(usage::handle_recommendations))
        .route("/api/agents", get(agents::handle_agents))
        .route(
            "/api/settings",
            get(system::handle_get_settings).post(system::handle_post_settings),
        )
        .route("/api/channel", get(sessions::handle_channel))
        .route("/api/asks/answer", post(sessions::handle_legacy_ask_answer))
        .route("/api/prompt", post(sessions::handle_prompt))
        .route("/api/send", post(sessions::handle_send))
        .route("/api/message", get(sessions::handle_get_message))
        .route("/api/asks", get(sessions::handle_list_asks))
        .route("/api/asks/decide", post(sessions::handle_decide_ask))
        .route("/api/plugins", get(plugins::handle_list_plugins))
        .route("/api/plugins/install", post(plugins::handle_install_plugin))
        .route(
            "/api/plugins/{id}/toggle",
            post(plugins::handle_toggle_plugin),
        )
        .route("/api/plugins/{id}/rpc", post(plugins::handle_plugin_rpc))
        .route(
            "/api/plugins/{id}/ui-slot",
            get(plugins::handle_plugin_ui_slot),
        )
        .route("/api/intel/resets", get(usage::handle_intel_resets))
        .route("/api/intel/briefing", get(usage::handle_intel_briefing))
        .route("/api/intel/deals", get(usage::handle_intel_deals))
        .route("/api/intel/health", get(usage::handle_intel_health))
        .route("/api/intel/refresh", post(usage::handle_intel_refresh))
        .route("/api/pets/state", get(plugins::handle_pets_state))
        .route("/api/pets/say", post(plugins::handle_pets_say))
        .route("/api/pets/emote", post(plugins::handle_pets_emote))
        .route("/api/pets/interact", post(plugins::handle_pets_interact))
        .route("/api/pets/move", post(plugins::handle_pets_move))
        .route(
            "/api/pets/focus-shield",
            post(plugins::handle_pets_focus_shield),
        )
        .route("/api/pets/packs", get(plugins::handle_list_petpacks))
        .route(
            "/api/pets/packs/import",
            post(plugins::handle_import_petpack),
        )
        .route(
            "/api/pets/packs/{id}",
            delete(plugins::handle_delete_petpack),
        )
        .route(
            "/api/pets/packs/{id}/asset/{*path}",
            get(plugins::handle_petpack_asset),
        )
        .route(
            "/api/pets/bindings",
            get(pets_voice::handle_list_pet_bindings).post(pets_voice::handle_upsert_pet_binding),
        )
        .route(
            "/api/pets/bindings/{pet_id}",
            delete(pets_voice::handle_delete_pet_binding),
        )
        .route(
            "/api/pets/{pet_id}/history",
            get(pets_voice::handle_pet_history).delete(pets_voice::handle_clear_pet_history),
        )
        .route(
            "/api/pets/{pet_id}/converse",
            post(pets_voice::handle_pet_converse),
        )
        .route("/api/pets/voice/wake", post(pets_voice::handle_voice_wake))
        .route(
            "/api/pets/tool-activity",
            post(pets_voice::handle_pet_tool_activity),
        )
        .route(
            "/api/pets/quota-mood",
            post(pets_voice::handle_pet_quota_mood),
        )
        .route(
            "/api/computer-use/status",
            get(computer_use::handle_computer_use_status),
        )
        .route(
            "/api/computer-use/mode",
            post(computer_use::handle_computer_use_set_mode),
        )
        .route(
            "/api/computer-use/windows",
            get(computer_use::handle_computer_use_windows),
        )
        .route(
            "/api/computer-use/command",
            post(computer_use::handle_computer_use_command),
        )
        .route(
            "/api/computer-use/emergency-stop",
            post(computer_use::handle_computer_use_emergency_stop),
        )
        .route(
            "/api/computer-use/reset",
            post(computer_use::handle_computer_use_reset),
        )
        .route(
            "/api/voice/capabilities",
            get(pets_voice::handle_voice_capabilities),
        )
        .route(
            "/api/voice/config",
            get(pets_voice::handle_get_voice_config).post(pets_voice::handle_save_voice_config),
        )
        .route("/api/voice/stt", post(pets_voice::handle_voice_stt))
        .route("/api/voice/tts", post(pets_voice::handle_voice_tts))
        .route("/api/mesh/status", get(mesh::handle_mesh_status))
        .route("/api/mesh/pair-qr", post(mesh::handle_mesh_pair_qr))
        .route("/api/mesh/pair", post(mesh::handle_mesh_pair))
        .route(
            "/api/mesh/peers/{env_id}",
            delete(mesh::handle_mesh_delete_peer),
        )
        .route(
            "/api/mesh/peers/{env_id}/device-task",
            post(mesh::handle_mesh_dispatch_device_task),
        )
        .route("/api/mesh/outbox", get(mesh::handle_mesh_list_outbox))
        .route(
            "/api/mesh/outbox/{id}",
            delete(mesh::handle_mesh_delete_outbox),
        )
        .route("/api/wearable/frame", get(mesh::handle_wearable_frame))
        .route("/api/wearable/decide", post(mesh::handle_wearable_decide))
        .route("/api/im/status", get(im::handle_im_status))
        .route("/api/im/config", post(im::handle_im_save_config))
        .route("/api/im/bind-code", post(im::handle_im_bind_code))
        .route("/api/im/bindings", get(im::handle_im_list_bindings))
        .route(
            "/api/im/bindings/{id}",
            delete(im::handle_im_delete_binding),
        )
        .route(
            "/api/im/workers/onebot/start",
            post(im::handle_im_start_onebot),
        )
        .route(
            "/api/im/workers/onebot/stop",
            post(im::handle_im_stop_onebot),
        )
        .route(
            "/api/im/workers/qq-official/start",
            post(im::handle_im_start_qq_official),
        )
        .route(
            "/api/im/workers/qq-official/stop",
            post(im::handle_im_stop_qq_official),
        )
        .route(
            "/api/im/wecom/push-ask",
            post(im::handle_im_wecom_push_ask),
        )
        .route("/api/im/push-text", post(im::handle_im_push_text))
        .route("/api/im/push-ask", post(im::handle_im_push_ask))
        .route(
            "/api/im/workers/bilibili-live/start",
            post(im::handle_im_start_bilibili_live),
        )
        .route(
            "/api/im/workers/bilibili-live/stop",
            post(im::handle_im_stop_bilibili_live),
        )
        .route("/api/collab/templates", get(collab::handle_collab_templates))
        .route(
            "/api/collab/runs",
            get(collab::handle_collab_list_runs).post(collab::handle_collab_create_run),
        )
        .route("/api/collab/runs/{id}", get(collab::handle_collab_get_run))
        .route(
            "/api/collab/runs/{id}/tasks",
            post(collab::handle_collab_add_task),
        )
        .route(
            "/api/collab/runs/{id}/dispatch",
            post(collab::handle_collab_dispatch_run),
        )
        .route(
            "/api/collab/runs/{id}/start",
            post(collab::handle_collab_start_run),
        )
        .route(
            "/api/collab/runs/{id}/pause",
            post(collab::handle_collab_pause_run),
        )
        .route(
            "/api/collab/runs/{id}/cancel",
            post(collab::handle_collab_cancel_run),
        )
        .route(
            "/api/collab/tasks/{id}/complete",
            post(collab::handle_collab_complete_task),
        )
        .route(
            "/api/collab/tasks/{id}/fail",
            post(collab::handle_collab_fail_task),
        )
        .route(
            "/api/collab/tasks/{id}/retry",
            post(collab::handle_collab_retry_task),
        )
        .route(
            "/api/collab/runs/{id}/messages",
            post(collab::handle_collab_post_message),
        )
        .route(
            "/api/collab/runs/{id}/gates",
            post(collab::handle_collab_open_gate),
        )
        .route(
            "/api/collab/gates/{id}/decide",
            post(collab::handle_collab_decide_gate),
        )
        .route(
            "/api/bots",
            get(bots::handle_list_bots).post(bots::handle_save_bot),
        )
        .route(
            "/api/bots/groups",
            get(bots::handle_list_bot_groups).post(bots::handle_save_bot_group),
        )
        .route("/api/bots/groups/{id}", delete(bots::handle_delete_bot_group))
        .route(
            "/api/bots/groups/{id}/messages",
            get(bots::handle_list_group_messages).delete(bots::handle_clear_group_messages),
        )
        .route("/api/bots/groups/{id}/chat", post(bots::handle_group_chat))
        .route("/api/bots/groups/{id}/steer", post(bots::handle_group_steer))
        .route("/api/bots/groups/{id}/cancel", post(bots::handle_group_cancel))
        .route(
            "/api/kernel/sessions/{id}/turn",
            post(kernel::handle_kernel_turn),
        )
        .route(
            "/api/kernel/sessions/{id}/steer",
            post(kernel::handle_kernel_steer),
        )
        .route(
            "/api/kernel/sessions/{id}/cancel",
            post(kernel::handle_kernel_cancel),
        )
        .route(
            "/api/kernel/sessions/{id}/events",
            get(kernel::handle_kernel_events),
        )
        .route(
            "/api/kernel/sessions/{id}/inbox",
            get(kernel::handle_kernel_inbox_list).post(kernel::handle_kernel_inbox_enqueue),
        )
        .route("/api/kernel/leases", get(kernel::handle_list_kernel_leases))
        .route(
            "/api/kernel/attention",
            get(kernel::handle_kernel_attention_list).post(kernel::handle_kernel_attention_record),
        )
        .route(
            "/api/kernel/attention/{id}",
            get(kernel::handle_kernel_attention_get),
        )
        .route(
            "/api/kernel/attention/{id}/ack",
            post(kernel::handle_kernel_attention_ack),
        )
        .route(
            "/api/kernel/attention/{id}/resolve",
            post(kernel::handle_kernel_attention_resolve),
        )
        .route(
            "/api/kernel/attention/{id}/dismiss",
            post(kernel::handle_kernel_attention_dismiss),
        )
        .route(
            "/api/bots/groups/{id}/threads",
            get(bots::handle_list_group_threads).post(bots::handle_create_group_thread),
        )
        .route(
            "/api/bots/groups/{id}/dispatches",
            get(bots::handle_list_group_dispatches),
        )
        .route(
            "/api/bots/threads/{thread_id}",
            delete(bots::handle_delete_bot_thread),
        )
        .route(
            "/api/bots/threads/{thread_id}/fork",
            post(bots::handle_fork_bot_thread),
        )
        .route(
            "/api/bots/threads/{thread_id}/worktrees",
            get(bots::handle_list_thread_worktrees).post(bots::handle_upsert_thread_worktree),
        )
        .route("/api/bots/dispatch", post(bots::handle_bot_dispatch))
        .route("/api/bots/{id}", delete(bots::handle_delete_bot))
        .route("/api/bots/{id}/history", get(bots::handle_bot_history))
        .route(
            "/api/bots/{id}/messages",
            get(bots::handle_list_bot_messages).delete(bots::handle_clear_bot_messages),
        )
        .route("/api/bots/{id}/chat", post(bots::handle_bot_dm_chat))
        .route(
            "/api/bots/{id}/memory/append",
            post(bots::handle_bot_append_memory),
        )
        .route(
            "/api/automations",
            get(bots::handle_list_automations).post(bots::handle_save_automation),
        )
        .route(
            "/api/automations/{id}/run",
            post(bots::handle_run_automation_now),
        )
        .route(
            "/api/automations/{id}",
            delete(bots::handle_delete_automation),
        )
        .route("/api/skills", get(capabilities::handle_list_skills))
        .route("/api/skills/sync", post(capabilities::handle_sync_skill))
        .route(
            "/api/mcp/servers",
            get(capabilities::handle_list_mcp_servers).post(capabilities::handle_add_mcp_server),
        )
        .route(
            "/api/mcp/servers/{id}",
            delete(capabilities::handle_delete_mcp_server),
        )
        .route(
            "/mcp",
            axum::routing::post(gateway::handle_mcp_post).delete(gateway::handle_mcp_delete),
        )
        .route("/api/gateway/status", get(gateway::handle_gateway_status))
        .route(
            "/api/gateway/policy",
            get(gateway::handle_get_gateway_policy).post(gateway::handle_save_gateway_policy),
        )
        .route("/api/gateway/tools", get(gateway::handle_gateway_tools))
        .route("/api/gateway/call", post(gateway::handle_gateway_call))
        .route(
            "/api/gateway/invocations",
            get(gateway::handle_list_gateway_invocations),
        )
        .route(
            "/api/gateway/invocations/{id}",
            get(gateway::handle_get_gateway_invocation),
        )
        .route("/api/gateway/skills", get(gateway::handle_list_gateway_skills))
        .route(
            "/api/gateway/skills/install",
            post(gateway::handle_install_gateway_skills),
        )
        .route(
            "/api/gateway/skills/{id}",
            get(gateway::handle_get_gateway_skill),
        )
        .route(
            "/api/gateway/clients",
            get(gateway::handle_list_gateway_clients).post(gateway::handle_create_gateway_client),
        )
        .route(
            "/api/gateway/clients/{id}",
            axum::routing::patch(gateway::handle_update_gateway_client)
                .delete(gateway::handle_delete_gateway_client),
        )
        .route(
            "/api/gateway/clients/{id}/rotate",
            post(gateway::handle_rotate_gateway_client_token),
        )
        .route(
            "/api/oauth/authorize/approve",
            post(ecosystem::handle_oauth_approve),
        )
        .route(
            "/api/ecosystem/federation/discover",
            get(ecosystem::handle_federation_discover),
        )
        .route(
            "/api/ecosystem/federation/mount",
            post(ecosystem::handle_federation_mount),
        )
        .route(
            "/api/ecosystem/federation/unmount",
            post(ecosystem::handle_federation_unmount),
        )
        .route(
            "/api/ecosystem/federation/call",
            post(ecosystem::handle_federation_call),
        )
        .route(
            "/api/ecosystem/ui-apps",
            get(ecosystem::handle_list_ui_apps),
        )
        .route(
            "/api/ecosystem/ui-apps/read",
            get(ecosystem::handle_read_ui_app),
        )
        .route(
            "/api/ecosystem/memloom/status",
            get(ecosystem::handle_memloom_status),
        )
        .route(
            "/api/ecosystem/memloom/recall",
            get(ecosystem::handle_memloom_recall),
        )
        .route(
            "/api/ecosystem/memloom/remember",
            post(ecosystem::handle_memloom_remember),
        )
        .route(
            "/api/ecosystem/compat/esm/inspect",
            post(ecosystem::handle_compat_inspect_esm),
        )
        .route(
            "/api/ecosystem/compat/dsh-agent-pack",
            get(ecosystem::handle_compat_probe_dsh),
        )
        .route(
            "/api/ecosystem/compat/manifests",
            get(ecosystem::handle_compat_list_manifests)
                .post(ecosystem::handle_compat_load_manifest),
        )
        .route("/api/files/tree", get(files::handle_files_tree))
        .route("/api/files/preview", get(files::handle_files_preview))
        .route(
            "/api/workflows/templates",
            get(workflows::handle_list_workflow_templates),
        )
        .route(
            "/api/workflows/launch",
            post(workflows::handle_launch_workflow),
        )
        .route(
            "/api/workflows/runs",
            get(workflows::handle_list_workflow_runs),
        )
        .route(
            "/api/workflows/runs/{run_id}",
            get(workflows::handle_get_workflow_run),
        )
        .route(
            "/api/workflows/runs/{run_id}/verify-gates",
            post(workflows::handle_verify_workflow_run_gates),
        )
        .route(
            "/api/workflows/runs/{run_id}/advance",
            post(workflows::handle_advance_workflow_run),
        )
        .route(
            "/api/workflows/scale/status",
            get(workflows::handle_scale_status),
        )
        .route(
            "/api/workflows/scale/gates",
            get(workflows::handle_scale_gates),
        )
        .route(
            "/api/workflows/scale/preflight",
            post(workflows::handle_scale_preflight),
        )
        .route(
            "/api/workflows/evidence",
            get(workflows::handle_list_workflow_evidence)
                .post(workflows::handle_record_workflow_evidence),
        )
        .route(
            "/api/plugins/audit",
            get(capabilities::handle_plugin_audit_log),
        )
        .route("/api/workbench/status", get(workbench::handle_workbench_status))
        .route(
            "/api/workbench/activate",
            post(workbench::handle_workbench_activate),
        )
        .route("/api/workbench/tree", get(workbench::handle_workbench_tree))
        .route("/api/workbench/diff", get(workbench::handle_workbench_diff))
        .route(
            "/api/workbench/worktrees",
            get(workbench::handle_workbench_worktrees)
                .post(workbench::handle_workbench_create_worktree)
                .delete(workbench::handle_workbench_delete_worktree),
        )
        .route(
            "/api/workbench/checkpoints",
            get(workbench::handle_workbench_checkpoints)
                .post(workbench::handle_workbench_create_checkpoint),
        )
        .route(
            "/api/workbench/checkpoints/restore",
            post(workbench::handle_workbench_restore_checkpoint),
        )
        .route("/api/workbench/launch", post(workbench::handle_workbench_launch))
        .route(
            "/api/workbench/interrupt",
            post(workbench::handle_workbench_interrupt),
        )
        .route("/api/workbench/pty", post(workbench::handle_workbench_spawn_pty))
        .route(
            "/api/workbench/pty/{id}/input",
            post(workbench::handle_workbench_pty_input),
        )
        .route(
            "/api/workbench/pty/{id}/resize",
            post(workbench::handle_workbench_pty_resize),
        )
        .route(
            "/api/workbench/pty/{id}",
            delete(workbench::handle_workbench_pty_kill),
        )
        .route(
            "/api/workbench/pty/{id}/ws",
            get(workbench::handle_workbench_pty_ws),
        )
        .route("/api/events", get(system::handle_sse))
}

pub fn public_im_router() -> Router<AppState> {
    Router::new()
        .route(
            "/webhook/wecom",
            get(im::handle_wecom_verify).post(im::handle_wecom_inbound),
        )
        .route(
            "/api/im/webhook/wecom",
            get(im::handle_wecom_verify).post(im::handle_wecom_inbound),
        )
        .route(
            "/webhook/wechat-kf",
            get(im::handle_wecom_verify).post(im::handle_wechat_kf_inbound),
        )
        .route(
            "/api/im/webhook/wechat-kf",
            get(im::handle_wecom_verify).post(im::handle_wechat_kf_inbound),
        )
        .route("/webhook/feishu", post(im::handle_feishu_inbound))
        .route("/api/im/webhook/feishu", post(im::handle_feishu_inbound))
        .route("/webhook/dingtalk", post(im::handle_dingtalk_inbound))
        .route("/api/im/webhook/dingtalk", post(im::handle_dingtalk_inbound))
        .route("/api/im/onebot/ws", get(im::handle_im_onebot_reverse_ws))
}

/// Public OAuth 2.1 Discovery, Dynamic Client Registration, Authorization & Token Exchange endpoints.
pub fn public_oauth_router() -> Router<AppState> {
    Router::new()
        .route(
            "/.well-known/oauth-protected-resource",
            get(ecosystem::handle_oauth_protected_resource),
        )
        .route(
            "/.well-known/oauth-authorization-server",
            get(ecosystem::handle_oauth_authorization_server),
        )
        .route("/oauth/register", post(ecosystem::handle_oauth_register))
        .route("/oauth/authorize", get(ecosystem::handle_oauth_authorize))
        .route("/oauth/token", post(ecosystem::handle_oauth_token))
}
