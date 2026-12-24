use std::process::ExitCode;

fn main() -> ExitCode {
    match harness_mcp::serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("harness-mcp: {e}");
            ExitCode::from(1)
        }
    }
}
