use clap::Parser;

use tecton::cli::{Cli, run};

fn main() {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("tecton: {err:#}");
            std::process::exit(2);
        }
    }
}
