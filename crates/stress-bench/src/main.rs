use std::fs;
use std::process::ExitCode;

use stress_bench::{USAGE, parse_args, render_markdown_report, run_cli};

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(err) => {
            eprintln!("error: {err}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    if args.help {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    let report = run_cli(&args).await;
    let json = match serde_json::to_string_pretty(&report) {
        Ok(j) => j,
        Err(err) => {
            eprintln!("error: failed to serialize benchmark report: {err}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(parent) = args.out.parent()
        && !parent.as_os_str().is_empty()
        && let Err(err) = fs::create_dir_all(parent)
    {
        eprintln!(
            "error: failed to create output directory '{}': {err}",
            parent.display()
        );
        return ExitCode::FAILURE;
    }

    if let Err(err) = fs::write(&args.out, format!("{json}\n")) {
        eprintln!(
            "error: failed to write benchmark JSON to '{}': {err}",
            args.out.display()
        );
        return ExitCode::FAILURE;
    }

    if let Some(md_path) = &args.markdown_out {
        if let Some(parent) = md_path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(err) = fs::create_dir_all(parent)
        {
            eprintln!(
                "error: failed to create markdown output directory '{}': {err}",
                parent.display()
            );
            return ExitCode::FAILURE;
        }
        let md = render_markdown_report(&report);
        if let Err(err) = fs::write(md_path, md) {
            eprintln!(
                "error: failed to write benchmark Markdown to '{}': {err}",
                md_path.display()
            );
            return ExitCode::FAILURE;
        }
    }

    ExitCode::SUCCESS
}
