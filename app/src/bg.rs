//! Short-lived background threads that post one message back to the UI thread.

use nana_ui::RuntimeProgramContext;

/// Run `work` on a short-lived background thread and post its message.
/// Blocking I/O, hashing, and signature checks stay off the UI thread.
pub fn background<M: Send + 'static>(
    name: &str,
    ctx: &RuntimeProgramContext<M>,
    work: impl FnOnce() -> M + Send + 'static,
) {
    if let Err(error) = try_background(name, ctx, work) {
        nanatype_diag::report!(crate::diag::BACKGROUND_UNAVAILABLE; "{name}: {error}");
    }
}

pub fn try_background<M: Send + 'static>(
    name: &str,
    ctx: &RuntimeProgramContext<M>,
    work: impl FnOnce() -> M + Send + 'static,
) -> std::io::Result<()> {
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || ctx.dispatch(work()))
        .map(|_| ())
}

/// Run `work`, turning a panic into `Err(failed)`, so the request waiting on
/// a background job still gets an answer.
pub fn caught<T>(failed: &str, work: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|_| failed.to_owned())
}
