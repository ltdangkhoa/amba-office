//! macOS keeps memory that a program has freed, for the case that it is needed again. Large files take
//! and free a lot of it.

/// Lets macOS take back the memory of closed files at once. Call it first in `main`: the system reads
/// the setting (`MallocSpaceEfficient`) only when a program starts, so the app is started once more, in
/// the same process, with the same arguments. On other systems it does nothing.
///
/// Twenty workbooks opened one after another left an app at 1,440 MB without it and at 100 MB with it, and
/// opened as fast.
///
/// An app that sets the variable itself, to any value, is left as it is.
pub fn lean_memory() {
    #[cfg(target_os = "macos")]
    macos::start_again();
}

#[cfg(target_os = "macos")]
mod macos {
    use std::env;
    use std::os::unix::process::CommandExt;
    use std::process::Command;

    const SETTING: &str = "MallocSpaceEfficient";
    /// Set for the second start, which then never leads to a third.
    const TRIED: &str = "AMBA_OFFICE_LEAN_MEMORY";

    pub fn start_again() {
        if !wanted(env::var_os(SETTING).is_some(), env::var_os(TRIED).is_some()) {
            return;
        }
        let Ok(program) = env::current_exe() else {
            return;
        };
        let mut args = env::args_os();
        let name = args.next().unwrap_or_else(|| program.clone().into());
        // Comes back only when it fails: the app then runs as it would have.
        let error = Command::new(program)
            .arg0(name)
            .args(args)
            .env(SETTING, "1")
            .env(TRIED, "1")
            .exec();
        tracing::warn!("the app keeps the memory of closed files: {error}");
    }

    pub fn wanted(set: bool, tried: bool) -> bool {
        !set && !tried
    }

    #[test]
    fn an_app_starts_again_once_at_most() {
        assert!(wanted(false, false));
        assert!(!wanted(true, false));
        assert!(!wanted(false, true));
        assert!(!wanted(true, true));
    }
}
