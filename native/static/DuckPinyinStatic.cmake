# Include after adding DuckDB and before calling duckdb_link_extensions.
include_guard(GLOBAL)
if(NOT TARGET duckdb_static)
    message(FATAL_ERROR "Add DuckDB 2.0.1 before including DuckPinyinStatic.cmake")
endif()
file(READ "${CMAKE_CURRENT_LIST_DIR}/manifest.json" _pinyin_manifest)
string(JSON _pinyin_engine GET "${_pinyin_manifest}" duckdb_version)
string(JSON _pinyin_arch GET "${_pinyin_manifest}" architecture)
if(DUCKDB_EXPLICIT_VERSION AND NOT DUCKDB_EXPLICIT_VERSION STREQUAL _pinyin_engine
        AND NOT DUCKDB_EXPLICIT_VERSION STREQUAL "v${_pinyin_engine}")
    message(FATAL_ERROR "This duck_pinyin SDK requires DuckDB ${_pinyin_engine}, requested ${DUCKDB_EXPLICIT_VERSION}")
endif()
if(CMAKE_OSX_ARCHITECTURES AND NOT CMAKE_OSX_ARCHITECTURES STREQUAL _pinyin_arch)
    message(FATAL_ERROR "This duck_pinyin SDK targets ${_pinyin_arch}, requested ${CMAKE_OSX_ARCHITECTURES}")
endif()
add_library(duck_pinyin_extension STATIC IMPORTED GLOBAL)
set_target_properties(duck_pinyin_extension PROPERTIES
    IMPORTED_LOCATION "${CMAKE_CURRENT_LIST_DIR}/libduck_pinyin_extension.a"
    INTERFACE_LINK_LIBRARIES duckdb_static
    DUCKDB_EXTENSION_KIND CPP)
unset(_pinyin_manifest)
unset(_pinyin_engine)
unset(_pinyin_arch)
