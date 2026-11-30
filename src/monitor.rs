use crate::error::{Result, TesseractError};
use crate::shim::tess_api;
use std::os::raw::{c_int, c_void};
use std::sync::{Arc, Mutex};

pub struct TessMonitor {
    handle: Arc<Mutex<*mut c_void>>,
}

unsafe impl Send for TessMonitor {}
unsafe impl Sync for TessMonitor {}

impl TessMonitor {
    /// Creates a new instance of the TessMonitor.
    ///
    /// # Returns
    ///
    /// Returns the new instance of the TessMonitor.
    ///
    /// # Panics
    ///
    /// Panics if Tesseract throws a C++ exception while creating the monitor,
    /// which it only does when it runs out of memory.
    pub fn new() -> Self {
        let handle = unsafe { TessMonitorCreate() }
            .unwrap_or_else(|e| panic!("Failed to create the Tesseract monitor: {}", e));
        TessMonitor {
            handle: Arc::new(Mutex::new(handle)),
        }
    }

    /// Sets the deadline for the monitor.
    ///
    /// # Arguments
    ///
    /// * `deadline` - Deadline in milliseconds.
    pub fn set_deadline(&self, deadline: i32) -> Result<()> {
        let handle = self
            .handle
            .lock()
            .map_err(|_| TesseractError::MutexLockError)?;
        unsafe { TessMonitorSetDeadlineMSecs(*handle, deadline)? };
        Ok(())
    }

    /// Gets the progress of the monitor.
    ///
    /// # Returns
    ///
    /// Returns the progress as an `i32`.
    pub fn get_progress(&self) -> Result<i32> {
        let handle = self
            .handle
            .lock()
            .map_err(|_| TesseractError::MutexLockError)?;
        Ok(unsafe { TessMonitorGetProgress(*handle)? })
    }
}

impl Drop for TessMonitor {
    fn drop(&mut self) {
        if let Ok(handle) = self.handle.lock() {
            // An exception cannot be reported from here.
            let _ = unsafe { TessMonitorDelete(*handle) };
        }
    }
}

#[cfg(any(feature = "bundled", feature = "use-system-tesseract"))]
tess_api! {
    pub fn TessMonitorCreate() -> *mut c_void;
    pub fn TessMonitorDelete(monitor: *mut c_void);
    pub fn TessMonitorSetDeadlineMSecs(monitor: *mut c_void, deadline: c_int);
    pub fn TessMonitorGetProgress(monitor: *mut c_void) -> c_int;
}
