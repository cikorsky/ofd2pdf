pub mod wps_gui;
pub mod wps_win;
pub mod wpscli;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::Ofd2PdfError;
use crate::font_embed::{
    evaluate_font_gate, inspect_pdf_fonts, process_pdf, EmbedFontsResult, FontGateReport,
};
use crate::promote::promote_file_exclusive;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConvertMode {
    #[default]
    Hybrid,
    Cli,
    Gui,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineOutput {
    pub engine_used: String,
    pub used_staging: bool,
    pub fallback_used: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embed_result: Option<EmbedFontsResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_gate: Option<FontGateReport>,
    pub elapsed_ms: u128,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

pub trait OfdEngine: Send + Sync {
    fn convert(&self, input: &Path, output: &Path) -> Result<EngineOutput, Ofd2PdfError>;
}

#[derive(Debug, Clone)]
pub struct HybridConfig {
    pub mode: ConvertMode,
    pub timeout_seconds: u64,
    pub fallback: bool,
    pub embed_fonts: bool,
    pub font_dirs: Vec<PathBuf>,
}

impl Default for HybridConfig {
    fn default() -> Self {
        Self {
            mode: ConvertMode::Hybrid,
            timeout_seconds: 120,
            fallback: true,
            embed_fonts: true,
            font_dirs: Vec::new(),
        }
    }
}

pub struct HybridConverter {
    config: HybridConfig,
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    cli_engine: wpscli::WpsCliConverter,
    #[cfg_attr(target_os = "windows", allow(dead_code))]
    gui_engine: wps_gui::WpsGuiConverter,
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    win_engine: wps_win::WinWpsConverter,
}

impl HybridConverter {
    pub fn new(config: HybridConfig) -> Self {
        let cli_engine = wpscli::WpsCliConverter::new(config.timeout_seconds);
        let gui_engine = wps_gui::WpsGuiConverter::new(config.timeout_seconds);
        let win_engine = wps_win::WinWpsConverter::new(config.timeout_seconds);
        Self {
            config,
            cli_engine,
            gui_engine,
            win_engine,
        }
    }

    fn run_primary_cli(
        &self,
        input: &Path,
        temp_pdf: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<EngineOutput, Ofd2PdfError> {
        #[cfg(target_os = "windows")]
        {
            self.win_engine
                .convert_cli_with_cancel(input, temp_pdf, cancel)
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.cli_engine.convert_with_cancel(input, temp_pdf, cancel)
        }
    }

    fn run_gui_fallback(
        &self,
        input: &Path,
        output: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<EngineOutput, Ofd2PdfError> {
        #[cfg(target_os = "windows")]
        {
            self.win_engine
                .convert_com_with_cancel(input, output, cancel)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = cancel;
            self.gui_engine.convert(input, output)
        }
    }

    pub fn convert_with_cancel(
        &self,
        input: &Path,
        output: &Path,
        cancel: Option<&AtomicBool>,
    ) -> Result<EngineOutput, Ofd2PdfError> {
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            return Err(Ofd2PdfError::Cancelled);
        }
        if self.config.mode == ConvertMode::Gui {
            return self.run_gui_fallback(input, output, cancel);
        }

        let abs_out = crate::discover::abs_path(output);
        let out_dir = abs_out.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(out_dir)?;

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let out_name = abs_out
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("output.pdf");
        let temp_pdf = out_dir.join(format!(
            ".{out_name}.__work_{}_{}.pdf",
            std::process::id(),
            nanos
        ));

        let started = Instant::now();
        let cli_attempt = (|| -> Result<EngineOutput, Ofd2PdfError> {
            let cli_res = self.run_primary_cli(input, &temp_pdf, cancel)?;
            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                return Err(Ofd2PdfError::Cancelled);
            }
            let embed_res = if self.config.embed_fonts {
                Some(process_pdf(&temp_pdf, &temp_pdf, &self.config.font_dirs)?)
            } else {
                None
            };

            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                return Err(Ofd2PdfError::Cancelled);
            }
            let font_rows = inspect_pdf_fonts(&temp_pdf)?;
            let font_gate = evaluate_font_gate(&font_rows, embed_res.as_ref());

            if !font_gate.gate_passed
                && self.config.mode == ConvertMode::Hybrid
                && self.config.fallback
            {
                let _ = fs::remove_file(&temp_pdf);
                if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                    return Err(Ofd2PdfError::Cancelled);
                }
                let mut gui_res = self.run_gui_fallback(input, &abs_out, cancel)?;
                if !cfg!(target_os = "windows") {
                    gui_res.engine_used = "wps-gui".to_string();
                }
                gui_res.fallback_used = true;
                gui_res.fallback_reason = Some(font_gate.reasons.join("; "));
                gui_res.font_gate = Some(font_gate);
                gui_res.elapsed_ms = started.elapsed().as_millis();
                return Ok(gui_res);
            }

            promote_file_exclusive(&temp_pdf, &abs_out)?;
            let size = fs::metadata(&abs_out).ok().map(|m| m.len());
            Ok(EngineOutput {
                engine_used: "wpscli".to_string(),
                used_staging: cli_res.used_staging,
                fallback_used: false,
                fallback_reason: None,
                embed_result: embed_res,
                font_gate: Some(font_gate),
                elapsed_ms: started.elapsed().as_millis(),
                output: Some(abs_out.clone()),
                size: size.or(cli_res.size),
            })
        })();

        match cli_attempt {
            Ok(res) => Ok(res),
            Err(err) => {
                let _ = fs::remove_file(&temp_pdf);
                if self.config.mode == ConvertMode::Hybrid
                    && self.config.fallback
                    && !err.is_eexist()
                    && !matches!(
                        err,
                        Ofd2PdfError::WpsNotSignedIn(_) | Ofd2PdfError::Cancelled
                    )
                {
                    let mut gui_res = self.run_gui_fallback(input, &abs_out, cancel)?;
                    if !cfg!(target_os = "windows") {
                        gui_res.engine_used = "wps-gui".to_string();
                    }
                    gui_res.fallback_used = true;
                    gui_res.fallback_reason = Some(err.to_string());
                    gui_res.elapsed_ms = started.elapsed().as_millis();
                    return Ok(gui_res);
                }
                Err(err)
            }
        }
    }
}

impl OfdEngine for HybridConverter {
    fn convert(&self, input: &Path, output: &Path) -> Result<EngineOutput, Ofd2PdfError> {
        self.convert_with_cancel(input, output, None)
    }
}
