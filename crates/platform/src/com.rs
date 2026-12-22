//! Windows COM apartment RAII initialization guard.

/// RAII guard initializing a multi-threaded COM apartment (`COINIT_MULTITHREADED`)
/// on Windows and balancing `CoUninitialize` only when this guard initialized it.
pub struct ComGuard {
    #[cfg(windows)]
    should_uninit: bool,
}

impl ComGuard {
    /// Initialize COM as multi-threaded (`COINIT_MULTITHREADED`) on the current
    /// thread. Succeeds without claiming ownership if the thread already entered
    /// an incompatible apartment (`RPC_E_CHANGED_MODE`).
    pub fn init_mta() -> Result<Self, String> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
            use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

            // SAFETY: Initializes COM apartment for the calling thread; paired with
            // `CoUninitialize` in `Drop` when `hr.is_ok()`.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_ok() {
                Ok(Self {
                    should_uninit: true,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                })
            } else {
                Err(windows::core::Error::from(hr).to_string())
            }
        }
        #[cfg(not(windows))]
        {
            Ok(Self {})
        }
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Balanced only when `CoInitializeEx` succeeded on this thread.
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(windows), allow(clippy::drop_non_drop))]
    fn nested_mta_guards_balance_cleanly() {
        let g1 = ComGuard::init_mta().expect("first init");
        let g2 = ComGuard::init_mta().expect("nested init");
        drop(g2);
        drop(g1);
    }
}
