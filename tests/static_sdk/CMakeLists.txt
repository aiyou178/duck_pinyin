cmake_minimum_required(VERSION 3.24)
project(duck_pinyin_sdk_test LANGUAGES C CXX)

add_subdirectory("${DUCKDB_MODULE_BASE_DIR}" engine EXCLUDE_FROM_ALL)
include("${DUCK_PINYIN_SDK}/DuckPinyinStatic.cmake")

# Each process gets a separate libduckdb. Only the builtin engine sees the SDK.
foreach(mode IN ITEMS builtin dynamic)
    add_library(${mode}_engine SHARED)
    target_include_directories(${mode}_engine PRIVATE "${DUCKDB_MODULE_BASE_DIR}/src/include")
    target_link_options(${mode}_engine PRIVATE "LINKER:-force_load,${PREBUILT_BINARY}")
    set(extensions core_functions json loadable_extensions)
    if(mode STREQUAL "builtin")
        list(APPEND extensions duck_pinyin)
    else()
        list(APPEND extensions httplib)
    endif()
    duckdb_link_extensions(${mode}_engine PRIVATE ${extensions})

    add_executable(${mode}_query query.c)
    target_include_directories(${mode}_query PRIVATE "${DUCKDB_MODULE_BASE_DIR}/src/include")
    target_link_libraries(${mode}_query PRIVATE ${mode}_engine)
endforeach()
