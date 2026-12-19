#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    notion_linux_lib::webkit_opt::apply_process_memory_env();
    notion_linux_lib::gpu::apply_linux_gpu_compat();
    notion_linux_lib::run();
}
