//! The library's tokio runtime.

use std::ops::Deref;

/// Owns the runtime. The last handle on the library may go away in one of the runtime's own tasks, such as a refresh
/// that outlived the app's handle, where tokio cannot wait for its threads; there it shuts down without waiting.
pub(crate) struct Runtime(Option<tokio::runtime::Runtime>);

impl Runtime {
    pub fn new() -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("library")
            .enable_all()
            .build()?;
        Ok(Self(Some(runtime)))
    }
}

impl Deref for Runtime {
    type Target = tokio::runtime::Runtime;

    fn deref(&self) -> &Self::Target {
        // Taken only when dropped.
        self.0.as_ref().expect("the runtime")
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take()
            && tokio::runtime::Handle::try_current().is_ok()
        {
            runtime.shutdown_background();
        }
    }
}
