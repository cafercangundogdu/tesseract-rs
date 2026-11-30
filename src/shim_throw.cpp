// Throws on purpose, for the tests of the shim.
//
// Like the functions of Tesseract's C API, this one is declared extern "C",
// can throw, and is compiled apart from the wrapper that calls it. A wrapper
// that only catches exceptions thrown in its own file would pass a test
// that throws there and still fail with Tesseract. MSVC with /EHsc produces
// such wrappers: it takes extern "C" as a promise not to throw and leaves
// out the handlers around the call.

#include <new>
#include <stdexcept>
#include <string>

extern "C" void tesseract_rs_test_raise(int kind) {
  switch (kind) {
  case 1:
    throw std::runtime_error("thrown on purpose");
  case 2:
    throw 42;
  case 3:
    throw std::bad_alloc();
  case 4:
    // Longer than the buffer for the description.
    throw std::runtime_error(std::string(4096, 'x'));
  default:
    break;
  }
}
