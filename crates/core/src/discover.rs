use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::error::Ofd2PdfError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum JobAction {
    Convert,
    Skip,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Job {
    pub input: PathBuf,
    pub output: PathBuf,
    pub action: JobAction,
    pub reason: String,
}

pub fn has_ofd_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("ofd"))
        .unwrap_or(false)
}

pub fn discover_ofd_files(source: &Path, recursive: bool) -> Result<Vec<PathBuf>, Ofd2PdfError> {
    let meta = fs::metadata(source).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Ofd2PdfError::InvalidInput(format!("Source path does not exist: {}", source.display()))
        } else {
            Ofd2PdfError::Io(e)
        }
    })?;

    let abs_source = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    if meta.is_file() {
        if !has_ofd_extension(&abs_source) {
            return Err(Ofd2PdfError::InvalidInput(format!(
                "Input file is not an OFD document: {}",
                source.display()
            )));
        }
        return Ok(vec![abs_source]);
    }
    if !meta.is_dir() {
        return Err(Ofd2PdfError::InvalidInput(format!(
            "Source must be a file or directory: {}",
            source.display()
        )));
    }

    let mut results = Vec::new();
    walk_dir(&abs_source, recursive, &mut results)?;
    results.sort();
    Ok(results)
}

fn walk_dir(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> Result<(), Ofd2PdfError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            if recursive {
                walk_dir(&path, recursive, out)?;
            }
        } else if file_type.is_file() && has_ofd_extension(&path) {
            out.push(path);
        }
    }
    Ok(())
}

pub fn target_pdf_path(
    input: &Path,
    output_dir: Option<&Path>,
    source_root: Option<&Path>,
) -> Result<PathBuf, Ofd2PdfError> {
    if !has_ofd_extension(input) {
        return Err(Ofd2PdfError::InvalidInput(format!(
            "Not an OFD file: {}",
            input.display()
        )));
    }
    let file_name = input.file_name().and_then(|s| s.to_str()).ok_or_else(|| {
        Ofd2PdfError::InvalidInput(format!("Invalid file name: {}", input.display()))
    })?;
    let stem = &file_name[..file_name.len() - 4];
    let pdf_name = format!("{stem}.pdf");

    let Some(out_dir) = output_dir else {
        let parent = input.parent().unwrap_or_else(|| Path::new("."));
        return Ok(parent.join(pdf_name));
    };

    let abs_out_dir = abs_path(out_dir);
    if let Some(root) = source_root {
        let abs_root = abs_path(root);
        let abs_in_dir = input
            .parent()
            .map(abs_path)
            .unwrap_or_else(|| PathBuf::from("."));
        if let Some(rel) = relative_inside(&abs_in_dir, &abs_root) {
            if !rel.as_os_str().is_empty() {
                return Ok(abs_out_dir.join(rel).join(pdf_name));
            }
        }
    }
    Ok(abs_out_dir.join(pdf_name))
}

pub fn abs_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        normalize_components(path)
    } else if let Ok(cwd) = std::env::current_dir() {
        normalize_components(&cwd.join(path))
    } else {
        path.to_path_buf()
    }
}

fn normalize_components(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn relative_inside(child: &Path, parent: &Path) -> Option<PathBuf> {
    let rel = child.strip_prefix(parent).ok()?;
    Some(rel.to_path_buf())
}

pub fn intermediate_pdf_path(input: &Path) -> PathBuf {
    let abs = abs_path(input);
    let colonized = format!("{}.pdf", abs.to_string_lossy().replace('/', ":"));
    abs.parent()
        .unwrap_or_else(|| Path::new("/"))
        .join(colonized)
}

pub fn modern_intermediate_pdf_path(input: &Path, save_dir: Option<&Path>) -> PathBuf {
    let abs = abs_path(input);
    let dir = save_dir
        .map(abs_path)
        .unwrap_or_else(|| abs.parent().unwrap_or_else(|| Path::new("/")).to_path_buf());
    let base = abs
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output.ofd".to_string());
    dir.join(format!("{base}.pdf"))
}

pub fn intermediate_pdf_paths(input: &Path, save_dir: Option<&Path>) -> Vec<PathBuf> {
    let modern = modern_intermediate_pdf_path(input, save_dir);
    let colonized = intermediate_pdf_path(input);
    if modern == colonized {
        vec![modern]
    } else {
        vec![modern, colonized]
    }
}

pub fn build_plan(
    inputs: &[PathBuf],
    output_dir: Option<&Path>,
    source_root: Option<&Path>,
) -> Result<Vec<Job>, Ofd2PdfError> {
    let mut jobs = Vec::with_capacity(inputs.len());
    for input in inputs {
        let output = target_pdf_path(input, output_dir, source_root)?;
        if output.exists() {
            jobs.push(Job {
                input: input.clone(),
                output,
                action: JobAction::Skip,
                reason: "target-exists".to_string(),
            });
        } else {
            jobs.push(Job {
                input: input.clone(),
                output,
                action: JobAction::Convert,
                reason: "target-missing".to_string(),
            });
        }
    }
    Ok(jobs)
}

pub fn select_jobs(plan: Vec<Job>, limit: Option<usize>) -> Vec<Job> {
    let Some(max_conversions) = limit else {
        return plan;
    };
    let mut selected = 0usize;
    plan.into_iter()
        .filter(|job| {
            if job.action == JobAction::Skip {
                return true;
            }
            if selected >= max_conversions {
                return false;
            }
            selected += 1;
            true
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn discover_top_level_recursive_and_single_file() {
        let dir = tempdir().unwrap();
        let a = dir.path().join("a.ofd");
        let b = dir.path().join("b.OFD");
        let ignore = dir.path().join("ignore.pdf");
        let nested = dir.path().join("nested");
        let hidden = nested.join("hidden.ofd");
        fs::write(&b, "b").unwrap();
        fs::write(&a, "a").unwrap();
        fs::write(&ignore, "pdf").unwrap();
        fs::create_dir_all(&nested).unwrap();
        fs::write(&hidden, "nested").unwrap();

        let top = discover_ofd_files(dir.path(), false).unwrap();
        assert_eq!(top.len(), 2);
        assert!(top[0].ends_with("a.ofd"));
        assert!(top[1].ends_with("b.OFD"));

        let rec = discover_ofd_files(dir.path(), true).unwrap();
        assert_eq!(rec.len(), 3);

        let single = discover_ofd_files(&a, false).unwrap();
        assert_eq!(single.len(), 1);

        assert!(discover_ofd_files(&ignore, false).is_err());
    }

    #[test]
    fn target_path_replaces_suffix_and_keeps_relative_tree() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        assert_eq!(
            target_pdf_path(&root.join("report.ofd.backup.ofd"), None, None).unwrap(),
            abs_path(&root.join("report.ofd.backup.pdf"))
        );
        assert_eq!(
            target_pdf_path(&root.join("report.OFD"), None, None).unwrap(),
            abs_path(&root.join("report.pdf"))
        );
        let in_root = root.join("in");
        let out_root = root.join("out");
        assert_eq!(
            target_pdf_path(
                &in_root.join("sub").join("doc.ofd"),
                Some(&out_root),
                Some(&in_root),
            )
            .unwrap(),
            abs_path(&out_root.join("sub").join("doc.pdf"))
        );
        assert!(target_pdf_path(&root.join("report.pdf"), None, None).is_err());
    }

    #[test]
    fn build_plan_skips_existing_pdf() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("doc.ofd");
        let output = dir.path().join("doc.pdf");
        fs::write(&input, "ofd").unwrap();
        fs::write(&output, "%PDF-existing").unwrap();

        let plan = build_plan(&[input], None, None).unwrap();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].action, JobAction::Skip);
        assert_eq!(plan[0].reason, "target-exists");
    }
}
