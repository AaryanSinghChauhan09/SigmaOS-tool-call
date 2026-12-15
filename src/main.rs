//! tool-call — registry CLI: list/call/stats.
use std::env;
use std::process::ExitCode;

fn usage() -> ! {
    eprintln!("usage:");
    eprintln!("  tool-call list");
    eprintln!("  tool-call call <name> [args...]");
    eprintln!("  tool-call stats");
    std::process::exit(2);
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let reg = tool_call::ToolRegistry::with_builtins();
    // In-process registry only lives for one invocation; stats reflect
    // calls made during this run plus builtin counters.
    match args.first().map(String::as_str) {
        Some("list") => {
            for (name, desc, params) in reg.list() {
                println!("{name}\t{desc}\tparams: {params}");
            }
        }
        Some("call") => {
            let name = args.get(1).map(String::as_str).unwrap_or("");
            let payload = args[2..].join(" ");
            match reg.call(name, &payload) {
                Ok(out) => print!("{out}"),
                Err(e) => {
                    eprintln!("tool-call: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        Some("stats") => {
            // Run a probe call so counters are nonzero, then report.
            let _ = reg.call("time", "");
            println!(
                "tools={} calls={} errors={}",
                reg.names().len(),
                reg.call_count(),
                reg.error_count()
            );
        }
        _ => usage(),
    }
    ExitCode::SUCCESS
}
