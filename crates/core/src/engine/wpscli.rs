use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::discover::abs_path;
use crate::engine::{EngineOutput, OfdEngine};
use crate::error::Ofd2PdfError;
use crate::promote::validate_pdf;

pub const DEFAULT_WPSCLI_PATH: &str = "/Applications/wpsoffice.app/Contents/MacOS/wpscli";

pub fn default_wpscli_path() -> PathBuf {
    std::env::var_os("OFD2PDF_WPSCLI")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_WPSCLI_PATH))
}

pub fn default_staging_parent() -> PathBuf {
    if let Some(v) = std::env::var_os("OFD2PDF_STAGING_DIR") {
        return PathBuf::from(v);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Downloads");
    }
    std::env::temp_dir()
}

pub fn is_path_inside(child: &Path, parent_dir: &Path) -> bool {
    let abs_child = abs_path(child);
    let abs_parent = abs_path(parent_dir);
    abs_child
        .strip_prefix(&abs_parent)
        .map(|rel| !rel.as_os_str().is_empty())
        .unwrap_or(false)
}

#[derive(Debug, Clone, Deserialize)]
pub struct WpscliEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(default)]
    pub code: Option<i32>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub elapsed_ms: Option<u128>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedWpscliEvents {
    pub events: Vec<WpscliEvent>,
    pub completed: Option<WpscliEvent>,
    pub err_event: Option<WpscliEvent>,
}

pub fn parse_wpscli_json(stdout: &str) -> ParsedWpscliEvents {
    let mut out = ParsedWpscliEvents::default();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        if let Ok(evt) = serde_json::from_str::<WpscliEvent>(trimmed) {
            if evt.event_type == "completed" && out.completed.is_none() {
                out.completed = Some(evt.clone());
            } else if evt.event_type == "error" && out.err_event.is_none() {
                out.err_event = Some(evt.clone());
            }
            out.events.push(evt);
        }
    }
    out
}

struct StagingGuard(PathBuf);

impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct CliRunOutput {
    rc: i32,
    stdout: String,
    stderr: String,
    parsed: ParsedWpscliEvents,
}

pub(crate) fn run_command_with_timeout_and_cancel(
    bin: &Path,
    args: &[String],
    timeout_secs: u64,
    cancel: Option<&AtomicBool>,
) -> Result<(i32, String, String), Ofd2PdfError> {
    if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
        return Err(Ofd2PdfError::Cancelled);
    }

    let mut child = Command::new(bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Ofd2PdfError::WpsCliFailed {
            code: -1,
            message: format!("Failed to spawn {}: {e}", bin.display()),
        })?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();

    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stdout_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = stderr_pipe {
            let _ = r.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut cancelled = false;
    let status = loop {
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            let _ = child.kill();
            let _ = child.wait();
            cancelled = true;
            break None;
        }
        match child.try_wait()? {
            Some(status) => break Some(status),
            None => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();

    if cancelled {
        return Err(Ofd2PdfError::Cancelled);
    }

    let Some(status) = status else {
        return Err(Ofd2PdfError::WpsCliFailed {
            code: -1,
            message: format!("wpscli timed out after {timeout_secs}s"),
        });
    };

    Ok((status.code().unwrap_or(1), stdout, stderr))
}

#[derive(Debug, Clone)]
pub struct WpsCliConverter {
    pub wpscli_path: PathBuf,
    pub timeout_seconds: u64,
    pub staging_parent: PathBuf,
}

impl WpsCliConverter {
    pub fn new(timeout_seconds: u64) -> Self {
        Self {
            wpscli_path: default_wpscli_path(),
            timeout_seconds,
            staging_parent: default_staging_parent(),
        }
    }

    fn invoke(
        &self,
        input: &Path,
        out_path: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<CliRunOutput, Ofd2PdfError> {
        let args = vec![
            "ofd2pdf".to_string(),
            input.to_string_lossy().into_owned(),
            "-o".to_string(),
            out_path.to_string_lossy().into_owned(),
            "--timeout".to_string(),
            self.timeout_seconds.to_string(),
            "--json".to_string(),
        ];
        let (exit_rc, stdout, stderr) = run_command_with_timeout_and_cancel(
            &self.wpscli_path,
            &args,
            self.timeout_seconds + 20,
            cancel,
        )?;
        let parsed = parse_wpscli_json(&stdout);
        let code = if exit_rc == 0 && parsed.err_event.is_none() {
            0
        } else {
            parsed
                .err_event
                .as_ref()
                .and_then(|e| e.code)
                .unwrap_or(exit_rc)
        };
        Ok(CliRunOutput {
            rc: code,
            stdout,
            stderr,
            parsed,
        })
    }

    pub fn convert_with_cancel(
        &self,
        input: &Path,
        temp_output: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<EngineOutput, Ofd2PdfError> {
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            return Err(Ofd2PdfError::Cancelled);
        }
        if let Some(parent) = temp_output.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut run = self.invoke(input, temp_output, cancel)?;
        let mut used_staging = false;
        let perm_code = run
            .parsed
            .err_event
            .as_ref()
            .and_then(|e| e.code)
            .unwrap_or(run.rc);

        if perm_code == 204 || perm_code == 212 {
            used_staging = true;
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let staging_dir = self.staging_parent.join(format!(
                ".ofd2pdf_staging_{}_{}",
                std::process::id(),
                nanos
            ));
            fs::create_dir_all(&staging_dir)?;
            let _guard = StagingGuard(staging_dir.clone());

            let needs_input_copy = perm_code == 204 || !is_path_inside(input, &self.staging_parent);
            let in_name = input
                .file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("input.ofd"));
            let out_name = temp_output
                .file_name()
                .unwrap_or_else(|| std::ffi::OsStr::new("output.pdf"));

            let staged_input = if needs_input_copy {
                let p = staging_dir.join(in_name);
                fs::copy(input, &p)?;
                p
            } else {
                input.to_path_buf()
            };
            let staged_pdf = staging_dir.join(out_name);

            run = self.invoke(&staged_input, &staged_pdf, cancel)?;
            if run.rc != 0 {
                let detail = run
                    .parsed
                    .err_event
                    .as_ref()
                    .and_then(|e| e.message.clone())
                    .unwrap_or_else(|| {
                        if run.stdout.trim().is_empty() {
                            run.stderr.clone()
                        } else {
                            run.stdout.clone()
                        }
                    });
                if run.rc == 100 {
                    return Err(Ofd2PdfError::WpsNotSignedIn(detail));
                }
                return Err(Ofd2PdfError::WpsCliFailed {
                    code: run.rc,
                    message: format!("even in staging dir: {detail}"),
                });
            }

            let check = validate_pdf(&staged_pdf);
            if !check.valid {
                return Err(Ofd2PdfError::WpsCliFailed {
                    code: -1,
                    message: format!(
                        "wpscli produced invalid PDF in staging dir: {}",
                        check.reason.unwrap_or_default()
                    ),
                });
            }
            fs::copy(&staged_pdf, temp_output)?;
        } else if run.rc != 0 {
            let detail = run
                .parsed
                .err_event
                .as_ref()
                .and_then(|e| e.message.clone())
                .unwrap_or_else(|| {
                    if run.stdout.trim().is_empty() {
                        run.stderr.clone()
                    } else {
                        run.stdout.clone()
                    }
                });
            if run.rc == 100 {
                return Err(Ofd2PdfError::WpsNotSignedIn(detail));
            }
            return Err(Ofd2PdfError::WpsCliFailed {
                code: run.rc,
                message: detail,
            });
        }

        let validation = validate_pdf(temp_output);
        if !validation.valid {
            return Err(Ofd2PdfError::WpsCliFailed {
                code: -1,
                message: format!(
                    "wpscli output invalid ({}): {}",
                    validation.reason.unwrap_or_default(),
                    temp_output.display()
                ),
            });
        }

        Ok(EngineOutput {
            engine_used: "wpscli".to_string(),
            used_staging,
            fallback_used: false,
            fallback_reason: None,
            embed_result: None,
            font_gate: None,
            elapsed_ms: run.parsed.completed.and_then(|c| c.elapsed_ms).unwrap_or(0),
            output: Some(temp_output.to_path_buf()),
            size: Some(validation.size),
        })
    }
}

impl OfdEngine for WpsCliConverter {
    fn convert(&self, input: &Path, temp_output: &Path) -> Result<EngineOutput, Ofd2PdfError> {
        self.convert_with_cancel(input, temp_output, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_wpscli_json_ignores_noise() {
        let sample = "starting...\n\
            {\"type\":\"progress\",\"percent\":50}\n\
            {\"type\":\"completed\",\"elapsed_ms\":420}\n\
            {\"type\":\"error\",\"code\":204,\"message\":\"denied\"}\n\
            {bad json\n";
        let parsed = parse_wpscli_json(sample);
        assert_eq!(parsed.events.len(), 3);
        assert_eq!(parsed.completed.unwrap().elapsed_ms, Some(420));
        assert_eq!(parsed.err_event.unwrap().code, Some(204));
    }

    #[test]
    fn is_path_inside_detects_containment() {
        assert!(is_path_inside(
            Path::new("/tmp/downloads/sub/a.ofd"),
            Path::new("/tmp/downloads")
        ));
        assert!(!is_path_inside(
            Path::new("/tmp/other/a.ofd"),
            Path::new("/tmp/downloads")
        ));
    }
}
