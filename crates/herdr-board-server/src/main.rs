use std::process::ExitCode;

fn main() -> ExitCode {
    match herdr_board_server::run(std::env::args().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("herdr-board-server: {error}");
            ExitCode::FAILURE
        }
    }
}
