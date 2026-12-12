#[cfg(target_os = "macos")]
use std::fs;
#[cfg(target_os = "macos")]
use std::io::Write;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process::Command;

#[cfg(target_os = "macos")]
use serde::Deserialize;
#[cfg(target_os = "macos")]
use tempfile::Builder;

#[cfg(target_os = "macos")]
use crate::discover::{abs_path, intermediate_pdf_path, modern_intermediate_pdf_path};
use crate::engine::{EngineOutput, OfdEngine};
use crate::error::Ofd2PdfError;
#[cfg(target_os = "macos")]
use crate::promote::{promote_file_exclusive, validate_pdf};

#[cfg(target_os = "macos")]
const EMBEDDED_JXA_SCRIPT: &str = include_str!("../../../../engines/wps-print-one.jxa.js");

#[cfg(target_os = "macos")]
#[derive(Debug, Deserialize)]
struct JxaPrintResult {
    status: String,
    #[serde(default)]
    output: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct WpsGuiConverter {
    pub timeout_seconds: u64,
}

impl WpsGuiConverter {
    pub fn new(timeout_seconds: u64) -> Self {
        Self { timeout_seconds }
    }
}

impl OfdEngine for WpsGuiConverter {
    fn convert(&self, input: &Path, output: &Path) -> Result<EngineOutput, Ofd2PdfError> {
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (input, output);
            return Err(Ofd2PdfError::WpsGuiFailed(
                "JXA WPS GUI print fallback is only supported on macOS".to_string(),
            ));
        }

        #[cfg(target_os = "macos")]
        {
            let abs_out = abs_path(output);
            let target_dir = abs_out.parent().unwrap_or_else(|| Path::new("."));
            fs::create_dir_all(target_dir)?;

            let modern = modern_intermediate_pdf_path(input, Some(target_dir));
            let colonized = intermediate_pdf_path(input);

            let recovered = [&modern, &colonized]
                .into_iter()
                .find(|cand| cand.exists() && validate_pdf(cand).valid)
                .cloned();

            let (produced_path, ui_status) = if let Some(path) = recovered {
                (path, "recovered-intermediate".to_string())
            } else {
                let mut script_file = Builder::new()
                    .prefix("ofd2pdf-wps-print-")
                    .suffix(".jxa.js")
                    .tempfile()?;
                script_file.write_all(EMBEDDED_JXA_SCRIPT.as_bytes())?;
                script_file.flush()?;

                let out = Command::new("/usr/bin/osascript")
                    .arg("-l")
                    .arg("JavaScript")
                    .arg(script_file.path())
                    .arg(input)
                    .arg(&modern)
                    .arg(&colonized)
                    .arg(self.timeout_seconds.to_string())
                    .output()
                    .map_err(|e| Ofd2PdfError::WpsGuiFailed(format!("osascript failed: {e}")))?;

                if !out.status.success() {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Err(Ofd2PdfError::WpsGuiFailed(format!(
                        "osascript exited with {}: {}",
                        out.status,
                        stderr.trim()
                    )));
                }

                let stdout = String::from_utf8_lossy(&out.stdout);
                let parsed: JxaPrintResult = serde_json::from_str(stdout.trim()).map_err(|e| {
                    Ofd2PdfError::WpsGuiFailed(format!("Invalid JXA JSON output: {e} ({stdout})"))
                })?;
                (parsed.output.unwrap_or(modern), parsed.status)
            };

            let validation = validate_pdf(&produced_path);
            if !validation.valid {
                return Err(Ofd2PdfError::WpsGuiFailed(format!(
                    "WPS GUI did not create a valid PDF: {} ({})",
                    produced_path.display(),
                    validation.reason.unwrap_or_default()
                )));
            }

            promote_file_exclusive(&produced_path, &abs_out)?;
            Ok(EngineOutput {
                engine_used: "wps-gui".to_string(),
                used_staging: false,
                fallback_used: false,
                fallback_reason: Some(format!("ui_status={ui_status}")),
                embed_result: None,
                font_gate: None,
                elapsed_ms: 0,
                output: Some(abs_out),
                size: Some(validation.size),
            })
        }
    }
}
