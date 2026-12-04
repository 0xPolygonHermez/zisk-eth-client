//! Write an input file as a client's guest reads it, for tools that run the
//! guest on a file directly (e.g. `ziskemu -i`). The host converts on the fly.
//! For most clients that is the file itself.
//!
//! Usage: guest-input -c <client> <input.bin> <out.bin>

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;

use input_gen::{write_guest_input, Client};

#[derive(Parser, Debug)]
#[command(version, about = "Write an input file as a client's guest reads it", long_about = None)]
struct Cli {
    /// Execution client whose guest reads the output
    #[arg(short, long, value_enum)]
    client: Client,
    /// Input file, in the client's input format
    input: PathBuf,
    /// File to write
    output: PathBuf,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    write_guest_input(cli.client, &cli.input, &cli.output)
}
