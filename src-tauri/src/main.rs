#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    notion_linux_lib::gpu::apply_linux_gpu_compat();
    notion_linux_lib::storage::apply_cli_local_storage_reset();
    notion_linux_lib::run();
}
