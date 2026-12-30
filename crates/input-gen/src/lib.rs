use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use std::path::{Path, PathBuf};
use zisk_sdk::ZiskStdin;

mod client;
mod common;
mod processor;
mod provider;

pub use client::{create_client, Client, InputGenClient};
pub use input::list_clients;
use provider::{eest::EestProvider, rpc::RpcProvider, InputProvider};

#[derive(Args, Debug, Clone)]
pub struct InputGenArgs {
    /// Execution client to generate inputs for
    #[arg(short, long, value_enum, default_value = "reth")]
    client: Client,

    /// Provider of inputs
    #[command(subcommand)]
    provider: ProviderCommand,

    /// Output folder for the generated ZisK input files (default: <format>-inputs, e.g. stateless-inputs)
    #[arg(short, long)]
    output: Option<PathBuf>,
}

#[derive(Subcommand, Clone, Debug)]
enum ProviderCommand {
    /// Generate from EEST fixtures
    Eest(#[command(flatten)] EestProvider),
    /// Generate from RPC endpoint
    Rpc(#[command(flatten)] RpcProvider),
}

pub async fn run(args: InputGenArgs) -> Result<()> {
    let client = create_client(args.client);

    let output = args
        .output
        .unwrap_or_else(|| PathBuf::from(format!("{}-inputs", client.input_format())));

    std::fs::create_dir_all(&output)
        .with_context(|| format!("Failed to create output folder: {}", output.display()))?;

    match args.provider {
        ProviderCommand::Eest(eest_provider) => {
            eest_provider
                .generate_inputs(client.as_ref(), &output)
                .await?;
        }
        ProviderCommand::Rpc(rpc_provider) => {
            rpc_provider
                .generate_inputs(client.as_ref(), &output)
                .await?;
        }
    }

    Ok(())
}

/// Write `input` (an input file) as `client`'s guest reads it: what the host
/// runs the guest on (see `ExecutionClient::guest_stdin`). For tools that run
/// a guest on a file directly, like `ziskemu -i`.
pub fn write_guest_input(client: Client, input: &Path, output: &Path) -> Result<()> {
    let stdin =
        ZiskStdin::from_file(input).with_context(|| format!("reading {}", input.display()))?;
    create_client(client)
        .guest_stdin(stdin)?
        .save(output)
        .with_context(|| format!("writing {}", output.display()))
}
