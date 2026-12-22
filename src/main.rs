// Hide the console window in release builds. Without this, double-clicking the
// exe from Explorer pops up an empty black console alongside the GUI. Debug
// builds keep the console so println!/eprintln! output is still visible.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cli;
mod config;
mod core;
mod error_log;
mod monitor;
mod session_ledger;
mod smoke_test;
mod ui;

use app::GameAcceleratorApp;

fn main() {
    let arguments = match cli::Arguments::parse(std::env::args_os().skip(1)) {
        Ok(arguments) => arguments,
        Err(error) => {
            eprintln!("{}", error);
            error_log::log_error("argument-parse", &error);
            std::process::exit(2);
        }
    };
    if arguments.help {
        println!("Game Accelerator {}\n--config-dir <directory>\n--diagnose <report.toml> (read-only)\n--smoke-test <directory> (read-only GUI captures)", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some(directory) = arguments.config_dir {
        if let Err(error) = config::settings::set_config_directory(directory) {
            eprintln!("{}", error);
            error_log::log_error("config-dir", &error);
            std::process::exit(2);
        }
    }
    if let Some(report) = arguments.diagnose {
        if let Err(error) = cli::write_diagnostics(&report) {
            eprintln!("{}", error);
            error_log::log_error("diagnostics", &error);
            std::process::exit(1);
        }
        return;
    }
    let window_size = arguments.window_size.unwrap_or([1280, 800]);
    let smoke_directory = arguments.smoke_test;
    let smoke_mode = smoke_directory.is_some();
    let window_state_path = smoke_directory.as_ref().map_or_else(
        || config::AppConfig::config_path().with_file_name("window.ron"),
        |directory| directory.join("window.ron"),
    );
    let icon = image::load_from_memory(include_bytes!("../assets/app-icon.png"))
        .expect("Bundled app icon must be a valid PNG")
        .into_rgba8();
    let icon = egui::IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([window_size[0] as f32, window_size[1] as f32])
            .with_min_inner_size([880.0, 560.0])
            .with_icon(icon),
        persistence_path: Some(window_state_path),
        persist_window: smoke_directory.is_none(),
        ..Default::default()
    };

    eframe::run_native(
        "Game Accelerator",
        options,
        Box::new(move |cc| {
            setup_chinese_fonts(&cc.egui_ctx);
            Ok(Box::new(GameAcceleratorApp::new(cc, smoke_directory)))
        }),
    )
    .unwrap_or_else(|e| {
        let message = format!("Fatal: failed to launch GUI: {}", e);
        eprintln!("{}", message);
        error_log::log_error(
            if smoke_mode {
                "smoke-test"
            } else {
                "gui-launch"
            },
            &message,
        );
        std::process::exit(1);
    });
}

fn setup_chinese_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // Bundle HarmonyOS Sans SC for consistent, modern Chinese and Latin UI
    // typography across machines. Keep Microsoft YaHei as a system fallback
    // for rare glyphs missing from the bundled font.
    fonts.font_data.insert(
        "harmonyos_sans".to_owned(),
        egui::FontData::from_static(include_bytes!(
            "../assets/fonts/HarmonyOS_Sans_SC_Regular.ttf"
        )),
    );

    let windows_dir = std::env::var_os("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Windows"));
    let mut fallback_loaded = false;
    for path in [
        windows_dir.join("Fonts").join("msyh.ttc"),
        std::path::PathBuf::from(r"C:\Windows\Fonts\msyh.ttc"),
    ] {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert(
                "chinese_fallback".to_owned(),
                egui::FontData::from_owned(data),
            );
            fallback_loaded = true;
            break;
        }
    }

    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        family.insert(0, "harmonyos_sans".to_owned());
        if fallback_loaded {
            family.insert(1, "chinese_fallback".to_owned());
        }
    }
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        family.push("harmonyos_sans".to_owned());
        if fallback_loaded {
            family.push("chinese_fallback".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}
