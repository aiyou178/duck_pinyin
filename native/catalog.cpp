// DuckDB's C++ registration API owns the catalog entry and its per-overload documentation.
// Execution uses the same flattened vectors and Rust kernels as the portable V1 binaries.
#include "duckdb.h"
#include "duckdb/catalog/catalog.hpp"
#include "duckdb/catalog/catalog_entry/duck_schema_entry.hpp"
#include "duckdb/catalog/catalog_entry/scalar_function_catalog_entry.hpp"
#include "duckdb/common/types/data_chunk.hpp"
#include "duckdb/main/extension/extension_loader.hpp"
#include "duckdb/parser/parsed_data/create_scalar_function_info.hpp"

#include <memory>

extern "C" char *duck_pinyin_evaluate(uint8_t operation, duckdb_data_chunk input, duckdb_vector result);
extern "C" void duck_pinyin_free_error(char *error);

namespace {
using namespace duckdb;

enum class Operation : uint8_t { Char, Word, Tokens, Batch, Patterns, PatternsMode, Regex, RegexMode, Phrase, Matches };

template <Operation OP>
void Execute(DataChunk &input, ExpressionState &, Vector &result) {
	// Match DuckDB's own CAPIScalarFunction adapter. The C vector handles borrow
	// these objects only for the callback and the host owns all result storage.
	input.Flatten();
	std::unique_ptr<char, decltype(&duck_pinyin_free_error)> error(
	    duck_pinyin_evaluate(static_cast<uint8_t>(OP), reinterpret_cast<duckdb_data_chunk>(&input), reinterpret_cast<duckdb_vector>(&result)),
	    duck_pinyin_free_error);
	if (error) {
		throw InvalidInputException("%s", error.get());
	}
}

struct Parameter {
	const char *name;
	LogicalType type;
};

struct Overload {
	idx_t arity;
	const char *description;
	const char *example;
};

template <Operation OP>
void Register(ExtensionLoader &loader, const char *name, const char *comment, const vector<Parameter> &parameters,
              const LogicalType &result, std::initializer_list<Overload> overloads) {
	ScalarFunctionSet functions(name);
	vector<FunctionDescription> descriptions;
	for (const auto &overload : overloads) {
		FunctionDescription doc;
		doc.description = overload.description;
		doc.examples.emplace_back(overload.example);
		for (idx_t i = 0; i < overload.arity; ++i) {
			doc.parameter_types.push_back(parameters.at(i).type);
			doc.parameter_names.emplace_back(parameters.at(i).name);
		}
		ScalarFunction function(name, doc.parameter_types, result, Execute<OP>);
		function.SetFallible();
		for (idx_t i = 0; i < overload.arity; ++i) {
			function.GetSignature().GetParameter(i).SetName(parameters[i].name);
		}
		functions.AddFunction(std::move(function));
		descriptions.push_back(std::move(doc));
	}
	CreateScalarFunctionInfo info(std::move(functions));
	info.descriptions = std::move(descriptions);
	info.extension_name = loader.GetRegisteredExtensionName();
	auto &db = loader.GetDatabaseInstance();
	auto &catalog = Catalog::GetSystemCatalog(db);
	auto transaction = CatalogTransaction::GetSystemTransaction(db);
	auto &schema = catalog.GetSchema(transaction, Identifier::DefaultSchema()).Cast<DuckSchemaEntry>();
	// DuckDB 2.0's FunctionEntry copies descriptions but drops CreateInfo::comment.
	// Set the comment on the owned entry before the normal catalog insertion so
	// concurrent readers only see fully documented overloads.
	auto entry = make_uniq<ScalarFunctionCatalogEntry>(catalog, schema, info);
	entry->comment = Value(comment);
	schema.AddEntry(transaction, std::move(entry), info.on_conflict);
}
} // namespace

extern "C" {
DUCKDB_CPP_EXTENSION_ENTRY(duck_pinyin, loader) {
	using namespace duckdb;
	const LogicalType text = LogicalType::VARCHAR;
	const auto strings = LogicalType::LIST(text);
	const auto dictionary = LogicalType::MAP(text, text);
	const Parameter query {"query", text}, mode {"mode", text}, slope {"slope", LogicalType::INTEGER};
	const Parameter generated {"generated_pinyin", LogicalType::BOOLEAN};

	Register<Operation::Char>(loader, "pinyin_char_romanize", "Returns lowercase, toneless syllables separated by spaces. NULL propagates.",
	               {{"text", text}, {"char_overrides", dictionary}}, text, {
	    {1, "Read each Han character using its first dictionary pronunciation.", "SELECT pinyin_char_romanize('银行')"},
	    {2, "Read characters with per-call character overrides. Keys are single characters and values must be non-NULL.",
	     "SELECT pinyin_char_romanize('单', MAP {'单': 'shan'})"}});
	Register<Operation::Word>(loader, "pinyin_word_romanize", "Uses the longest matching phrase and falls back to character readings. NULL propagates.",
	               {{"text", text}, {"char_overrides", dictionary}, {"word_overrides", dictionary}}, text, {
	    {1, "Resolve polyphonic characters using the embedded phrase dictionary.", "SELECT pinyin_word_romanize('重庆银行')"},
	    {3, "Apply character and phrase overrides for this call. A custom phrase wins ties of equal length.",
	     "SELECT pinyin_word_romanize('重庆', MAP {}::MAP(VARCHAR,VARCHAR), MAP {'重庆': 'zhong qing'})"}});
	Register<Operation::Tokens>(loader, "pinyin_word_romanize_tokens", "A NULL list returns NULL. A NULL token inside a list raises an error.",
	                 {{"tokens", strings}}, text, {
	    {1, "Romanize the tokens of one document, preserving segmented labels and resolving phrases across Han tokens.",
	     "SELECT pinyin_word_romanize_tokens(['重', '庆ABC'])"}});
	Register<Operation::Batch>(loader, "pinyin_word_romanize_batch", "Keeps document order and NULL entries. An empty list returns an empty list.",
	                {{"documents", strings}}, strings, {
	    {1, "Romanize each document independently using longest-phrase readings.",
	     "SELECT pinyin_word_romanize_batch(['重庆', NULL, '音乐'])"}});
	Register<Operation::Patterns>(loader, "pinyin_regex_phrase_patterns", "Returns one regex pattern per syllable. Invalid or empty queries return an empty list.",
	                   {query, generated}, strings, {
	    {1, "Parse a legacy prefix query into per-syllable patterns.", "SELECT pinyin_regex_phrase_patterns('whh')"},
	    {2, "Parse a legacy prefix query for plain or pipe-encoded pinyin fields.",
	     "SELECT pinyin_regex_phrase_patterns('whh', true)"}});
	Register<Operation::PatternsMode>(loader, "pinyin_regex_phrase_patterns_mode", "Modes are compat, full, initials, autocomplete and auto. NULL propagates.",
	                        {query, mode, generated}, strings, {
	    {2, "Parse a query in the chosen mode into individual syllable patterns.",
	     "SELECT pinyin_regex_phrase_patterns_mode('xi''an', 'full')"},
	    {3, "Parse in the chosen mode and optionally target legacy pipe-encoded readings.",
	     "SELECT pinyin_regex_phrase_patterns_mode('an lv', 'full', true)"}});
	Register<Operation::Regex>(loader, "pinyin_regex_phrase", "Produces a DuckDB RE2 expression for contiguous syllables in compat mode. Only slope zero is supported.",
	                {query, slope, generated}, text, {
	    {1, "Build a contiguous phrase regex from a legacy prefix query.", "SELECT pinyin_regex_phrase('whh')"},
	    {2, "Build a compat phrase regex with an explicit zero skip budget.", "SELECT pinyin_regex_phrase('whh', 0)"},
	    {3, "Build a compat phrase regex for plain or pipe-encoded fields at slope zero.",
	     "SELECT pinyin_regex_phrase('whh', 0, true)"}});
	Register<Operation::RegexMode>(loader, "pinyin_regex_phrase_mode", "Returns a DuckDB RE2 expression. Use pinyin_matches for positive skip budgets.",
	                     {query, mode, slope, generated}, text, {
	    {2, "Build a contiguous phrase regex in the chosen query mode.", "SELECT pinyin_regex_phrase_mode('whh', 'initials')"},
	    {3, "Build a phrase regex in the chosen mode with explicit slope zero.", "SELECT pinyin_regex_phrase_mode('xi''an', 'full', 0)"},
	    {4, "Build a mode-specific regex for plain or pipe-encoded readings. Slope must be zero.",
	     "SELECT pinyin_regex_phrase_mode('an lv', 'full', 0, true)"}});
	Register<Operation::Phrase>(loader, "pinyin_phrase", "Returns a DuckDB RE2 expression for contiguous full syllables. Apostrophes mark syllable boundaries.",
	                 {query, slope}, text, {
	    {1, "Build an exact full-pinyin phrase regex.", "SELECT pinyin_phrase('xi''an')"},
	    {2, "Build a full-pinyin phrase regex with an explicit zero skip budget.", "SELECT pinyin_phrase('xi''an', 0)"}});
	Register<Operation::Matches>(loader, "pinyin_matches", "Match ordered syllables anywhere in a romanized field. NULL propagates. Empty or invalid queries return false.",
	                  {{"pinyin", text}, query, mode, slope, generated}, LogicalType::BOOLEAN, {
	    {2, "Match a legacy prefix query with no skipped syllables.", "SELECT pinyin_matches('wu han huang he lou', 'whh')"},
	    {3, "Match in compat, full, initials, autocomplete or auto mode.", "SELECT pinyin_matches('xi an', 'xi''an', 'full')"},
	    {4, "Allow at most slope skipped syllables in total. A negative slope raises an error.",
	     "SELECT pinyin_matches('chong qing shang ye yin hang', 'chongqingyinhang', 'full', 2)"},
	    {5, "Match in the chosen mode with a total skip budget and optional legacy pipe-encoded readings.",
	     "SELECT pinyin_matches('|an|ang| |lv|lu|', 'an lv', 'full', 0, true)"}});
}
}
