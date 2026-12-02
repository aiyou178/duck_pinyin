cmake_minimum_required(VERSION 3.18)
project(duck_pinyin_catalog LANGUAGES CXX)

add_library(duck_pinyin_catalog MODULE catalog.cpp)
target_compile_features(duck_pinyin_catalog PRIVATE cxx_std_17)
target_include_directories(duck_pinyin_catalog PRIVATE "${DUCKDB_HEADERS}")
target_compile_definitions(duck_pinyin_catalog PRIVATE DUCKDB_STATIC_BUILD)
set_target_properties(duck_pinyin_catalog PROPERTIES PREFIX "" SUFFIX ".native" CXX_VISIBILITY_PRESET hidden)

# The official DuckDB SDK ships its static capabilities and built-in extensions
# as separate archives. Resolve their circular dependencies when linking on ELF.
if(MSVC)
    set_property(TARGET duck_pinyin_catalog PROPERTY MSVC_RUNTIME_LIBRARY MultiThreaded)
    file(GLOB duckdb_libraries "${DUCKDB_LIBRARIES}/*.lib")
    list(FILTER duckdb_libraries EXCLUDE REGEX "/duckdb_shell\\.lib$")
    target_compile_options(duck_pinyin_catalog PRIVATE /utf-8 /bigobj)
    target_compile_definitions(duck_pinyin_catalog PRIVATE "DUCKDB_EXTENSION_API=__declspec(dllexport)" _ITERATOR_DEBUG_LEVEL=0)
    target_link_libraries(duck_pinyin_catalog PRIVATE "${PINYIN_KERNELS}" ${duckdb_libraries}
        ws2_32 rstrtmgr bcrypt crypt32 advapi32 userenv ntdll dbghelp shell32 ole32)
else()
    file(GLOB duckdb_libraries "${DUCKDB_LIBRARIES}/*.a")
    list(FILTER duckdb_libraries EXCLUDE REGEX "/libduckdb_shell\\.a$")
    if(APPLE)
        target_link_libraries(duck_pinyin_catalog PRIVATE "${PINYIN_KERNELS}" ${duckdb_libraries}
            "-framework CoreFoundation" "-framework Security" "-framework SystemConfiguration")
        target_link_options(duck_pinyin_catalog PRIVATE -Wl,-dead_strip -Wl,-exported_symbol,_duck_pinyin_duckdb_cpp_init)
    else()
        target_link_libraries(duck_pinyin_catalog PRIVATE "-Wl,--start-group" "${PINYIN_KERNELS}" ${duckdb_libraries}
            "-Wl,--end-group" dl pthread m)
        target_link_options(duck_pinyin_catalog PRIVATE -Wl,--exclude-libs,ALL -Wl,--gc-sections)
    endif()
endif()
