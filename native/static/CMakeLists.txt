# Evaluated by DuckDB's extension build. Its generated C descriptor carries
# the SQL-visible version and references the same entry point as Community.
build_static_extension(duck_pinyin "${CMAKE_CURRENT_SOURCE_DIR}/../catalog.cpp")
target_link_libraries(duck_pinyin_extension "${PINYIN_KERNELS}")
