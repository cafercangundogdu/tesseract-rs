# Included after Tesseract's project() selects the target compiler, before FindOpenMP.
if(NOT CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
  message(FATAL_ERROR
    "gomp-static requires GCC for bundled Tesseract (set CC=gcc and CXX=g++ for a native Linux build)")
endif()

separate_arguments(compiler_arg1 UNIX_COMMAND "${CMAKE_CXX_COMPILER_ARG1}")
separate_arguments(compiler_flags UNIX_COMMAND "${CMAKE_CXX_FLAGS}")
execute_process(
  COMMAND "${CMAKE_CXX_COMPILER}" ${compiler_arg1} ${compiler_flags} -print-file-name=libgomp.a
  OUTPUT_VARIABLE gomp_archive
  OUTPUT_STRIP_TRAILING_WHITESPACE
  RESULT_VARIABLE gomp_query_result
)
if(NOT gomp_query_result STREQUAL "0" OR NOT IS_ABSOLUTE "${gomp_archive}"
   OR NOT EXISTS "${gomp_archive}" OR IS_DIRECTORY "${gomp_archive}")
  message(FATAL_ERROR
    "gomp-static could not find libgomp.a using ${CMAKE_CXX_COMPILER}. Install the GCC development files that provide the archive.")
endif()

set(OpenMP_gomp_LIBRARY "${gomp_archive}" CACHE FILEPATH "Static GNU OpenMP runtime" FORCE)
