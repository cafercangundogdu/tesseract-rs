//! The way into Tesseract's C API.
//!
//! Tesseract is C++, and the functions of its C API let exceptions through.
//! An exception that unwinds into Rust is undefined behaviour. `shim.cpp`
//! therefore wraps every function this crate uses in one that catches the
//! exception, and [`tess_api!`] declares the functions so that a call goes
//! to the wrapper and returns the exception as an error.

use crate::error::{Result, TesseractError};
use std::ffi::CStr;
use std::mem::MaybeUninit;
use std::os::raw::c_char;

/// Size of the buffer a wrapper gets for the description of an exception.
/// A longer description is cut.
pub(crate) const MESSAGE_SIZE: usize = 512;

/// The buffer a wrapper writes the description of an exception to.
///
/// It lives on the stack of the caller for the length of one call. The first
/// byte is zero before the call and stays zero unless the wrapper caught an
/// exception, so the common case costs one byte written and one byte read.
pub(crate) struct Message([MaybeUninit<c_char>; MESSAGE_SIZE]);

impl Message {
    #[inline]
    pub(crate) fn new() -> Self {
        let mut buffer = [MaybeUninit::uninit(); MESSAGE_SIZE];
        buffer[0] = MaybeUninit::new(0);
        Message(buffer)
    }

    #[inline]
    pub(crate) fn as_mut_ptr(&mut self) -> *mut c_char {
        self.0.as_mut_ptr().cast()
    }

    /// `value`, or the exception if the wrapper caught one. In that case
    /// `value` is only the zero or null the wrapper returned in its place.
    ///
    /// Takes `&self` because moving the buffer would copy all of it.
    #[inline]
    pub(crate) fn result<T>(&self, value: T) -> Result<T> {
        // SAFETY: new() initialised the first byte.
        if unsafe { self.0[0].assume_init() } == 0 {
            Ok(value)
        } else {
            Err(self.exception())
        }
    }

    #[cold]
    fn exception(&self) -> TesseractError {
        // SAFETY: the wrapper wrote a string into the buffer and ended it
        // with a NUL.
        let description = unsafe { CStr::from_ptr(self.0.as_ptr().cast()) };
        TesseractError::Exception(description.to_string_lossy().into_owned())
    }
}

/// Declares functions of Tesseract's C API. The syntax is that of the
/// declarations in an `extern "C"` block.
///
/// Calling a function declared here returns a `Result`. It is
/// [`TesseractError::Exception`] when Tesseract threw a C++ exception, and
/// otherwise holds what the C function returned.
///
/// The call goes to `tesseract_rs_<name>` in `shim.cpp`, so every function
/// declared here needs a `WRAP` line there.
macro_rules! tess_api {
    ($(
        $vis:vis fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $(-> $ret:ty)?;
    )*) => {$(
        #[allow(non_snake_case, clippy::too_many_arguments)]
        #[inline]
        $vis unsafe fn $name(
            $($arg: $ty),*
        ) -> $crate::error::Result<$crate::shim::tess_api!(@ret $($ret)?)> {
            extern "C" {
                #[link_name = concat!("tesseract_rs_", stringify!($name))]
                fn wrapper(
                    $($arg: $ty,)*
                    message: *mut ::std::os::raw::c_char,
                    capacity: usize,
                ) $(-> $ret)?;
            }
            let mut message = $crate::shim::Message::new();
            let value = unsafe {
                wrapper($($arg,)* message.as_mut_ptr(), $crate::shim::MESSAGE_SIZE)
            };
            message.result(value)
        }
    )*};
    (@ret) => { () };
    (@ret $ret:ty) => { $ret };
}
pub(crate) use tess_api;
