use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use crate::discover::{Job, JobAction};
use crate::engine::EngineOutput;
use crate::error::Ofd2PdfError;
use crate::promote::{validate_pdf, PdfValidation};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum JobStatus {
    Success,
    Failed,
    Skipped,
    DryRun,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobResult {
    pub input: PathBuf,
    pub output: PathBuf,
    pub status: JobStatus,
    pub attempts: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub validation: Option<PdfValidation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attempt_errors: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<EngineOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn remove_generated_file(job: &Job) {
    if job.reason != "target-missing" {
        return;
    }
    let _ = fs::remove_file(&job.output);
}

pub fn run_jobs<F, C>(
    jobs: &[Job],
    dry_run: bool,
    max_attempts: usize,
    convert: F,
    on_result: C,
) -> Vec<JobResult>
where
    F: FnMut(&std::path::Path, &std::path::Path) -> Result<EngineOutput, Ofd2PdfError>,
    C: FnMut(&JobResult),
{
    run_jobs_cancellable(jobs, dry_run, max_attempts, None, convert, on_result)
}

pub fn run_jobs_cancellable<F, C>(
    jobs: &[Job],
    dry_run: bool,
    max_attempts: usize,
    cancel: Option<&AtomicBool>,
    mut convert: F,
    mut on_result: C,
) -> Vec<JobResult>
where
    F: FnMut(&std::path::Path, &std::path::Path) -> Result<EngineOutput, Ofd2PdfError>,
    C: FnMut(&JobResult),
{
    let attempts_limit = max_attempts.max(1);
    let mut results = Vec::with_capacity(jobs.len());

    for job in jobs {
        if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
            break;
        }
        let result = if job.action == JobAction::Skip {
            JobResult {
                input: job.input.clone(),
                output: job.output.clone(),
                status: JobStatus::Skipped,
                attempts: 0,
                reason: Some(job.reason.clone()),
                validation: None,
                attempt_errors: Vec::new(),
                details: None,
                error: None,
            }
        } else if dry_run {
            JobResult {
                input: job.input.clone(),
                output: job.output.clone(),
                status: JobStatus::DryRun,
                attempts: 0,
                reason: Some(job.reason.clone()),
                validation: None,
                attempt_errors: Vec::new(),
                details: None,
                error: None,
            }
        } else {
            let mut validation = PdfValidation {
                valid: false,
                reason: Some("not-attempted".to_string()),
                size: 0,
            };
            let mut last_error: Option<String> = None;
            let mut details: Option<EngineOutput> = None;
            let mut actual_attempts = 0usize;
            let mut attempt_errors = Vec::new();
            let mut success_result: Option<JobResult> = None;

            for attempt in 1..=attempts_limit {
                actual_attempts = attempt;
                match convert(&job.input, &job.output) {
                    Ok(out) => {
                        details = Some(out);
                        last_error = None;
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        last_error = Some(msg.clone());
                        attempt_errors.push(msg);

                        if err.is_eexist() || !err.is_retryable() {
                            validation = PdfValidation {
                                valid: false,
                                reason: Some(err.non_retryable_reason().to_string()),
                                size: 0,
                            };
                            break;
                        }
                    }
                }

                validation = validate_pdf(&job.output);
                if validation.valid {
                    success_result = Some(JobResult {
                        input: job.input.clone(),
                        output: job.output.clone(),
                        status: JobStatus::Success,
                        attempts: attempt,
                        reason: None,
                        validation: Some(validation.clone()),
                        attempt_errors: attempt_errors.clone(),
                        details: details.clone(),
                        error: None,
                    });
                    break;
                }

                if attempt < attempts_limit {
                    remove_generated_file(job);
                }
            }

            success_result.unwrap_or(JobResult {
                input: job.input.clone(),
                output: job.output.clone(),
                status: JobStatus::Failed,
                attempts: actual_attempts,
                reason: None,
                validation: Some(validation),
                attempt_errors,
                details,
                error: last_error,
            })
        };

        on_result(&result);
        results.push(result);
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_job(input: PathBuf, output: PathBuf) -> Job {
        Job {
            input,
            output,
            action: JobAction::Convert,
            reason: "target-missing".to_string(),
        }
    }

    #[test]
    fn eexist_halts_immediately_without_deleting_or_accepting_existing_pdf() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("conflict.ofd");
        let output = dir.path().join("conflict.pdf");
        fs::write(&input, "ofd").unwrap();
        fs::write(&output, "%PDF-1.7\nexisting").unwrap();

        let mut calls = 0usize;
        let results = run_jobs(
            &[sample_job(input, output.clone())],
            false,
            2,
            |_in, _out| {
                calls += 1;
                Err(Ofd2PdfError::TargetExistsConflict(output.clone()))
            },
            |_| {},
        );

        assert_eq!(calls, 1);
        assert_eq!(results[0].status, JobStatus::Failed);
        assert_eq!(results[0].attempts, 1);
        assert_eq!(
            results[0]
                .validation
                .as_ref()
                .and_then(|v| v.reason.as_deref()),
            Some("target-exists-conflict")
        );
        assert_eq!(fs::read_to_string(&output).unwrap(), "%PDF-1.7\nexisting");
    }

    #[test]
    fn non_retryable_error_halts_after_first_attempt() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("auth.ofd");
        let output = dir.path().join("auth.pdf");
        fs::write(&input, "ofd").unwrap();

        let mut calls = 0usize;
        let results = run_jobs(
            &[sample_job(input, output)],
            false,
            2,
            |_in, _out| {
                calls += 1;
                Err(Ofd2PdfError::WpsNotSignedIn("code=100".to_string()))
            },
            |_| {},
        );

        assert_eq!(calls, 1);
        assert_eq!(results[0].status, JobStatus::Failed);
        assert_eq!(results[0].attempts, 1);
        assert_eq!(
            results[0]
                .validation
                .as_ref()
                .and_then(|v| v.reason.as_deref()),
            Some("WPS_NOT_SIGNED_IN")
        );
    }

    #[test]
    fn retries_once_when_first_output_invalid_and_succeeds_on_second() {
        let dir = tempdir().unwrap();
        let input = dir.path().join("retry.ofd");
        let output = dir.path().join("retry.pdf");
        fs::write(&input, "ofd").unwrap();

        let mut calls = 0usize;
        let results = run_jobs(
            &[sample_job(input, output)],
            false,
            2,
            |_in, out| {
                calls += 1;
                if calls == 1 {
                    fs::write(out, "corrupt").unwrap();
                } else {
                    fs::write(out, "%PDF-1.7\nok").unwrap();
                }
                Ok(EngineOutput::default())
            },
            |_| {},
        );

        assert_eq!(calls, 2);
        assert_eq!(results[0].status, JobStatus::Success);
        assert_eq!(results[0].attempts, 2);
    }

    #[test]
    fn cancellable_runner_stops_queue_when_cancel_flag_is_set() {
        let dir = tempdir().unwrap();
        let in1 = dir.path().join("one.ofd");
        let out1 = dir.path().join("one.pdf");
        let in2 = dir.path().join("two.ofd");
        let out2 = dir.path().join("two.pdf");
        fs::write(&in1, "ofd").unwrap();
        fs::write(&in2, "ofd").unwrap();

        let cancel = AtomicBool::new(false);
        let mut calls = 0usize;
        let results = run_jobs_cancellable(
            &[sample_job(in1, out1), sample_job(in2, out2)],
            false,
            2,
            Some(&cancel),
            |_in, out| {
                calls += 1;
                fs::write(out, "%PDF-1.7\nok").unwrap();
                cancel.store(true, Ordering::SeqCst);
                Ok(EngineOutput::default())
            },
            |_| {},
        );

        assert_eq!(calls, 1);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].status, JobStatus::Success);
    }
}
