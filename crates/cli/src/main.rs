use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use chrono::Utc;
use clap::{Parser, ValueEnum};
use ofd2pdf_core::discover::{build_plan, discover_ofd_files, select_jobs, JobAction};
use ofd2pdf_core::doctor::run_doctor;
use ofd2pdf_core::engine::{ConvertMode, HybridConfig, HybridConverter, OfdEngine};
use ofd2pdf_core::runner::{run_jobs, JobStatus};
use serde_json::json;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliMode {
    Hybrid,
    Cli,
    Gui,
}

impl From<CliMode> for ConvertMode {
    fn from(val: CliMode) -> Self {
        match val {
            CliMode::Hybrid => ConvertMode::Hybrid,
            CliMode::Cli => ConvertMode::Cli,
            CliMode::Gui => ConvertMode::Gui,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "ofd2pdf",
    version,
    about = "Cross-platform OFD-to-PDF batch converter with pure-Rust offline CJK font subsetting"
)]
struct CliArgs {
    /// Single .ofd file or directory (default: ~/Downloads)
    source_pos: Option<PathBuf>,

    /// Explicitly specify input .ofd file or directory
    #[arg(long = "source", value_name = "DIR|FILE")]
    source_flag: Option<PathBuf>,

    /// Output directory (default: beside each input .ofd)
    #[arg(long, value_name = "DIR")]
    output_dir: Option<PathBuf>,

    /// Conversion mode: hybrid | cli | gui
    #[arg(long, value_enum, default_value_t = CliMode::Hybrid)]
    mode: CliMode,

    /// Scan subdirectories recursively
    #[arg(long)]
    recursive: bool,

    /// Extra font directory for CJK subset embedding (repeatable)
    #[arg(long = "font-dir", value_name = "DIR")]
    font_dirs: Vec<PathBuf>,

    /// In hybrid mode, do not fall back to WPS GUI print
    #[arg(long)]
    no_fallback: bool,

    /// Skip offline font subset embedding
    #[arg(long)]
    no_embed_fonts: bool,

    /// Show the conversion plan without converting
    #[arg(long)]
    dry_run: bool,

    /// Convert at most N non-skipped files
    #[arg(long, value_name = "N")]
    limit: Option<usize>,

    /// Per-file timeout in seconds
    #[arg(long, value_name = "N", default_value_t = 120)]
    timeout: u64,

    /// Directory for JSONL run logs (default: ~/.ofd2pdf/logs)
    #[arg(long, value_name = "DIR")]
    log_dir: Option<PathBuf>,

    /// Check local dependencies and core CJK font resolution
    #[arg(long)]
    doctor: bool,

    /// Output machine-readable JSON to stdout (recommended for AI Agents / scripts)
    #[arg(long)]
    json: bool,
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn default_source() -> PathBuf {
    if let Some(v) = std::env::var_os("OFD2PDF_SOURCE") {
        return PathBuf::from(v);
    }
    if let Some(home) = user_home_dir() {
        return home.join("Downloads");
    }
    PathBuf::from(".")
}

fn default_log_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("OFD2PDF_LOG_DIR") {
        return PathBuf::from(v);
    }
    if let Some(home) = user_home_dir() {
        return home.join(".ofd2pdf").join("logs");
    }
    PathBuf::from(".ofd2pdf/logs")
}

fn print_doctor_report(report: &ofd2pdf_core::doctor::DoctorReport) {
    println!("=== ofd2pdf Environment Check (Rust Core) ===");
    for check in &report.checks {
        let icon = if check.ok { "[OK]" } else { "[FAIL]" };
        println!("{icon} {:<10} {}", check.name, check.detail);
        if let Some(ref hint) = check.hint {
            println!("       -> {hint}");
        }
    }
    let total = report.font_status.fonts.len();
    let found = report
        .font_status
        .fonts
        .values()
        .filter(|v| v.is_some())
        .count();
    println!(
        "[INFO] core-fonts {found}/{total} resolved (indexed {} font files)",
        report.font_status.indexed_count
    );
    for (name, path) in &report.font_status.fonts {
        match path {
            Some(p) => println!("       [FOUND] {name} -> {}", p.display()),
            None => println!("       [MISS]  {name}"),
        }
    }
    if report.ok {
        println!("Result: ready");
    } else {
        println!("Result: missing required dependencies");
    }
}

fn run() -> Result<ExitCode, String> {
    let args = CliArgs::parse();

    if args.doctor {
        let report = run_doctor(&args.font_dirs);
        if args.json {
            let encoded = serde_json::to_string_pretty(&report)
                .map_err(|e| format!("Failed to serialize doctor report: {e}"))?;
            println!("{encoded}");
        } else {
            print_doctor_report(&report);
        }
        return Ok(if report.ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        });
    }

    if args.limit == Some(0) {
        return Err("--limit must be a positive integer".to_string());
    }
    if args.timeout == 0 {
        return Err("--timeout must be a positive integer".to_string());
    }

    let source = match (args.source_pos, args.source_flag) {
        (Some(_), Some(_)) => return Err("Source specified more than once".to_string()),
        (Some(p), None) | (None, Some(p)) => p,
        (None, None) => default_source(),
    };

    let source_meta = fs::metadata(&source)
        .map_err(|e| format!("Failed to inspect {}: {e}", source.display()))?;
    let inputs = discover_ofd_files(&source, args.recursive).map_err(|e| e.to_string())?;
    let source_root = if args.recursive && source_meta.is_dir() {
        Some(source.as_path())
    } else {
        None
    };
    let full_plan =
        build_plan(&inputs, args.output_dir.as_deref(), source_root).map_err(|e| e.to_string())?;
    let jobs = select_jobs(full_plan, args.limit);

    let log_dir = args.log_dir.unwrap_or_else(default_log_dir);
    fs::create_dir_all(&log_dir)
        .map_err(|e| format!("Failed to create log dir {}: {e}", log_dir.display()))?;
    let ts = Utc::now().format("%Y-%m-%dT%H-%M-%S-%3fZ");
    let log_file = log_dir.join(format!("run-{ts}.jsonl"));

    let mode: ConvertMode = args.mode.into();
    let embed_fonts = !args.no_embed_fonts;
    let fallback = !args.no_fallback;
    let converter = HybridConverter::new(HybridConfig {
        mode,
        timeout_seconds: args.timeout,
        fallback,
        embed_fonts,
        font_dirs: args.font_dirs,
    });

    let mode_label = match mode {
        ConvertMode::Hybrid => "hybrid",
        ConvertMode::Cli => "cli",
        ConvertMode::Gui => "gui",
    };
    if !args.json {
        println!("模式: {mode_label} | 回嵌字体: {embed_fonts} | GUI兜底: {fallback}");
        println!("发现 OFD: {}", inputs.len());
        println!(
            "本次任务: {}",
            jobs.iter()
                .filter(|j| j.action == JobAction::Convert)
                .count()
        );
        println!(
            "跳过已有 PDF: {}",
            jobs.iter().filter(|j| j.action == JobAction::Skip).count()
        );
        println!("日志: {}", log_file.display());
    }

    let mut log_handle = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)
        .map_err(|e| format!("Failed to open log file {}: {e}", log_file.display()))?;

    let json_output = args.json;
    let results = run_jobs(
        &jobs,
        args.dry_run,
        2,
        |input, output| converter.convert(input, output),
        |result| {
            let line = json!({
                "timestamp": Utc::now().to_rfc3339(),
                "result": result
            });
            let _ = writeln!(log_handle, "{line}");

            if !json_output {
                let label = match result.status {
                    JobStatus::Success => "成功",
                    JobStatus::Failed => "失败",
                    JobStatus::Skipped => "跳过",
                    JobStatus::DryRun => "计划",
                };
                let engine_note = match &result.details {
                    Some(d) => {
                        let fb = if d.fallback_used { "<-fallback" } else { "" };
                        let gate = match &d.font_gate {
                            Some(g) => format!(", fonts={}/{}", g.embedded_count, g.total_fonts),
                            None => String::new(),
                        };
                        format!(" [{}{}{}]", d.engine_used, fb, gate)
                    }
                    None => String::new(),
                };
                let in_name = result
                    .input
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let out_name = result
                    .output
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                println!("[{label}] {in_name} -> {out_name}{engine_note}");
            }
        },
    );

    let mut success = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut dry_run = 0usize;
    for r in &results {
        match r.status {
            JobStatus::Success => success += 1,
            JobStatus::Failed => failed += 1,
            JobStatus::Skipped => skipped += 1,
            JobStatus::DryRun => dry_run += 1,
        }
    }

    if json_output {
        let payload = json!({
            "mode": mode_label,
            "dryRun": args.dry_run,
            "embedFonts": embed_fonts,
            "fallback": fallback,
            "logFile": log_file,
            "discovered": inputs.len(),
            "summary": {
                "success": success,
                "failed": failed,
                "skipped": skipped,
                "dryRun": dry_run,
            },
            "results": results,
        });
        let encoded = serde_json::to_string_pretty(&payload)
            .map_err(|e| format!("Failed to serialize batch JSON output: {e}"))?;
        println!("{encoded}");
    } else {
        println!("完成：成功 {success}，失败 {failed}，跳过 {skipped}，计划 {dry_run}");
    }

    Ok(if failed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(msg) => {
            if std::env::args().any(|a| a == "--json") {
                eprintln!("{}", json!({ "error": msg }));
            } else {
                eprintln!("错误：{msg}");
            }
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_json_and_doctor_flags() {
        let args = CliArgs::try_parse_from([
            "ofd2pdf",
            "--doctor",
            "--json",
            "--mode",
            "cli",
            "--dry-run",
        ])
        .unwrap();
        assert!(args.doctor);
        assert!(args.json);
        assert!(args.dry_run);
        assert!(matches!(args.mode, CliMode::Cli));
    }

    #[test]
    fn default_paths_respect_ofd2pdf_env_overrides() {
        let prev_src = std::env::var_os("OFD2PDF_SOURCE");
        let prev_log = std::env::var_os("OFD2PDF_LOG_DIR");

        std::env::set_var("OFD2PDF_SOURCE", "/tmp/ofd-custom-src");
        std::env::set_var("OFD2PDF_LOG_DIR", "/tmp/ofd-custom-logs");

        assert_eq!(default_source(), PathBuf::from("/tmp/ofd-custom-src"));
        assert_eq!(default_log_dir(), PathBuf::from("/tmp/ofd-custom-logs"));

        match prev_src {
            Some(v) => std::env::set_var("OFD2PDF_SOURCE", v),
            None => std::env::remove_var("OFD2PDF_SOURCE"),
        }
        match prev_log {
            Some(v) => std::env::set_var("OFD2PDF_LOG_DIR", v),
            None => std::env::remove_var("OFD2PDF_LOG_DIR"),
        }
    }
}
