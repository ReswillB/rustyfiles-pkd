#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let exe = std::env::current_exe().expect("executable path");
    if exe.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("RustyFiles-Prueba")) {
        // Before starting any threads, isolate the preview even when launched by double click.
        unsafe {
            std::env::set_var("RUSTYFILES_CONFIG_DIR", exe.with_file_name("perfil"));
            std::env::set_var("RUSTYFILES_MULTI_INSTANCE", "1");
        }
    }
    rf_app::main();
}
