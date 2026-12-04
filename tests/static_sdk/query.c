#include "duckdb.h"
#include <stdio.h>
#include <string.h>

/* Execute setup statements, then print one JSON value per row of the final query. */
int main(int argc, char **argv) {
	duckdb_config config = NULL;
	duckdb_database db = NULL;
	duckdb_connection con = NULL;
	char *error = NULL;
	int first = 1, status = 1;
	if (duckdb_create_config(&config) != DuckDBSuccess) {
		goto done;
	}
	if (argc > 1 && strcmp(argv[1], "--unsigned") == 0) {
		first++;
		if (duckdb_set_config(config, "allow_unsigned_extensions", "true") != DuckDBSuccess) {
			goto done;
		}
	}
	if (argc <= first || duckdb_open_ext(NULL, &db, config, &error) != DuckDBSuccess ||
	    duckdb_connect(db, &con) != DuckDBSuccess) {
		fprintf(stderr, "%s\n", error ? error : "could not start DuckDB");
		goto done;
	}
	for (int i = first; i < argc; i++) {
		duckdb_result result;
		if (duckdb_query(con, argv[i], &result) != DuckDBSuccess) {
			fprintf(stderr, "%s\n", duckdb_result_error(&result));
			duckdb_destroy_result(&result);
			goto done;
		}
		if (i == argc - 1) {
			for (idx_t row = 0; row < duckdb_row_count(&result); row++) {
				char *value = duckdb_value_varchar(&result, 0, row);
				puts(value ? value : "null");
				duckdb_free(value);
			}
		}
		duckdb_destroy_result(&result);
	}
	status = 0;
done:
	duckdb_free(error);
	duckdb_disconnect(&con);
	duckdb_close(&db);
	duckdb_destroy_config(&config);
	return status;
}
