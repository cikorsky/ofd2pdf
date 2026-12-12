use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use chrono::Utc;
use ofd2pdf_core::discover::{
    abs_path, discover_ofd_files, has_ofd_extension, target_pdf_path, Job, JobAction,
};
use ofd2pdf_core::doctor::{run_doctor, DoctorReport};
use ofd2pdf_core::engine::{ConvertMode, HybridConfig, HybridConverter};
use ofd2pdf_core::runner::{run_jobs_cancellable, JobResult, JobStatus};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{AppHandle, Emitter, State};

use crate::error::ApiError;

#[derive(Default)]
pub struct AppState {
    pub cancel_flag: Arc<AtomicBool>,
    pub running: Arc<AtomicBool>,
}

struct RunningGuard(Arc<AtomicBool>);

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub input: String,
    pub file_name: String,
    pub source_size: u64,
    pub output: String,
    pub action: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchJobInput {
    pub input: String,
    pub output: String,
    pub action: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchConvertRequest {
    pub jobs: Vec<BatchJobInput>,
    pub mode: ConvertMode,
    pub embed_fonts: bool,
    pub fallback: bool,
    pub timeout_seconds: u64,
    pub font_dirs: Vec<String>,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchStartAck {
    pub total_jobs: usize,
    pub log_file: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct JobStartedPayload {
    input: String,
    output: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct JobResultPayload {
    input: String,
    output: String,
    status: JobStatus,
    attempts: usize,
    reason: Option<String>,
    output_size: Option<u64>,
    engine_used: Option<String>,
    fallback_used: bool,
    fallback_reason: Option<String>,
    embedded_fonts: Option<usize>,
    total_fonts: Option<usize>,
    elapsed_ms: Option<u128>,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchFinishedPayload {
    cancelled: bool,
    success: usize,
    failed: usize,
    skipped: usize,
    dry_run: usize,
    log_file: String,
}

fn ensure_safe_absolute_path(raw: &str) -> Result<PathBuf, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::new("INVALID_PATH", "Path cannot be empty"));
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(ApiError::new(
            "INVALID_PATH",
            format!("Path must be absolute: {trimmed}"),
        ));
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(ApiError::new(
                "INVALID_PATH",
                format!("Path must not contain parent traversal '..': {trimmed}"),
            ));
        }
    }
    Ok(path.to_path_buf())
}

pub fn validate_reveal_path(raw: &str) -> Result<PathBuf, ApiError> {
    let path = ensure_safe_absolute_path(raw)?;
    if !path.exists() {
        return Err(ApiError::new(
            "NOT_FOUND",
            format!("Target path does not exist: {}", path.display()),
        ));
    }
    Ok(path)
}

pub fn validate_open_pdf_path(raw: &str) -> Result<PathBuf, ApiError> {
    let path = validate_reveal_path(raw)?;
    if !path.is_file() {
        return Err(ApiError::new(
            "INVALID_PATH",
            format!("Target is not a file: {}", path.display()),
        ));
    }
    let is_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false);
    if !is_pdf {
        return Err(ApiError::new(
            "INVALID_EXTENSION",
            format!("Only .pdf files can be opened: {}", path.display()),
        ));
    }
    Ok(path)
}

fn default_log_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("OFD2PDF_LOG_DIR") {
        return PathBuf::from(v);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".ofd2pdf").join("logs");
    }
    std::env::temp_dir().join("ofd2pdf-logs")
}

#[tauri::command]
pub fn doctor_status(font_dirs: Vec<String>) -> Result<DoctorReport, String> {
    let mut dirs = Vec::with_capacity(font_dirs.len());
    for raw in font_dirs {
        dirs.push(ensure_safe_absolute_path(&raw).map_err(String::from)?);
    }
    Ok(run_doctor(&dirs))
}

#[tauri::command]
pub fn inspect_inputs(
    paths: Vec<String>,
    output_dir: Option<String>,
    recursive: bool,
) -> Result<Vec<QueueItem>, String> {
    let parsed_out_dir = match output_dir {
        Some(ref s) if !s.trim().is_empty() => {
            Some(ensure_safe_absolute_path(s).map_err(String::from)?)
        }
        _ => None,
    };

    let mut seen_inputs = HashSet::new();
    let mut items = Vec::new();

    for raw in paths {
        let safe_path = validate_reveal_path(&raw).map_err(String::from)?;
        let is_dir = safe_path.is_dir();
        if !is_dir && !has_ofd_extension(&safe_path) {
            continue;
        }
        let discovered = discover_ofd_files(&safe_path, recursive)
            .map_err(|e| String::from(ApiError::new("DISCOVER_FAILED", e.to_string())))?;
        let source_root = if recursive && is_dir {
            Some(safe_path.as_path())
        } else {
            None
        };

        for input_path in discovered {
            let norm_in = abs_path(&input_path);
            let key = norm_in.to_string_lossy().into_owned();
            if !seen_inputs.insert(key.clone()) {
                continue;
            }
            let out_path = target_pdf_path(&norm_in, parsed_out_dir.as_deref(), source_root)
                .map_err(|e| String::from(ApiError::new("PLAN_FAILED", e.to_string())))?;
            let source_size = fs::metadata(&norm_in).map(|m| m.len()).unwrap_or(0);
            let target_exists = out_path.exists();
            let file_name = norm_in
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| key.clone());

            items.push(QueueItem {
                id: key.clone(),
                input: key,
                file_name,
                source_size,
                output: out_path.to_string_lossy().into_owned(),
                action: if target_exists {
                    "skip".to_string()
                } else {
                    "convert".to_string()
                },
                reason: if target_exists {
                    "target-exists".to_string()
                } else {
                    "target-missing".to_string()
                },
            });
        }
    }

    Ok(items)
}

#[tauri::command]
pub fn start_batch_convert(
    app: AppHandle,
    state: State<'_, AppState>,
    req: BatchConvertRequest,
) -> Result<BatchStartAck, String> {
    if req.jobs.is_empty() {
        return Err(ApiError::new("EMPTY_QUEUE", "No files in conversion queue").into());
    }
    if req.timeout_seconds == 0 {
        return Err(ApiError::new("INVALID_TIMEOUT", "Timeout must be >= 1 second").into());
    }

    let mut validated_font_dirs = Vec::with_capacity(req.font_dirs.len());
    for dir in &req.font_dirs {
        validated_font_dirs.push(ensure_safe_absolute_path(dir).map_err(String::from)?);
    }

    let mut core_jobs = Vec::with_capacity(req.jobs.len());
    for j in &req.jobs {
        let in_path = validate_reveal_path(&j.input).map_err(String::from)?;
        if !has_ofd_extension(&in_path) {
            return Err(
                ApiError::new("INVALID_INPUT", format!("Not an OFD file: {}", j.input)).into(),
            );
        }
        let out_path = ensure_safe_absolute_path(&j.output).map_err(String::from)?;
        let action = match j.action.as_str() {
            "skip" => JobAction::Skip,
            "convert" => JobAction::Convert,
            other => {
                return Err(ApiError::new(
                    "INVALID_ACTION",
                    format!("Unknown job action: {other}"),
                )
                .into());
            }
        };
        core_jobs.push(Job {
            input: in_path,
            output: out_path,
            action,
            reason: j.reason.clone(),
        });
    }

    if state
        .running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(ApiError::new("ALREADY_RUNNING", "Batch conversion is already running").into());
    }

    state.cancel_flag.store(false, Ordering::SeqCst);
    let cancel_flag = Arc::clone(&state.cancel_flag);
    let running_flag = Arc::clone(&state.running);

    let log_dir = default_log_dir();
    if let Err(err) = fs::create_dir_all(&log_dir) {
        running_flag.store(false, Ordering::SeqCst);
        return Err(ApiError::new("LOG_ERROR", format!("Failed to create log dir: {err}")).into());
    }
    let ts = Utc::now().format("%Y-%m-%dT%H-%M-%S-%3fZ");
    let log_file = log_dir.join(format!("run-{ts}.jsonl"));
    let log_file_str = log_file.to_string_lossy().into_owned();
    let total_jobs = core_jobs.len();

    let converter = HybridConverter::new(HybridConfig {
        mode: req.mode,
        timeout_seconds: req.timeout_seconds,
        fallback: req.fallback,
        embed_fonts: req.embed_fonts,
        font_dirs: validated_font_dirs,
    });

    let dry_run = req.dry_run;
    let log_file_for_thread = log_file.clone();
    let log_file_str_thread = log_file_str.clone();

    thread::spawn(move || {
        let _guard = RunningGuard(running_flag);
        let mut log_handle = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_file_for_thread)
            .ok();

        let results: Vec<JobResult> = run_jobs_cancellable(
            &core_jobs,
            dry_run,
            2,
            Some(cancel_flag.as_ref()),
            |input, output| {
                let _ = app.emit(
                    "ofd2pdf:job-started",
                    JobStartedPayload {
                        input: input.to_string_lossy().into_owned(),
                        output: output.to_string_lossy().into_owned(),
                    },
                );
                converter.convert_with_cancel(input, output, Some(cancel_flag.as_ref()))
            },
            |result| {
                if let Some(ref mut f) = log_handle {
                    let line = json!({
                        "timestamp": Utc::now().to_rfc3339(),
                        "result": result,
                    });
                    let _ = writeln!(f, "{line}");
                }
                let payload = JobResultPayload {
                    input: result.input.to_string_lossy().into_owned(),
                    output: result.output.to_string_lossy().into_owned(),
                    status: result.status,
                    attempts: result.attempts,
                    reason: result.reason.clone(),
                    output_size: result
                        .validation
                        .as_ref()
                        .filter(|v| v.valid)
                        .map(|v| v.size),
                    engine_used: result.details.as_ref().map(|d| d.engine_used.clone()),
                    fallback_used: result
                        .details
                        .as_ref()
                        .map(|d| d.fallback_used)
                        .unwrap_or(false),
                    fallback_reason: result
                        .details
                        .as_ref()
                        .and_then(|d| d.fallback_reason.clone()),
                    embedded_fonts: result
                        .details
                        .as_ref()
                        .and_then(|d| d.font_gate.as_ref())
                        .map(|g| g.embedded_count),
                    total_fonts: result
                        .details
                        .as_ref()
                        .and_then(|d| d.font_gate.as_ref())
                        .map(|g| g.total_fonts),
                    elapsed_ms: result.details.as_ref().map(|d| d.elapsed_ms),
                    error: result.error.clone(),
                };
                let _ = app.emit("ofd2pdf:job-result", payload);
            },
        );

        let mut success = 0usize;
        let mut failed = 0usize;
        let mut skipped = 0usize;
        let mut dry_count = 0usize;
        for r in &results {
            match r.status {
                JobStatus::Success => success += 1,
                JobStatus::Failed => failed += 1,
                JobStatus::Skipped => skipped += 1,
                JobStatus::DryRun => dry_count += 1,
            }
        }

        let _ = app.emit(
            "ofd2pdf:batch-finished",
            BatchFinishedPayload {
                cancelled: cancel_flag.load(Ordering::SeqCst),
                success,
                failed,
                skipped,
                dry_run: dry_count,
                log_file: log_file_str_thread,
            },
        );
    });

    Ok(BatchStartAck {
        total_jobs,
        log_file: log_file_str,
    })
}

#[tauri::command]
pub fn cancel_batch(state: State<'_, AppState>) -> Result<bool, String> {
    state.cancel_flag.store(true, Ordering::SeqCst);
    Ok(state.running.load(Ordering::SeqCst))
}

#[tauri::command]
pub fn reveal_in_folder(path: String) -> Result<(), String> {
    let target = validate_reveal_path(&path).map_err(String::from)?;
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open")
            .arg("-R")
            .arg(&target)
            .spawn()
            .map_err(|e| {
                String::from(ApiError::new(
                    "OPEN_FAILED",
                    format!("Failed to reveal item: {e}"),
                ))
            })?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(format!("/select,{}", target.display()))
            .spawn()
            .map_err(|e| {
                String::from(ApiError::new(
                    "OPEN_FAILED",
                    format!("Failed to reveal item: {e}"),
                ))
            })?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let dir = target.parent().unwrap_or(&target);
        Command::new("xdg-open").arg(dir).spawn().map_err(|e| {
            String::from(ApiError::new(
                "OPEN_FAILED",
                format!("Failed to open directory: {e}"),
            ))
        })?;
        Ok(())
    }
}

pub const REPO_URL: &str = "https://github.com/cikorsky/ofd2pdf";

pub fn validate_repo_url(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(ApiError::new(
            "INVALID_URL",
            "URL must not contain control characters",
        ));
    }
    if trimmed == REPO_URL || trimmed.starts_with(&format!("{REPO_URL}/")) {
        return Ok(trimmed.to_string());
    }
    Err(ApiError::new(
        "INVALID_URL",
        format!("Only official repository URLs are allowed: {trimmed}"),
    ))
}

#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
pub fn open_repo_url(url: String) -> Result<(), String> {
    let safe_url = validate_repo_url(&url).map_err(String::from)?;
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open")
            .arg(&safe_url)
            .spawn()
            .map_err(|e| {
                String::from(ApiError::new(
                    "OPEN_FAILED",
                    format!("Failed to open repository URL: {e}"),
                ))
            })?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(&safe_url)
            .spawn()
            .map_err(|e| {
                String::from(ApiError::new(
                    "OPEN_FAILED",
                    format!("Failed to open repository URL: {e}"),
                ))
            })?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Command::new("xdg-open")
            .arg(&safe_url)
            .spawn()
            .map_err(|e| {
                String::from(ApiError::new(
                    "OPEN_FAILED",
                    format!("Failed to open repository URL: {e}"),
                ))
            })?;
        Ok(())
    }
}

#[tauri::command]
pub fn open_pdf_file(path: String) -> Result<(), String> {
    let target = validate_open_pdf_path(&path).map_err(String::from)?;
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open")
            .arg(&target)
            .spawn()
            .map_err(|e| {
                String::from(ApiError::new(
                    "OPEN_FAILED",
                    format!("Failed to open PDF: {e}"),
                ))
            })?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(&target)
            .spawn()
            .map_err(|e| {
                String::from(ApiError::new(
                    "OPEN_FAILED",
                    format!("Failed to open PDF: {e}"),
                ))
            })?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Command::new("xdg-open").arg(&target).spawn().map_err(|e| {
            String::from(ApiError::new(
                "OPEN_FAILED",
                format!("Failed to open PDF: {e}"),
            ))
        })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn validate_reveal_path_rejects_relative_traversal_and_missing() {
        assert!(validate_reveal_path("relative/file.ofd").is_err());
        assert!(validate_reveal_path("/tmp/../etc/passwd").is_err());
        assert!(validate_reveal_path("/tmp/definitely-missing-ofd2pdf-file.ofd").is_err());

        let dir = tempdir().unwrap();
        let file = dir.path().join("doc.ofd");
        fs::write(&file, "ofd").unwrap();
        assert!(validate_reveal_path(&file.to_string_lossy()).is_ok());
    }

    #[test]
    fn validate_open_pdf_path_rejects_non_pdf_extensions() {
        let dir = tempdir().unwrap();
        let ofd = dir.path().join("doc.ofd");
        let pdf = dir.path().join("doc.pdf");
        fs::write(&ofd, "ofd").unwrap();
        fs::write(&pdf, "%PDF-1.7").unwrap();

        assert!(validate_open_pdf_path(&ofd.to_string_lossy()).is_err());
        assert!(validate_open_pdf_path(&pdf.to_string_lossy()).is_ok());
    }

    #[test]
    fn inspect_inputs_dedups_expands_dirs_and_marks_existing_pdfs() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("a.ofd");
        let b = dir.path().join("b.ofd");
        let b_pdf = dir.path().join("b.pdf");
        fs::write(&a, b"12345").unwrap();
        fs::write(&b, b"123456").unwrap();
        fs::write(&b_pdf, b"%PDF-1.7").unwrap();

        let items = inspect_inputs(
            vec![
                dir.path().to_string_lossy().into_owned(),
                a.to_string_lossy().into_owned(),
            ],
            None,
            false,
        )
        .unwrap();

        assert_eq!(items.len(), 2);
        assert_eq!(items[0].file_name, "a.ofd");
        assert_eq!(items[0].source_size, 5);
        assert_eq!(items[0].action, "convert");
        assert_eq!(items[1].file_name, "b.ofd");
        assert_eq!(items[1].source_size, 6);
        assert_eq!(items[1].action, "skip");
    }

    #[test]
    fn validate_repo_url_only_allows_official_github_repo() {
        assert_eq!(
            validate_repo_url("https://github.com/cikorsky/ofd2pdf").unwrap(),
            "https://github.com/cikorsky/ofd2pdf"
        );
        assert!(validate_repo_url("https://github.com/cikorsky/ofd2pdf/releases").is_ok());
        assert!(validate_repo_url("https://example.com").is_err());
        assert!(validate_repo_url("javascript:alert(1)").is_err());
        assert!(validate_repo_url("file:///etc/passwd").is_err());
    }
}
