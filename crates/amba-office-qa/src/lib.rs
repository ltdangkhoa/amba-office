#![cfg(debug_assertions)]
//! Host side of the QA harness: what every app with the `amba-office` editors shares.
//!
//! The first line empties the crate in a release build. In a debug build every command refuses
//! unless [`enabled`] is on (`AMBA_DEV_ISOLATED=1` and `AMBA_QA=1`) and `HOME` is a scratch
//! `amba-qa-*` folder, so a run never sees the user's own files.
//!
//! An app registers the commands of [`commands`] and [`perf`], calls [`override_dev_url`] and the
//! three functions of [`window`] while it starts, and writes its own `qa_fixture`, `qa_finish` and
//! `qa_memory` from [`fixtures::write`], [`finish`] and [`perf::MemReport`]. Its `qa_zip_part` calls
//! [`package::part_text`] with its own reader of binary workbooks, its `qa_office_check` calls
//! [`office_check::check`] with its own verifier, and its `qa_xlsx_readers` and `qa_xlsb_readers`
//! call [`readers`] with the converter of the machine, if there is one.

pub mod commands;
pub mod fixtures;
pub mod input_method;
#[rustfmt::skip]
pub mod office_check;
pub mod package;
pub mod perf;
pub mod readers;
// Moved from the app unchanged, line breaks included.
#[cfg(target_os = "macos")]
#[rustfmt::skip]
mod snapshot;
#[rustfmt::skip]
pub mod window;

use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use tauri::AppHandle;

/// Name prefix of the scratch folders a run gets (`$TMPDIR/amba-qa-*`, see `runner/run.mjs`).
pub const QA_SCRATCH_PREFIX: &str = "amba-qa-";

/// The exit code that asks the runner for the one relaunch [`commands::qa_relaunch`] allowed.
pub const RELAUNCH_EXIT: i32 = 86;

/// QA mode: a debug build (this crate is empty otherwise) launched with `AMBA_DEV_ISOLATED=1`
/// and `AMBA_QA=1`.
pub fn enabled() -> bool {
    let on = |name: &str| std::env::var(name).as_deref() == Ok("1");
    on("AMBA_DEV_ISOLATED") && on("AMBA_QA")
}

/// True for an absolute path without `..` that lies inside a QA scratch folder: one of its folder
/// names starts with [`QA_SCRATCH_PREFIX`].
pub fn is_qa_scratch(path: &Path) -> bool {
    let scratch = |c: Component| match c {
        Component::Normal(name) => name
            .to_str()
            .is_some_and(|n| n.starts_with(QA_SCRATCH_PREFIX)),
        _ => false,
    };
    path.is_absolute()
        && !path.components().any(|c| matches!(c, Component::ParentDir))
        && path.components().any(scratch)
}

/// What the runner needs to start: the scenario and the run's scratch folders.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QaConfig {
    pub scenario: String,
    /// Report folder: screenshots and `report.json`.
    pub out_dir: String,
    /// Scratch folder for the test projects and fixtures.
    pub work_dir: String,
    /// 1, or 2 after the relaunch of a scenario that ends the app on purpose.
    pub phase: u32,
}

/// An error of the harness itself.
pub fn refuse<T>(why: &str) -> Result<T, String> {
    Err(format!("qa: {why}"))
}

/// The QA folders, when QA mode is on and isolated; an error otherwise.
pub fn config() -> Result<QaConfig, String> {
    if !enabled() {
        return refuse("not in QA mode (debug build with AMBA_DEV_ISOLATED=1 and AMBA_QA=1)");
    }
    let scratch = |p: &str| is_qa_scratch(Path::new(p));
    if !std::env::var("HOME").is_ok_and(|h| scratch(&h)) {
        return refuse("HOME must point at a scratch amba-qa-* folder");
    }
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let (Some(scenario), Some(out_dir), Some(work_dir)) = (
        var("AMBA_QA_SCENARIO"),
        var("AMBA_QA_OUT"),
        var("AMBA_QA_WORK"),
    ) else {
        return refuse("AMBA_QA_SCENARIO, AMBA_QA_OUT and AMBA_QA_WORK are required");
    };
    if !scratch(&work_dir) {
        return refuse("AMBA_QA_WORK must be a scratch amba-qa-* folder");
    }
    let Ok(phase) = var("AMBA_QA_PHASE").map_or(Ok(1), |v| v.parse::<u32>()) else {
        return refuse("AMBA_QA_PHASE must be a number");
    };
    Ok(QaConfig {
        scenario,
        out_dir,
        work_dir,
        phase,
    })
}

/// `path` resolved inside `root` (no `..`, absolute or relative to `root`).
pub fn inside(root: &str, path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return refuse("path must not contain ..");
    }
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        Path::new(root).join(p)
    };
    if !full.starts_with(root) {
        return refuse(&format!("{} is outside {root}", full.display()));
    }
    Ok(full)
}

/// Safe file name for a screenshot (`01-open`, letters, digits, `-`, `_`).
pub fn shot_name(name: &str) -> Result<String, String> {
    let plain = |c: &char| c.is_ascii_alphanumeric() || *c == '-' || *c == '_';
    let n: String = name.chars().filter(plain).take(80).collect();
    if n.is_empty() {
        return refuse("empty screenshot name");
    }
    Ok(n)
}

/// Startup hook: in QA mode the frontend comes from the QA Vite server instead of the app's own
/// dev server. An URL on one of `forbidden_ports` (the user's dev server) ends the app.
pub fn override_dev_url<R: tauri::Runtime>(ctx: &mut tauri::Context<R>, forbidden_ports: &[u16]) {
    if !enabled() {
        return;
    }
    let url = std::env::var("AMBA_QA_DEV_URL")
        .ok()
        .and_then(|u| u.parse::<tauri::Url>().ok());
    let Some(url) = url else {
        tracing::error!(
            "AMBA_QA=1 without a valid AMBA_QA_DEV_URL; keeping the configured dev URL"
        );
        return;
    };
    if let Some(port) = url
        .port_or_known_default()
        .filter(|p| forbidden_ports.contains(p))
    {
        tracing::error!("AMBA_QA_DEV_URL must not be the user's dev server port {port}");
        std::process::exit(2);
    }
    ctx.config_mut().build.dev_url = Some(url);
}

/// Writes `name` into the report folder.
fn write_report(cfg: &QaConfig, name: &str, report: &Value) -> Result<(), String> {
    std::fs::create_dir_all(&cfg.out_dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(report).map_err(|e| e.to_string())?;
    std::fs::write(Path::new(&cfg.out_dir).join(name), text).map_err(|e| e.to_string())
}

/// The shared part of an app's `qa_finish`: writes `report.json` and quits the app with `code`.
pub fn finish(app: &AppHandle, report: &Value, code: i32) -> Result<(), String> {
    write_report(&config()?, "report.json", report)?;
    let handle = app.clone();
    // Let the IPC answer reach the page before the process ends.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        handle.exit(code);
    });
    Ok(())
}

/// Keeps the steps so far as `report-1.json`, which allows one relaunch; refused after it.
fn allow_relaunch(cfg: &QaConfig, report: &Value) -> Result<(), String> {
    if cfg.phase != 1 {
        return refuse("the app was relaunched already");
    }
    write_report(cfg, "report-1.json", report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_work_folder() {
        let root = "/tmp/amba-qa-x/work";
        assert!(inside(root, "p/BCTC.xlsx")
            .unwrap()
            .ends_with("p/BCTC.xlsx"));
        assert!(inside(root, "/tmp/amba-qa-x/work/a.xlsx").is_ok());
        assert!(inside(root, "../home/.app/app.db").is_err());
        assert!(inside(root, "/home/someone/a.xlsx").is_err());
    }

    #[test]
    fn screenshot_names_are_plain_file_names() {
        assert_eq!(shot_name("01-open/../x").unwrap(), "01-openx");
        assert!(shot_name("../").is_err());
    }

    #[test]
    fn commands_refuse_outside_qa_mode() {
        // Tests never run with AMBA_QA=1.
        assert!(config().is_err());
    }

    #[test]
    fn a_run_is_relaunched_once() {
        let out = std::env::temp_dir().join(format!("amba-qa-relaunch-{}", std::process::id()));
        let cfg = |phase| QaConfig {
            scenario: "x".into(),
            out_dir: out.to_string_lossy().into_owned(),
            work_dir: String::new(),
            phase,
        };
        let report = serde_json::json!({ "steps": [] });
        let kept = out.join("report-1.json");
        assert!(allow_relaunch(&cfg(2), &report).is_err());
        assert!(!kept.exists());
        allow_relaunch(&cfg(1), &report).unwrap();
        let text = std::fs::read_to_string(&kept).unwrap();
        let _ = std::fs::remove_dir_all(&out);
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), report);
    }
}
