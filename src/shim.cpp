// Wrappers around Tesseract's C API that catch C++ exceptions.
//
// The functions in capi.h are thin wrappers over C++ code and let exceptions
// through. An exception that unwinds into Rust through an `extern "C"` call is
// undefined behaviour, so Rust calls the functions below instead.
//
// A wrapper takes the arguments of the function it wraps, followed by a buffer
// for an error message. It returns what the function returns. When the
// function throws, the wrapper returns zero, null or nothing, depending on the
// return type, and leaves a description of the exception in the buffer.
// The caller sets the first byte of the buffer to zero before the call and
// finds it changed after an exception. Nothing is kept between calls.
//
// The parameter and return types are taken from the declarations in capi.h,
// so the list at the end of this file only names each function and says how
// many parameters it has. A wrong count does not compile.

#include <tesseract/capi.h>

#include <cstddef>
#include <cstdio>
#include <cstdlib>
#include <exception>
#include <tuple>
#include <typeinfo>

#if __has_include(<cxxabi.h>)
#  include <cxxabi.h>
#  define TESSERACT_RS_DEMANGLE 1
#endif

namespace {

// Writes "<type>: <what()>" into the buffer, cut to its size.
void describe(const std::exception &e, char *message,
              std::size_t capacity) noexcept {
  const char *type = typeid(e).name();
#ifdef TESSERACT_RS_DEMANGLE
  // The name is mangled here, "St12out_of_range" for std::out_of_range.
  // Without memory for the readable form the mangled one is used.
  int status = 0;
  char *readable = abi::__cxa_demangle(type, nullptr, nullptr, &status);
  if (readable != nullptr) {
    type = readable;
  }
#endif
  std::snprintf(message, capacity, "%s: %s", type, e.what());
#ifdef TESSERACT_RS_DEMANGLE
  std::free(readable);
#endif
}

// Runs `call` and returns its result. An exception ends here.
template <typename Call>
auto guarded(char *message, std::size_t capacity, Call call) noexcept
    -> decltype(call()) {
  try {
    return call();
  } catch (const std::exception &e) {
    describe(e, message, capacity);
  } catch (...) {
    std::snprintf(message, capacity, "unknown exception");
  }
  using Result = decltype(call());
  return Result();
}

// The return type and the parameter types of a function.
template <typename Function>
struct Signature;

template <typename Result, typename... Params>
struct Signature<Result(Params...)> {
  using Return = Result;
  template <std::size_t N>
  using Param = std::tuple_element_t<N, std::tuple<Params...>>;
};

} // namespace

// PARAMS_3(f) declares the parameters a0, a1 and a2 with the types that f
// takes, and ARGS_3 passes them on.
#define PARAM(f, n) Signature<decltype(f)>::Param<n> a##n,
#define PARAMS_0(f)
#define PARAMS_1(f) PARAM(f, 0)
#define PARAMS_2(f) PARAMS_1(f) PARAM(f, 1)
#define PARAMS_3(f) PARAMS_2(f) PARAM(f, 2)
#define PARAMS_4(f) PARAMS_3(f) PARAM(f, 3)
#define PARAMS_5(f) PARAMS_4(f) PARAM(f, 4)
#define PARAMS_6(f) PARAMS_5(f) PARAM(f, 5)
#define PARAMS_7(f) PARAMS_6(f) PARAM(f, 6)
#define PARAMS_8(f) PARAMS_7(f) PARAM(f, 7)
#define PARAMS_9(f) PARAMS_8(f) PARAM(f, 8)
#define PARAMS_10(f) PARAMS_9(f) PARAM(f, 9)
#define PARAMS_11(f) PARAMS_10(f) PARAM(f, 10)

#define ARGS_0
#define ARGS_1 a0
#define ARGS_2 ARGS_1, a1
#define ARGS_3 ARGS_2, a2
#define ARGS_4 ARGS_3, a3
#define ARGS_5 ARGS_4, a4
#define ARGS_6 ARGS_5, a5
#define ARGS_7 ARGS_6, a6
#define ARGS_8 ARGS_7, a7
#define ARGS_9 ARGS_8, a8
#define ARGS_10 ARGS_9, a9
#define ARGS_11 ARGS_10, a10

// Defines tesseract_rs_<f>, the wrapper for the function f with n parameters.
#define WRAP(n, f)                                                             \
  Signature<decltype(f)>::Return tesseract_rs_##f(                             \
      PARAMS_##n(f) char *message, std::size_t capacity) {                     \
    return guarded(message, capacity, [&] { return f(ARGS_##n); });            \
  }

extern "C" {

// For the tests: a wrapper like the ones below, around a function that
// throws the exception selected by `kind`. That function is in
// shim_throw.cpp, so that the compiler knows as little about it here as
// about a function of the C API.
void tesseract_rs_test_raise(int kind);

void tesseract_rs_test_throw(int kind, char *message, std::size_t capacity) {
  guarded(message, capacity, [&] { return tesseract_rs_test_raise(kind); });
}

// api.rs
WRAP(1, TessBaseAPIMeanTextConf)
WRAP(3, TessBaseAPISetVariable)
WRAP(2, TessBaseAPIGetStringVariable)
WRAP(3, TessBaseAPIGetIntVariable)
WRAP(3, TessBaseAPIGetBoolVariable)
WRAP(3, TessBaseAPIGetDoubleVariable)
WRAP(2, TessBaseAPISetPageSegMode)
WRAP(1, TessBaseAPIGetPageSegMode)
WRAP(2, TessBaseAPIRecognize)
WRAP(2, TessBaseAPIGetHOCRText)
WRAP(2, TessBaseAPIGetAltoText)
WRAP(2, TessBaseAPIGetTsvText)
WRAP(2, TessBaseAPIGetBoxText)
WRAP(2, TessBaseAPIGetLSTMBoxText)
WRAP(2, TessBaseAPIGetWordStrBoxText)
WRAP(1, TessBaseAPIGetUNLVText)
WRAP(1, TessBaseAPIAllWordConfidences)
WRAP(3, TessBaseAPIAdaptToWordStr)
WRAP(5, TessBaseAPIDetectOrientationScript)
WRAP(2, TessBaseAPISetMinOrientationMargin)
WRAP(1, TessDeleteIntArray)
WRAP(2, TessBaseAPISetInputImage)
WRAP(1, TessBaseAPIGetInputImage)
WRAP(2, TessBaseAPISetOutputName)
WRAP(3, TessBaseAPISetDebugVariable)
WRAP(2, TessBaseAPIPrintVariablesToFile)
WRAP(1, TessBaseAPIInitForAnalysePage)
WRAP(2, TessBaseAPIReadConfigFile)
WRAP(2, TessBaseAPIReadDebugConfigFile)
WRAP(1, TessBaseAPIGetThresholdedImageScaleFactor)
WRAP(1, TessBaseAPIAnalyseLayout)
WRAP(1, TessBaseAPIGetInitLanguagesAsString)
WRAP(1, TessBaseAPIGetLoadedLanguagesAsVector)
WRAP(1, TessBaseAPIGetAvailableLanguagesAsVector)
WRAP(1, TessBaseAPIClearAdaptiveClassifier)
WRAP(1, TessDeleteTextArray)
WRAP(0, TessVersion)
WRAP(0, TessBaseAPICreate)
WRAP(1, TessBaseAPIDelete)
WRAP(3, TessBaseAPIInit3)
WRAP(6, TessBaseAPIInit1)
WRAP(4, TessBaseAPIInit2)
WRAP(10, TessBaseAPIInit4)
WRAP(11, TessBaseAPIInit5)
WRAP(6, TessBaseAPISetImage)
WRAP(2, TessBaseAPISetImage2)
WRAP(2, TessBaseAPISetSourceResolution)
WRAP(5, TessBaseAPISetRectangle)
WRAP(1, TessBaseAPIGetUTF8Text)
WRAP(1, TessBaseAPIClear)
WRAP(1, TessBaseAPIEnd)
WRAP(2, TessBaseAPIIsValidWord)
WRAP(3, TessBaseAPIGetTextDirection)
WRAP(1, TessDeleteText)
WRAP(2, TessBaseAPIGetUnichar)
WRAP(5, TessBaseAPIProcessPages)
WRAP(1, TessBaseAPIGetInputName)
WRAP(2, TessBaseAPISetInputName)
WRAP(1, TessBaseAPIGetSourceYResolution)
WRAP(1, TessBaseAPIGetDatapath)
WRAP(1, TessBaseAPIGetThresholdedImage)

// page_iterator.rs
WRAP(1, TessPageIteratorDelete)
WRAP(1, TessPageIteratorBegin)
WRAP(2, TessPageIteratorNext)
WRAP(2, TessPageIteratorIsAtBeginningOf)
WRAP(3, TessPageIteratorIsAtFinalElement)
WRAP(6, TessPageIteratorBoundingBox)
WRAP(1, TessPageIteratorBlockType)
WRAP(6, TessPageIteratorBaseline)
WRAP(5, TessPageIteratorOrientation)
WRAP(1, TessBaseAPIGetIterator)
WRAP(5, TessPageIteratorParagraphInfo)

// result_iterator.rs
WRAP(1, TessResultIteratorDelete)
WRAP(2, TessResultIteratorGetUTF8Text)
WRAP(2, TessResultIteratorConfidence)
WRAP(1, TessResultIteratorWordRecognitionLanguage)
WRAP(9, TessResultIteratorWordFontAttributes)
WRAP(1, TessResultIteratorWordIsFromDictionary)
WRAP(1, TessResultIteratorWordIsNumeric)
WRAP(1, TessResultIteratorSymbolIsSuperscript)
WRAP(1, TessResultIteratorSymbolIsSubscript)
WRAP(1, TessResultIteratorSymbolIsDropcap)
WRAP(2, TessResultIteratorNext)
WRAP(1, TessResultIteratorGetChoiceIterator)

// choice_iterator.rs
WRAP(1, TessChoiceIteratorDelete)
WRAP(1, TessChoiceIteratorNext)
WRAP(1, TessChoiceIteratorGetUTF8Text)
WRAP(1, TessChoiceIteratorConfidence)

// result_renderer.rs
WRAP(1, TessTextRendererCreate)
WRAP(1, TessHOcrRendererCreate)
WRAP(3, TessPDFRendererCreate)
WRAP(1, TessDeleteResultRenderer)
WRAP(2, TessResultRendererBeginDocument)
WRAP(2, TessResultRendererAddImage)
WRAP(1, TessResultRendererEndDocument)
WRAP(1, TessResultRendererExtention)
WRAP(1, TessResultRendererTitle)
WRAP(1, TessResultRendererImageNum)

// monitor.rs
WRAP(0, TessMonitorCreate)
WRAP(1, TessMonitorDelete)
WRAP(2, TessMonitorSetDeadlineMSecs)
WRAP(1, TessMonitorGetProgress)

} // extern "C"
