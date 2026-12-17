use anyhow::Result;
use clap::Parser;
use std::{fs::File, io::Write, path::PathBuf};
use tracing::info;
use zisk_sdk::VerboseMode;

use host::benchmark::BenchmarkRunner;
#[cfg(feature = "ziskethone")]
use host::cli::Chain;
use host::cli::{Cli, GuestProgramCommand};
use host::elfs::{ELF_ETHREX, ELF_RETH};
#[cfg(feature = "ziskethone")]
use host::elfs::{ELF_ZISKETHONE, ELF_ZISKETHONE_SEPOLIA};
use input::Client;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    if let GuestProgramCommand::ListClients = cli.guest_program {
        print!("{}", input::list_clients());
        return Ok(());
    }
    init_tracing(cli.verbose);

    // Write metadata to a separate file
    if cli.output_folder.is_some() {
        write_metadata(&cli)?;
    }

    info!("ZisK Host");
    if let Some(proving_key) = &cli.proving_key {
        info!(" Proving Key: {}", proving_key.display());
    }
    info!(" Action: {:?}", cli.action);
    info!(" Guest Program: {}", cli.guest_program.display_name());

    match &cli.guest_program {
        GuestProgramCommand::StatelessValidator {
            input_folder,
            hints,
            gen_hints,
            hints_out,
            client,
            chain,
            include,
            exclude,
        } => {
            info!(" Client: {:?}", client);
            info!(" Chain: {:?}", chain);

            // To add a client, see docs/adding-a-client.md.
            let elf = match client {
                Client::Reth => ELF_RETH,
                Client::Ethrex => ELF_ETHREX,
                #[cfg(feature = "ziskethone")]
                Client::ZiskEthOne => match chain {
                    Chain::Mainnet => ELF_ZISKETHONE,
                    Chain::Sepolia => ELF_ZISKETHONE_SEPOLIA,
                },
                Client::Prebuilt(guest) => guest.elf.clone(),
            };

            // The client's shared input folder unless one is given.
            let input_folder = input_folder.clone().or_else(|| {
                hints.is_none().then(|| {
                    PathBuf::from("inputs").join(input::create_client(*client).input_format())
                })
            });

            info!(" ELF Name: {}", elf.name());
            if let Some(input_folder) = &input_folder {
                info!(" Input Folder: {}", input_folder.display());
            }
            if let Some(hints) = hints {
                info!(" Hints: {}", hints.display());
            }
            if *gen_hints {
                info!(" Generating hints before running");
            }
            if let Some(include) = include {
                info!(" Include Patterns: {:?}", include);
            }
            if let Some(exclude) = exclude {
                info!(" Exclude Patterns: {:?}", exclude);
            }

            let runner = BenchmarkRunner::new(
                elf,
                cli.action.clone(),
                cli.output_folder.clone(),
                cli.force_rerun,
                cli.proving_key.clone(),
                cli.emulator,
                cli.unlock_mapped_memory,
                cli.gpu,
                hints.clone(),
                *gen_hints,
                hints_out.clone(),
                *client,
                cli.with_cost,
            )?;
            runner
                .run(
                    input_folder.as_deref(),
                    include.as_deref(),
                    exclude.as_deref(),
                )
                .await?;
        }
        GuestProgramCommand::ListClients => unreachable!("handled before logging starts"),
    }

    Ok(())
}

fn init_tracing(verbose: u8) {
    let mode = match verbose {
        0 => VerboseMode::Info,
        1 => VerboseMode::Debug,
        _ => VerboseMode::Trace,
    };
    zisk_sdk::setup_logger(mode);
}

fn write_metadata(cli: &Cli) -> Result<()> {
    let output_folder = cli.output_folder.as_ref().unwrap();
    let log_path = output_folder.join("metadata.log");

    // Create parent directory if needed
    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut file = File::create(&log_path)?;

    writeln!(file, "ZisK Host")?;
    writeln!(file, "=========================")?;
    writeln!(file, "Action: {:?}", cli.action)?;
    writeln!(file, "Guest Program: {}", cli.guest_program.display_name())?;

    // Add per-guest metadata
    match &cli.guest_program {
        GuestProgramCommand::StatelessValidator {
            input_folder,
            hints,
            gen_hints,
            hints_out,
            client,
            chain,
            include,
            exclude,
        } => {
            writeln!(file, "Client: {:?}", client)?;
            writeln!(file, "Chain: {:?}", chain)?;
            if let Some(input_folder) = input_folder {
                writeln!(file, "Input Folder: {}", input_folder.display())?;
            }
            if let Some(hints) = hints {
                writeln!(file, "Hints: {}", hints.display())?;
            }
            if *gen_hints {
                writeln!(file, "Generate Hints: true")?;
            }
            if let Some(hints_out) = hints_out {
                writeln!(file, "Hints Out: {}", hints_out.display())?;
            }
            if let Some(include) = include {
                writeln!(file, "Include Patterns: {:?}", include)?;
            }
            if let Some(exclude) = exclude {
                writeln!(file, "Exclude Patterns: {:?}", exclude)?;
            }
        }
        GuestProgramCommand::ListClients => {}
    }

    Ok(())
}
