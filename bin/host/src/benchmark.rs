use anyhow::{Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};
use tracing::{debug, error, info, warn};

use input::{Client, ExecutionClient, InputStats, create_client, generate_hints_to_file};
use zisk_sdk::{GuestProgram, ZiskStdin};

use crate::{
    cli::Action,
    zisk::{ZiskClient, ZiskExecutionMetrics},
};

pub struct BenchmarkRunner {
    action: Action,
    output_folder: Option<PathBuf>,
    force_rerun: bool,
    hints: Option<PathBuf>,
    gen_hints: bool,
    hints_out: Option<PathBuf>,
    native_client: Box<dyn ExecutionClient>,
    zisk_client: ZiskClient,
}

#[derive(Debug, serde::Serialize)]
struct BenchmarkResult {
    test_name: String,
    time: f64,
    metrics: ZiskExecutionMetrics,
}

impl BenchmarkRunner {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        elf: GuestProgram,
        action: Action,
        output_folder: Option<PathBuf>,
        force_rerun: bool,
        proving_key: Option<PathBuf>,
        emulator: bool,
        unlock_mapped_memory: bool,
        gpu: bool,
        hints: Option<PathBuf>,
        gen_hints: bool,
        hints_out: Option<PathBuf>,
        client: Client,
        with_cost: bool,
    ) -> Result<Self> {
        let use_hints = hints.is_some() || gen_hints;
        let zisk_client = match &action {
            // Proving cost is priced from the AIR setups, so it only exists on the
            // full client.
            Action::Execute if with_cost => ZiskClient::for_execution_with_cost(
                elf,
                proving_key,
                emulator,
                unlock_mapped_memory,
                gpu,
                use_hints,
            )?,
            Action::Execute => {
                ZiskClient::for_execution(elf, emulator, unlock_mapped_memory, use_hints)?
            }
            Action::VerifyConstraints => ZiskClient::for_proving(
                elf,
                proving_key,
                emulator,
                unlock_mapped_memory,
                gpu,
                true,
                use_hints,
            )?,
            Action::Prove => ZiskClient::for_proving(
                elf,
                proving_key,
                emulator,
                unlock_mapped_memory,
                gpu,
                false,
                use_hints,
            )?,
        };

        // The native client (reth/ethrex) generates hints in --gen-hints mode, and
        // decodes block stats off the input in every mode.
        let native_client = create_client(client);

        // Default the hints output dir to <client>-hints, mirroring hints-gen.
        let hints_out = gen_hints.then(|| {
            hints_out.unwrap_or_else(|| PathBuf::from(format!("{}-hints", native_client.name())))
        });

        Ok(Self {
            action,
            output_folder,
            force_rerun,
            hints,
            gen_hints,
            hints_out,
            native_client,
            zisk_client,
        })
    }

    pub async fn run(
        &self,
        input_folder: Option<&Path>,
        include: Option<&[String]>,
        exclude: Option<&[String]>,
    ) -> Result<()> {
        #[cfg(not(zisk_hints))]
        if self.gen_hints {
            anyhow::bail!("--gen-hints requires building with RUSTFLAGS=\"--cfg zisk_hints\"");
        }

        if (self.hints.is_some() || self.gen_hints) && matches!(self.action, Action::Prove) {
            anyhow::bail!(
                "hints are only supported with the execute and verify-constraints actions"
            );
        }

        let mut files = if let Some(hints_root) = &self.hints {
            info!("Running with hints from {}", hints_root.display());
            collect_files(hints_root)?
        } else {
            let input_folder =
                input_folder.ok_or_else(|| anyhow::anyhow!("No input folder provided"))?;
            if self.gen_hints {
                let out = self
                    .hints_out
                    .as_ref()
                    .expect("hints_out is set whenever gen_hints is set");
                std::fs::create_dir_all(out).with_context(|| {
                    format!("Failed to create hints output dir: {}", out.display())
                })?;
                info!(
                    "Generating hints from {} into {}",
                    input_folder.display(),
                    out.display()
                );
            }
            collect_files(input_folder)?
        };

        if let Some(patterns) = include {
            info!("Include patterns: {:?}", patterns);
            files.retain(|file| {
                let name = file.to_string_lossy();
                patterns.iter().any(|p| name.contains(p))
            });
        }

        if let Some(patterns) = exclude {
            info!("Exclude patterns: {:?}", patterns);
            files.retain(|file| {
                let name = file.to_string_lossy();
                !patterns.iter().any(|p| name.contains(p))
            });
        }

        let total = files.len();
        info!("Found {} files to run", total);

        self.zisk_client.setup().await?;

        let mut passed = 0;
        let mut failed = 0;
        let mut skipped = 0;
        for (index, file) in files.iter().enumerate() {
            match self.run_single(file, index + 1, total).await {
                Ok(true) => passed += 1,
                Ok(false) => skipped += 1,
                Err(e) => {
                    error!("Failed to run benchmark for {}: {}", file.display(), e);
                    failed += 1;
                }
            }
        }

        info!("");
        info!(
            "Summary: {} passed, {} failed, {} skipped",
            passed, failed, skipped
        );

        // Propagate failures as a non-zero exit.
        if failed > 0 {
            anyhow::bail!("{failed} of {total} input(s) failed");
        }

        Ok(())
    }

    /// Resolve the `(input, hints)` sources for a work item, generating hints
    /// first in `--gen-hints` mode:
    /// - hints mode: the work file IS the hints (input carried by the hints).
    /// - gen-hints mode: the work file is an input; generate its hints natively,
    ///   then run with those (empty stdin).
    /// - otherwise: the work file is an input, run normally.
    fn prepare_sources(&self, work_file: &Path) -> Result<(Option<PathBuf>, Option<PathBuf>)> {
        if self.hints.is_some() {
            Ok((None, Some(work_file.to_path_buf())))
        } else if self.gen_hints {
            let client = self.native_client.as_ref();
            let out = self
                .hints_out
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("hints output dir not set"))?;
            let stem = work_file
                .file_stem()
                .with_context(|| format!("Input has no file stem: {}", work_file.display()))?;
            // Not `with_extension`: input names may contain dots (EEST test ids).
            let hints_path = out.join(format!("{}.hints", stem.to_string_lossy()));

            let stdin = ZiskStdin::from_file(work_file).context("Failed to load input file")?;
            generate_hints_to_file(&stdin, hints_path.clone(), client)?;

            Ok((None, Some(hints_path)))
        } else {
            Ok((Some(work_file.to_path_buf()), None))
        }
    }

    /// The stdin the guest runs on for `input_file`: the file as this
    /// client's guest reads it (see `ExecutionClient::guest_stdin`).
    fn guest_stdin(&self, input_file: Option<&Path>) -> Result<Option<ZiskStdin>> {
        input_file
            .map(|file| {
                let stdin = ZiskStdin::from_file(file).context("Failed to load input file")?;
                self.native_client.guest_stdin(stdin)
            })
            .transpose()
    }

    /// Block stats for the report, decoded from the input file itself.
    ///
    /// `None` in `--hints` mode (the work file is a hints stream, not an input)
    /// and for clients that cannot decode their own input format. A decode
    /// failure is warned about rather than propagated: the execution metrics
    /// alongside it are still valid.
    fn input_stats(&self, work_file: &Path) -> Option<InputStats> {
        if self.hints.is_some() {
            return None;
        }

        let stats = ZiskStdin::from_file(work_file)
            .context("Failed to load input file")
            .and_then(|stdin| self.native_client.input_stats(&stdin));

        match stats {
            Ok(stats) => stats,
            Err(e) => {
                warn!(
                    "Could not read block stats from {}: {e:#}",
                    work_file.display()
                );
                None
            }
        }
    }

    /// Check the guest's public output against what a correct run of this
    /// input must produce. The expected bytes come from a `.output` sidecar
    /// next to the input (written by input-gen for EEST fixtures, and adapted
    /// by the client when its output differs from the spec's) or, failing
    /// that, from the client, which derives them from the input itself. A
    /// mismatch is a failed run: the guest reports an invalid block through
    /// its output, not by aborting.
    fn check_output(
        &self,
        input_file: Option<&Path>,
        metrics: &ZiskExecutionMetrics,
    ) -> Result<()> {
        let Some(input_file) = input_file else {
            return Ok(());
        };
        let Some(publics) = metrics.publics.as_ref() else {
            return Ok(());
        };
        let sidecar = input_file.with_extension("output");
        let stdin = ZiskStdin::from_file(input_file).context("Failed to load input file")?;
        let expected = if sidecar.is_file() {
            let reference =
                fs::read(&sidecar).with_context(|| format!("reading {}", sidecar.display()))?;
            self.native_client
                .expected_output_from_reference(&stdin, reference)?
        } else {
            match self.native_client.expected_output(&stdin)? {
                Some(expected) => expected,
                None => {
                    debug!("no expected output known for {}", input_file.display());
                    return Ok(());
                }
            }
        };
        let mut actual = vec![0u8; expected.len()];
        publics.head();
        publics.read_slice(&mut actual);
        if actual != expected {
            anyhow::bail!(
                "guest output does not match the expected one for {}\n  expected: 0x{}\n  actual:   0x{}",
                input_file.display(),
                hex(&expected),
                hex(&actual),
            );
        }
        debug!("guest output verified for {}", input_file.display());
        Ok(())
    }

    async fn run_single(&self, work_file: &Path, current: usize, total: usize) -> Result<bool> {
        let test_name = work_file
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown");

        match &self.action {
            Action::Execute => {
                if let Some(ref output_folder) = self.output_folder {
                    let filename = work_file.file_name().unwrap_or_default();
                    let output_file =
                        output_folder.join(format!("{}.json", filename.to_string_lossy()));

                    if output_file.exists() && !self.force_rerun {
                        info!("[{}/{}] Skipping {}", current, total, test_name);
                        return Ok(false);
                    }
                }

                info!("[{}/{}] Running: {}", current, total, test_name);

                let (input_file, hints_file) = self.prepare_sources(work_file)?;
                let mut metrics = self
                    .zisk_client
                    .execute(
                        self.guest_stdin(input_file.as_deref())?,
                        hints_file.as_deref(),
                    )
                    .await?;
                self.check_output(input_file.as_deref(), &metrics)?;
                if let Some(stats) = self.input_stats(work_file) {
                    metrics.tx_count = Some(stats.tx_count as u64);
                    metrics.gas_used = Some(stats.gas_used);
                }
                let elapsed = metrics.duration.as_secs_f64();

                info!("Execution metrics — {}", metrics);
                info!("[{}/{}] Completed in {:.2}s", current, total, elapsed);

                if let Some(ref output_folder) = self.output_folder {
                    let filename = work_file.file_name().unwrap_or_default();
                    let output_file =
                        output_folder.join(format!("{}.json", filename.to_string_lossy()));

                    if let Some(parent) = output_file.parent() {
                        fs::create_dir_all(parent)?;
                    }

                    let result = BenchmarkResult {
                        test_name: test_name.to_string(),
                        time: elapsed,
                        metrics,
                    };

                    let output_json = serde_json::to_string_pretty(&result)?;
                    fs::write(&output_file, output_json)?;
                }
            }

            Action::VerifyConstraints => {
                info!(
                    "[{}/{}] Verifying constraints: {}",
                    current, total, test_name
                );

                let (input_file, hints_file) = self.prepare_sources(work_file)?;
                let metrics = self
                    .zisk_client
                    .verify_constraints(
                        self.guest_stdin(input_file.as_deref())?,
                        hints_file.as_deref(),
                    )
                    .await?;
                self.check_output(input_file.as_deref(), &metrics)?;
                let elapsed = metrics.duration.as_secs_f64();

                info!("[{}/{}] PASSED in {:.2}s", current, total, elapsed);
            }

            Action::Prove => {
                unimplemented!("Prove action is not implemented yet");
            }
        }

        Ok(true)
    }
}

fn collect_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();

    if root.is_dir() {
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                for sub_entry in fs::read_dir(&path)? {
                    let sub_entry = sub_entry?;
                    let sub_path = sub_entry.path();
                    if is_input_file(&sub_path) {
                        files.push(sub_path);
                    }
                }
            } else if is_input_file(&path) {
                files.push(path);
            }
        }
    } else {
        files.push(root.to_path_buf());
    }

    files.sort();
    Ok(files)
}

/// Work files are the `.bin` inputs or, in hints mode, the `.hints` files;
/// sidecars such as the `.output` expected guest result written by input-gen
/// live next to them and are skipped.
fn is_input_file(path: &std::path::Path) -> bool {
    path.is_file()
        && path
            .extension()
            .is_some_and(|ext| ext == "bin" || ext == "hints")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
