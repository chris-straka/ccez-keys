cmake_minimum_required(VERSION 3.22)
project(keys_cohere LANGUAGES C CXX)

include(FetchContent)
set(TRANSCRIBE_BUILD_TESTS OFF CACHE BOOL "")
set(TRANSCRIBE_BUILD_EXAMPLES OFF CACHE BOOL "")
set(TRANSCRIBE_X86_CONSERVATIVE ON CACHE BOOL "")
set(GGML_NATIVE OFF CACHE BOOL "")
set(GGML_CPU_ARM_ARCH armv8-a CACHE STRING "")
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
add_compile_options(-O3 -fvisibility=hidden -ffunction-sections -fdata-sections)

# Use the standalone CPU decoder. Keep only the Cohere v2 registry entry
# and disable launching a debugger on a native assertion in Android.
find_program(PATCH_EXECUTABLE patch REQUIRED)
FetchContent_Declare(transcribe_cpp
    URL https://codeload.github.com/anomalyco/transcribe.cpp/tar.gz/e5570b1e4584eacfb075d245366dc22a940e0f6e
    URL_HASH SHA256=bf3057dfcc8f30fb6a65037429923876ac93822a171c4ad92f56b2a7b1fd0b96
    TLS_VERIFY ON
    PATCH_COMMAND ${PATCH_EXECUTABLE} -p1 -N -t -F0 -i ${CMAKE_CURRENT_LIST_DIR}/cohere-only.patch)
FetchContent_MakeAvailable(transcribe_cpp)
target_include_directories(transcribe PUBLIC ${transcribe_cpp_SOURCE_DIR}/include)
add_library(keys_cohere SHARED cohere.cpp)
target_compile_features(keys_cohere PRIVATE cxx_std_17)
target_link_libraries(keys_cohere PRIVATE transcribe log)
target_link_options(keys_cohere PRIVATE -Wl,--gc-sections -Wl,--exclude-libs,ALL)

add_subdirectory(privacy)
