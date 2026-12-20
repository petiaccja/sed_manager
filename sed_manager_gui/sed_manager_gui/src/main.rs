#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use clap::Parser;
use sed_async::{LocalRuntimeExt as _, LocalTokioRuntime, TokioRuntime};
use sed_manager::Host;
use sed_manager_gui::app::App;
use sed_manager_gui::application::create_application;
use sed_manager_gui::application::device_list_commands::scan_devices;
use sed_manager_gui::command_::Command;
use sed_manager_gui::telemetry::{init_telemetry, parse_log_filter};
use sed_manager_gui::toast::ToastQueue;
use sed_manager_gui_slint::{self as ui};
use slint::ComponentHandle as _;
use tracing::Span;

#[derive(Debug, clap::Parser)]
struct Args {
    #[arg(
        long,
        help = "The path to where the OpenTelemetry traces are written in JSONL. If not given, a file is chosen in the temporary folder."
    )]
    log_file: Option<PathBuf>,
    #[arg(
        long,
        value_parser = parse_log_filter,
        help = "Filter expression for log verbosity. Either a level (e.g. `debug`) or a comma-separated list of `target=level` directives (e.g. `sed_tper=trace,info`). Overrides `RUST_LOG`."
    )]
    log_level: Option<String>,
}

fn main() -> Result<(), Box<dyn core::error::Error>> {
    // Run the new application.
    if true {
        let args = Args::parse();

        // Declared first so that it's dropped last, after the spans of the runtime's tasks have closed.
        let _otlp_flush_guard = init_telemetry(args.log_file, args.log_level.as_deref());

        // Create resources.
        let host = Host::new();
        let main_window = ui::MainWindow::new()?;
        main_window.show()?;

        // Initialize application.
        let (command_loop, update_loop, command_tx) = create_application(host, main_window);
        let _: Result<_, _> =
            command_tx.try_send((Span::none(), Command::device_list(async |ctx| scan_devices(ctx, true).await)));

        // Start command execution loop.
        let command_thread = std::thread::Builder::new().name("command_loop".to_owned()).spawn(move || {
            let runtime = match LocalTokioRuntime::new() {
                Ok(runtime) => runtime,
                Err(err) => {
                    // Commands wouldn't be processed. Quit the event loop immediately.
                    let _ = slint::invoke_from_event_loop(|| {
                        let _ = slint::quit_event_loop();
                    });
                    return Err(err);
                }
            };
            let runtime = Rc::new(runtime);
            runtime.block_on_local(command_loop.run(runtime.clone()));
            Ok(())
        })?;

        // The updates are applied on the UI thread.
        slint::spawn_local(update_loop.run())?;
        slint::run_event_loop()?;

        // Shutdown.
        command_tx.try_send((Span::none(), Command::Close))?;
        match command_thread.join() {
            Ok(result) => Ok(result?),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }
    // Run the old application.
    else {
        let args = Args::parse();
        // Declared first so that it's dropped last, after the spans of the runtime's tasks have closed.
        let _otlp_flush_guard = init_telemetry(args.log_file, args.log_level.as_deref());
        let runtime = TokioRuntime::multi_threaded(Some(1))?;
        let host = Arc::new(Host::new());
        let main_window = ui::MainWindow::new()?;
        let toast_queue = ToastQueue::new(main_window.clone_strong());
        let _main_app = App::new(main_window.clone_strong(), toast_queue.clone(), host, runtime);
        main_window.show()?;
        slint::run_event_loop_until_quit()?;
        main_window.hide()?;
        Ok(())
    }
}
