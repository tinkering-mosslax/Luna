/// Every command Luna's own pages can call. Listing them gates each one by permission:
/// Luna's windows get them all (capabilities/default.json); a website shown in a widget
/// gets only the two it uses to report what it's playing (capabilities/widgets.json).
const COMMANDS: &[&str] = &[
    "bubble_region",
    "list_commands",
    "back_to_menu",
    "show_luna_menu",
    "tuck_away",
    "screen_info",
    "walk_to",
    "walk_stop",
    "cat_dropped",
    "toggle_chat",
    "open_chat",
    "get_projects",
    "get_worktrees",
    "get_agents",
    "list_conversations",
    "select",
    "get_snapshot",
    "send_message",
    "stop_agent",
    "answer_permission",
    "mark_read",
    "get_settings",
    "save_settings",
    "bring_cat_back",
    "cat_moment",
    "open_in_orca",
    "quit_app",
    "widget_info",
    "widget_act",
    "widget_page",
    "widget_back",
    "widget_state",
    "widget_icon",
    "widget_folder",
    "widget_open_item",
    "widget_launch",
    "pick_folder",
    "delete_conversation",
    "agent_status",
    "agent_setup",
    "widget_sign_out",
];

fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)))
        .expect("failed to run the Tauri build");
}
