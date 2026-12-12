use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
#[cfg(target_os = "windows")]
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::engine::wpscli::{parse_wpscli_json, run_command_with_timeout_and_cancel};
use crate::engine::{EngineOutput, OfdEngine};
use crate::error::Ofd2PdfError;
use crate::promote::validate_pdf;

#[derive(Debug, Clone, Deserialize)]
pub struct WinComResult {
    pub status: String,
    #[serde(default)]
    pub prog_id: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

pub fn build_windows_wpscli_candidates(
    env_override: Option<&str>,
    local_app_data: Option<&str>,
    program_files: Option<&str>,
    program_files_x86: Option<&str>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(custom) = env_override.filter(|s| !s.trim().is_empty()) {
        candidates.push(PathBuf::from(custom));
    }

    let roots = [local_app_data, program_files_x86, program_files];
    for root in roots.into_iter().flatten() {
        let base = PathBuf::from(root).join("Kingsoft").join("WPS Office");
        candidates.push(base.join("office6").join("wpscli.exe"));
        candidates.push(base.join("ksolaunch").join("wpscli.exe"));
        if let Ok(entries) = fs::read_dir(&base) {
            let mut versioned: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path().join("office6").join("wpscli.exe"))
                .collect();
            versioned.sort();
            versioned.reverse();
            candidates.extend(versioned);
        }
    }

    candidates
}

pub fn discover_windows_wpscli() -> Option<PathBuf> {
    let env_override = env::var("OFD2PDF_WPSCLI").ok();
    let local_app_data = env::var("LOCALAPPDATA").ok();
    let program_files = env::var("ProgramFiles").ok();
    let program_files_x86 = env::var("ProgramFiles(x86)").ok();

    let cands = build_windows_wpscli_candidates(
        env_override.as_deref(),
        local_app_data.as_deref(),
        program_files.as_deref(),
        program_files_x86.as_deref(),
    );
    cands.into_iter().find(|p| p.is_file())
}

/// 生成驱动 Windows 本地 WPS COM 导出 PDF 的 PowerShell 脚本；
/// 路径仅通过环境变量 OFD2PDF_WIN_IN / OFD2PDF_WIN_OUT 传递，杜绝命令行拼接注入。
pub fn windows_com_powershell_script() -> &'static str {
    r#"$ErrorActionPreference = 'Stop'
$inPath = $env:OFD2PDF_WIN_IN
$outPath = $env:OFD2PDF_WIN_OUT
if (-not $inPath -or -not $outPath) {
  throw 'OFD2PDF_WIN_IN and OFD2PDF_WIN_OUT are required'
}
$app = $null
$doc = $null
$usedProgId = $null
foreach ($progId in @('KWPS.Application', 'WPS.Application', 'KWPP.Application')) {
  try {
    $app = New-Object -ComObject $progId
    $usedProgId = $progId
    break
  } catch {
    $app = $null
  }
}
if (-not $app) {
  Write-Output '{"status":"no-com","error":"WPS Office COM automation is unavailable"}'
  exit 2
}
try {
  $app.Visible = $false
  $app.DisplayAlerts = 0
  $doc = $app.Documents.Open($inPath, $false, $true)
  # 17 = wdExportFormatPDF
  $doc.ExportAsFixedFormat($outPath, 17)
  $doc.Close($false)
  $doc = $null
  Write-Output (@{ status = 'ok'; prog_id = $usedProgId } | ConvertTo-Json -Compress)
} finally {
  if ($doc -ne $null) { try { $doc.Close($false) } catch {} }
  if ($app -ne $null) { try { $app.Quit() } catch {} }
}
"#
}

pub fn parse_windows_com_output(stdout: &str) -> Option<WinComResult> {
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') {
            if let Ok(parsed) = serde_json::from_str::<WinComResult>(trimmed) {
                return Some(parsed);
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
pub struct WinWpsConverter {
    pub timeout_seconds: u64,
}

impl WinWpsConverter {
    pub fn new(timeout_seconds: u64) -> Self {
        Self { timeout_seconds }
    }

    pub fn convert_cli_with_cancel(
        &self,
        input: &Path,
        temp_output: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<EngineOutput, Ofd2PdfError> {
        let Some(cli_bin) = discover_windows_wpscli() else {
            return Err(Ofd2PdfError::WpsCliFailed {
                code: -1,
                message: "wpscli.exe not found on Windows".to_string(),
            });
        };

        if let Some(parent) = temp_output.parent() {
            fs::create_dir_all(parent)?;
        }

        let args = vec![
            "ofd2pdf".to_string(),
            input.to_string_lossy().into_owned(),
            "-o".to_string(),
            temp_output.to_string_lossy().into_owned(),
            "--timeout".to_string(),
            self.timeout_seconds.to_string(),
            "--json".to_string(),
        ];

        let (exit_rc, stdout, stderr) = run_command_with_timeout_and_cancel(
            &cli_bin,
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

        if code != 0 {
            let detail = parsed
                .err_event
                .as_ref()
                .and_then(|e| e.message.clone())
                .unwrap_or_else(|| {
                    if stdout.trim().is_empty() {
                        stderr
                    } else {
                        stdout
                    }
                });
            if code == 100 {
                return Err(Ofd2PdfError::WpsNotSignedIn(detail));
            }
            return Err(Ofd2PdfError::WpsCliFailed {
                code,
                message: detail,
            });
        }

        let validation = validate_pdf(temp_output);
        if !validation.valid {
            return Err(Ofd2PdfError::WpsCliFailed {
                code: -1,
                message: format!(
                    "Windows wpscli output invalid ({}): {}",
                    validation.reason.unwrap_or_default(),
                    temp_output.display()
                ),
            });
        }

        Ok(EngineOutput {
            engine_used: "wpscli".to_string(),
            used_staging: false,
            fallback_used: false,
            fallback_reason: None,
            embed_result: None,
            font_gate: None,
            elapsed_ms: parsed.completed.and_then(|c| c.elapsed_ms).unwrap_or(0),
            output: Some(temp_output.to_path_buf()),
            size: Some(validation.size),
        })
    }

    pub fn convert_com_with_cancel(
        &self,
        input: &Path,
        output: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<EngineOutput, Ofd2PdfError> {
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (input, output, cancel);
            Err(Ofd2PdfError::WpsGuiFailed(
                "Windows WPS COM export is only available on Windows".to_string(),
            ))
        }

        #[cfg(target_os = "windows")]
        {
            use std::io::Write;
            use std::process::{Command, Stdio};
            use std::sync::atomic::Ordering;
            use std::thread;
            use std::time::{Duration, Instant};

            use crate::promote::promote_file_exclusive;

            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                return Err(Ofd2PdfError::Cancelled);
            }

            let abs_out = crate::discover::abs_path(output);
            let out_dir = abs_out.parent().unwrap_or_else(|| Path::new("."));
            fs::create_dir_all(out_dir)?;

            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let temp_pdf = out_dir.join(format!(".wincom_{}_{}.pdf", std::process::id(), nanos));

            let mut script = tempfile::Builder::new()
                .prefix("ofd2pdf-wincom-")
                .suffix(".ps1")
                .tempfile()?;
            script.write_all(windows_com_powershell_script().as_bytes())?;
            script.flush()?;

            let started = Instant::now();
            let mut child = Command::new("powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ])
                .arg(script.path())
                .env("OFD2PDF_WIN_IN", input)
                .env("OFD2PDF_WIN_OUT", &temp_pdf)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| Ofd2PdfError::WpsGuiFailed(format!("powershell.exe failed: {e}")))?;

            let deadline = Instant::now() + Duration::from_secs(self.timeout_seconds + 20);
            let mut cancelled = false;
            let status = loop {
                if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                    let _ = child.kill();
                    let _ = child.wait();
                    cancelled = true;
                    break None;
                }
                match child.try_wait()? {
                    Some(st) => break Some(st),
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

            if cancelled {
                let _ = fs::remove_file(&temp_pdf);
                return Err(Ofd2PdfError::Cancelled);
            }

            let output_res = child.wait_with_output()?;
            let stdout = String::from_utf8_lossy(&output_res.stdout);
            let stderr = String::from_utf8_lossy(&output_res.stderr);
            let parsed = parse_windows_com_output(&stdout);

            if !status.is_some_and(|s| s.success()) {
                let _ = fs::remove_file(&temp_pdf);
                let msg = parsed
                    .and_then(|p| p.error)
                    .unwrap_or_else(|| stderr.trim().to_string());
                return Err(Ofd2PdfError::WpsGuiFailed(format!(
                    "Windows WPS COM export failed: {msg}"
                )));
            }

            let validation = validate_pdf(&temp_pdf);
            if !validation.valid {
                let _ = fs::remove_file(&temp_pdf);
                return Err(Ofd2PdfError::WpsGuiFailed(format!(
                    "Windows WPS COM did not produce a valid PDF ({})",
                    validation.reason.unwrap_or_default()
                )));
            }

            promote_file_exclusive(&temp_pdf, &abs_out)?;
            Ok(EngineOutput {
                engine_used: "wps-com".to_string(),
                used_staging: false,
                fallback_used: false,
                fallback_reason: parsed.and_then(|p| p.prog_id),
                embed_result: None,
                font_gate: None,
                elapsed_ms: started.elapsed().as_millis(),
                output: Some(abs_out),
                size: Some(validation.size),
            })
        }
    }
}

impl OfdEngine for WinWpsConverter {
    fn convert(&self, input: &Path, output: &Path) -> Result<EngineOutput, Ofd2PdfError> {
        self.convert_com_with_cancel(input, output, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_wpscli_candidates_prioritize_env_and_standard_dirs() {
        let cands = build_windows_wpscli_candidates(
            Some(r"D:\Tools\wpscli.exe"),
            Some(r"C:\Users\demo\AppData\Local"),
            Some(r"C:\Program Files"),
            Some(r"C:\Program Files (x86)"),
        );
        assert_eq!(cands[0], PathBuf::from(r"D:\Tools\wpscli.exe"));
        assert!(cands
            .iter()
            .any(|p| p.to_string_lossy().contains("Kingsoft")
                && p.to_string_lossy().contains("wpscli.exe")));
    }

    #[test]
    fn windows_com_script_uses_env_vars_without_interpolation() {
        let script = windows_com_powershell_script();
        assert!(script.contains("$env:OFD2PDF_WIN_IN"));
        assert!(script.contains("$env:OFD2PDF_WIN_OUT"));
        assert!(script.contains("ExportAsFixedFormat"));
    }

    #[test]
    fn parse_windows_com_output_reads_last_json_line() {
        let raw = "loading...\n{\"status\":\"ok\",\"prog_id\":\"KWPS.Application\"}\n";
        let parsed = parse_windows_com_output(raw).unwrap();
        assert_eq!(parsed.status, "ok");
        assert_eq!(parsed.prog_id.as_deref(), Some("KWPS.Application"));
    }
}
