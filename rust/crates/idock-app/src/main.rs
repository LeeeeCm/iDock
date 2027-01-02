#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use idock_ui::runtime::{RunOptions, run_app};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--glass-compat"] {
        return if idock_ui::serve_compat_capture().is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    // A legacy binary treats this as a non-replacing probe and cannot report 42.
    if args == ["--probe", "--check-volatile-preferences"] {
        return ExitCode::from(42);
    }

    // Early fast-paths: ZERO graphics DLLs loaded (thanks to /DELAYLOAD)!
    if args.first().map(|s| s.as_str()) == Some("--restore-window") {
        let code = idock_win32::restore::restore_once(&args);
        return ExitCode::from(code as u8);
    }
    if args.len() == 2 && args[0] == "--taskbar-guard" {
        let code = idock_win32::guard::run_guard(&args[1]);
        return ExitCode::from(code as u8);
    }

    let sample = if args.len() == 1 && args[0].starts_with("--sample=") {
        Some(args[0].clone())
    } else {
        None
    };
    let probe = args.iter().any(|a| a == "--probe");
    let preview = args.iter().any(|a| a == "--preview");
    let timing = args.iter().any(|a| a == "--timing");
    let reduce_motion = args.iter().any(|a| a == "--reduce-motion");
    let low_memory = args.iter().any(|a| a == "--low-memory");
    let all_monitors = args.iter().any(|a| a == "--all-monitors");

    let opts = RunOptions {
        preview,
        probe,
        sample,
        replace: !preview && !probe,
        timing,
        reduce_motion,
        low_memory,
        all_monitors,
    };

    ExitCode::from(run_app(opts) as u8)
}
