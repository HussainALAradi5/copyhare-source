//! Keeps the PC from falling asleep while transfers run (copyhare-docs: core/integrations/windows/power.md).

/// Keeps the PC awake until it is dropped. The display may still turn off, and the user can still choose Sleep.
#[must_use]
pub fn hold_awake() -> Awake {
    Awake(platform::Request::new())
}

pub struct Awake(#[allow(dead_code)] Option<platform::Request>);

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Power::{
        PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
    };
    use windows_sys::Win32::System::Threading::{
        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
    };

    pub struct Request(HANDLE);

    // SAFETY: a power request belongs to the process; any thread may clear and close it.
    unsafe impl Send for Request {}

    impl Request {
        /// Nothing when Windows refuses: the transfer runs anyway.
        pub fn new() -> Option<Self> {
            let mut reason: Vec<u16> = "Copying files".encode_utf16().chain(Some(0)).collect();
            let context = REASON_CONTEXT {
                Version: 0, // POWER_REQUEST_CONTEXT_VERSION
                Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                Reason: REASON_CONTEXT_0 {
                    SimpleReasonString: reason.as_mut_ptr(),
                },
            };
            // SAFETY: Windows copies the reason, which ends in NUL, before the call returns.
            let handle = unsafe { PowerCreateRequest(&context) };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                tracing::warn!("Windows gave no power request; the PC may fall asleep");
                return None;
            }
            let request = Self(handle);
            // SAFETY: the handle was just created and is closed only in `drop`.
            if unsafe { PowerSetRequest(handle, PowerRequestSystemRequired) } == 0 {
                tracing::warn!("Windows refused the power request; the PC may fall asleep");
                return None;
            }
            Some(request)
        }
    }

    impl Drop for Request {
        fn drop(&mut self) {
            // SAFETY: the handle is ours and not used after this.
            unsafe {
                PowerClearRequest(self.0, PowerRequestSystemRequired);
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub struct Request;

    impl Request {
        pub fn new() -> Option<Self> {
            None
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_accepts_the_request_more_than_once() {
        let first = hold_awake();
        let second = hold_awake();
        assert!(first.0.is_some() && second.0.is_some());
    }
}
