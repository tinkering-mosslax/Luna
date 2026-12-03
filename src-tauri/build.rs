/// Every command Luna's own pages can call. Listing them gates each one by permission:
/// Luna's windows get them all (capabilities/default.json); a website shown in a widget
/// gets only the two it uses to report what it's playing (capabilities/widgets.json).
const COMMANDS: &[&str] = &[
    "bubble_region",
    "list_commands",
    "open_link",
    "back_to_menu",
    "show_luna_menu",
    "tuck_away",
    "get_projects",
    "get_worktrees",
    "get_agents",
    "list_conversations",
    "search_conversations",
    "select",
    "show_chat",
    "close_chat",
    "get_snapshot",
    "send_message",
    "stop_agent",
    "answer_permission",
    "answer_question",
    "take_dropped",
    "mark_read",
    "get_settings",
    "save_settings",
    "bring_cat_back",
    "quit_app",
    "widget_info",
    "widget_act",
    "widget_page",
    "widget_back",
    "widget_state",
    "widget_icon",
    "widget_launch",
    "list_kinds",
    "bubble_looks",
    "widget_read",
    "widget_write",
    "widget_stamp",
    "widget_hop",
    "pick_folder",
    "delete_conversation",
    "agent_status",
    "agent_setup",
    "widget_sign_out",
    "update_info",
];

fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)))
        .expect("failed to run the Tauri build");
}
