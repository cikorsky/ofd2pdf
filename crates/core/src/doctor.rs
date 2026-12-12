use std::path::PathBuf;

use serde::Serialize;

use crate::engine::wpscli::default_wpscli_path;
use crate::font_embed::{check_fonts, FontCheckReport};

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DoctorReport {
    pub ok: bool,
    pub checks: Vec<DoctorCheck>,
    pub font_status: FontCheckReport,
}

pub fn run_doctor(font_dirs: &[PathBuf]) -> DoctorReport {
    let mut checks = Vec::new();

    let is_macos = cfg!(target_os = "macos");
    checks.push(DoctorCheck {
        name: "platform".to_string(),
        ok: is_macos,
        detail: std::env::consts::OS.to_string(),
        hint: if is_macos {
            None
        } else {
            Some("macOS release currently requires macOS with WPS Office installed.".to_string())
        },
    });

    let wpscli = default_wpscli_path();
    let wps_ok = wpscli.is_file();
    checks.push(DoctorCheck {
        name: "wpscli".to_string(),
        ok: wps_ok,
        detail: if wps_ok {
            wpscli.display().to_string()
        } else {
            format!("not found at {}", wpscli.display())
        },
        hint: if wps_ok {
            None
        } else {
            Some("Install WPS Office for Mac or set OFD2PDF_WPSCLI.".to_string())
        },
    });

    checks.push(DoctorCheck {
        name: "rust-core".to_string(),
        ok: true,
        detail: "built-in (zero Python / Node.js / Poppler dependencies)".to_string(),
        hint: None,
    });

    let font_status = check_fonts(font_dirs);
    let ok = checks.iter().all(|c| c.ok);
    DoctorReport {
        ok,
        checks,
        font_status,
    }
}
