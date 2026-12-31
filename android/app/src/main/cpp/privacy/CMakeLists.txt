cmake_minimum_required(VERSION 3.22)
project(translation_privacy LANGUAGES C)
add_library(translation_privacy SHARED translation_privacy.c)
# The log hook is available from Android 11. Older loaders must still be able to link.
target_compile_definitions(translation_privacy PRIVATE __ANDROID_UNAVAILABLE_SYMBOLS_ARE_WEAK__)
target_link_libraries(translation_privacy PRIVATE log)
