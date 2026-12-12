use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::discover::abs_path;
use crate::error::Ofd2PdfError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PdfValidation {
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub size: u64,
}

fn is_cross_device_error(err: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        err.raw_os_error() == Some(18) // EXDEV
    }
    #[cfg(windows)]
    {
        err.raw_os_error() == Some(17) // ERROR_NOT_SAME_DEVICE
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = err;
        false
    }
}

/// 不可覆盖地把临时文件原子提升为最终目标文件：
/// - 同文件系统使用 hard_link + remove_file（目标已存在时返回 TargetExistsConflict，绝不覆盖）；
/// - 跨文件系统（EXDEV）时复制到目标同目录临时名后再 hard_link + remove_file。
pub fn promote_file_exclusive(temp_file: &Path, output: &Path) -> Result<(), Ofd2PdfError> {
    let abs_temp = abs_path(temp_file);
    let abs_out = abs_path(output);
    if let Some(parent) = abs_out.parent() {
        fs::create_dir_all(parent)?;
    }

    match fs::hard_link(&abs_temp, &abs_out) {
        Ok(()) => {
            let _ = fs::remove_file(&abs_temp);
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(Ofd2PdfError::TargetExistsConflict(abs_out))
        }
        Err(err) if is_cross_device_error(&err) => {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let out_name = abs_out
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("output.pdf");
            let staging = abs_out
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join(format!(
                    ".{out_name}.__promoting_{}_{}",
                    std::process::id(),
                    nanos
                ));

            fs::copy(&abs_temp, &staging)?;
            if let Err(link_err) = fs::hard_link(&staging, &abs_out) {
                let _ = fs::remove_file(&staging);
                if link_err.kind() == std::io::ErrorKind::AlreadyExists {
                    return Err(Ofd2PdfError::TargetExistsConflict(abs_out));
                }
                return Err(Ofd2PdfError::Io(link_err));
            }
            let _ = fs::remove_file(&staging);
            let _ = fs::remove_file(&abs_temp);
            Ok(())
        }
        Err(err) => Err(Ofd2PdfError::Io(err)),
    }
}

pub fn validate_pdf(file: &Path) -> PdfValidation {
    let Ok(meta) = fs::metadata(file) else {
        return PdfValidation {
            valid: false,
            reason: Some("missing-file".to_string()),
            size: 0,
        };
    };
    let size = meta.len();
    let Ok(mut f) = File::open(file) else {
        return PdfValidation {
            valid: false,
            reason: Some("unreadable-file".to_string()),
            size,
        };
    };
    let mut header = [0u8; 5];
    if f.read_exact(&mut header).is_err() || &header != b"%PDF-" {
        return PdfValidation {
            valid: false,
            reason: Some("missing-pdf-header".to_string()),
            size,
        };
    }
    PdfValidation {
        valid: true,
        reason: None,
        size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn promote_exclusive_succeeds_and_removes_temp() {
        let dir = tempdir().unwrap();
        let tmp = dir.path().join("temp.pdf");
        let out = dir.path().join("final.pdf");
        fs::write(&tmp, "%PDF-1.7\nok").unwrap();

        promote_file_exclusive(&tmp, &out).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), "%PDF-1.7\nok");
        assert!(!tmp.exists());
    }

    #[test]
    fn promote_exclusive_refuses_to_overwrite_existing_target() {
        let dir = tempdir().unwrap();
        let tmp = dir.path().join("temp.pdf");
        let out = dir.path().join("final.pdf");
        fs::write(&tmp, "%PDF-new").unwrap();
        fs::write(&out, "%PDF-existing").unwrap();

        let err = promote_file_exclusive(&tmp, &out).unwrap_err();
        assert!(err.is_eexist());
        assert_eq!(fs::read_to_string(&tmp).unwrap(), "%PDF-new");
        assert_eq!(fs::read_to_string(&out).unwrap(), "%PDF-existing");
    }

    #[test]
    fn validate_pdf_checks_magic_header() {
        let dir = tempdir().unwrap();
        let good = dir.path().join("good.pdf");
        let bad = dir.path().join("bad.pdf");
        fs::write(&good, "%PDF-1.7\npayload").unwrap();
        fs::write(&bad, "not a pdf").unwrap();

        let ok = validate_pdf(&good);
        assert!(ok.valid);
        assert_eq!(ok.size, 16);

        let fail = validate_pdf(&bad);
        assert!(!fail.valid);
        assert_eq!(fail.reason.as_deref(), Some("missing-pdf-header"));

        let missing = validate_pdf(&dir.path().join("nope.pdf"));
        assert!(!missing.valid);
        assert_eq!(missing.reason.as_deref(), Some("missing-file"));
    }
}
