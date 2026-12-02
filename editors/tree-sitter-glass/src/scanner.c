// External scanner for the Glass tree-sitter grammar.
//
// It produces four tokens the generated lexer can't:
//
//   _newline                  a newline that ends a statement (PROMPT.md §4.1, D1)
//   _signature_end            the end of a body-less `fn` header (outline syntax)
//   string_content            text inside "..." up to `"`, `\`, `${` or a newline
//   _multiline_string_content text inside """...""" up to `"""`, `\` or `${`
//
// The newline rule. A newline ends a statement unless
//   (a) it is inside `(` or `[`,
//   (b) the line ends with a binary operator, `,`, `=`, `=>` or `->`, or
//   (c) the next non-blank, non-comment line starts with `.`, `else`, or a binary
//       operator other than `-`.
// Newlines in item headers and struct-literal braces never end anything.
//
// Rules (a) and (b), and the header/brace exemptions, need no code here: the
// grammar only makes `_newline` valid where a statement or item can end, and in
// those parser states the scanner is asked for it. Inside `(`, after `+`, inside
// a struct literal and so on, `_newline` isn't valid, so the newline is plain
// whitespace. Rule (c) is a look-ahead past the newline, implemented below.
//
// `_signature_end` follows the same rule, and in addition a header continues on a
// line that starts with `{`, `->`, `uses`, `requires` or `ensures`, so
//
//     pub fn withdraw(balance: Int, amount: Int) -> Int
//         requires amount > 0
//     {
//
// is one header followed by a body, while two consecutive `fn` lines in an
// outline are two signatures.
//
// The scanner keeps no state, so serialization is empty.

#include "tree_sitter/parser.h"

#include <stdbool.h>
#include <stdint.h>

enum TokenType {
  NEWLINE,
  SIGNATURE_END,
  STRING_CONTENT,
  MULTILINE_STRING_CONTENT,
  ERROR_SENTINEL,
};

void *tree_sitter_glass_external_scanner_create(void) { return NULL; }

void tree_sitter_glass_external_scanner_destroy(void *payload) { (void)payload; }

unsigned tree_sitter_glass_external_scanner_serialize(void *payload, char *buffer) {
  (void)payload;
  (void)buffer;
  return 0;
}

void tree_sitter_glass_external_scanner_deserialize(void *payload, const char *buffer,
                                                     unsigned length) {
  (void)payload;
  (void)buffer;
  (void)length;
}

static inline void advance(TSLexer *lexer) { lexer->advance(lexer, false); }

static inline void skip(TSLexer *lexer) { lexer->advance(lexer, true); }

static inline bool is_word_char(int32_t c) {
  return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
         c == '_';
}

static inline bool is_horizontal_space(int32_t c) {
  return c == ' ' || c == '\t' || c == '\r' || c == '\f' || c == '\v';
}

// --------------------------------------------------------------------------
// Strings
// --------------------------------------------------------------------------

// Consumes string text. Stops before `\` (an escape), before `${` (an
// interpolation), and before the closing quote(s). A `$` not followed by `{`, and
// in a """ string a `"` or `""` not followed by a third quote, is ordinary text.
static bool scan_string_content(TSLexer *lexer, bool multiline) {
  lexer->result_symbol = multiline ? MULTILINE_STRING_CONTENT : STRING_CONTENT;
  bool has_content = false;
  for (;;) {
    if (lexer->eof(lexer)) break;
    int32_t c = lexer->lookahead;
    if (c == '\\') break;
    if (c == '$') {
      lexer->mark_end(lexer);
      advance(lexer);
      if (lexer->lookahead == '{') return has_content;
      has_content = true;
      continue;
    }
    if (c == '"') {
      if (!multiline) break;
      lexer->mark_end(lexer);
      advance(lexer);
      if (lexer->lookahead == '"') {
        advance(lexer);
        if (lexer->lookahead == '"') return has_content;
      }
      has_content = true;
      continue;
    }
    if (c == '\n' && !multiline) break;
    advance(lexer);
    has_content = true;
  }
  lexer->mark_end(lexer);
  return has_content;
}

// --------------------------------------------------------------------------
// Newlines
// --------------------------------------------------------------------------

// Consumes `word` if the input continues with exactly that word (not a prefix of
// a longer identifier). Characters are consumed either way; the caller has
// already marked the token end, so this is look-ahead only.
static bool match_word(TSLexer *lexer, const char *word) {
  for (const char *p = word; *p; p++) {
    if (lexer->lookahead != *p) return false;
    advance(lexer);
  }
  return !is_word_char(lexer->lookahead);
}

// In an item header newlines never end anything (PROMPT.md §4.1), so a body-less
// signature ends only where the next line starts an item (or is `}`, `;` or the end
// of the file). Anything else continues the header: `{`, `->`, `uses`, `requires`,
// `ensures`, or the next expression of a contract list that `glass fmt` broke after
// a comma.
static bool header_continues(TSLexer *lexer) {
  if (lexer->eof(lexer)) return false;
  switch (lexer->lookahead) {
    case '}':
    case ';':
      return false;
    case 'f':
      return !match_word(lexer, "fn");
    case 'p':
      return !match_word(lexer, "pub");
    case 's':
      return !match_word(lexer, "struct");
    case 'i':
      return !match_word(lexer, "impl");
    case 't':
      return !match_word(lexer, "test");
    case 'c':
      return !match_word(lexer, "const");
    case 'e':  // `enum` ends the header; `ensures` continues it
      advance(lexer);
      if (lexer->lookahead != 'n') return true;
      advance(lexer);
      if (lexer->lookahead != 'u') return true;
      return !match_word(lexer, "um");
    case 'u':  // `use` ends the header; `uses` continues it
      advance(lexer);
      if (lexer->lookahead != 's') return true;
      advance(lexer);
      if (lexer->lookahead != 'e') return true;
      advance(lexer);
      return is_word_char(lexer->lookahead);
    default:
      return true;
  }
}

// Rule (c): does the next significant line continue the current statement?
// `lexer` is positioned at its first non-blank character.
static bool continues_statement(TSLexer *lexer, bool in_header) {
  if (in_header) return header_continues(lexer);
  switch (lexer->lookahead) {
    // `.` starts a method chain; `..` and `..=` are binary operators anyway.
    case '.':
    // Binary operators that can't start an expression. `/` was handled by the
    // caller, which had to tell it apart from a `//` comment.
    case '+':
    case '*':
    case '%':
    case '^':
    case '&':  // & and &&
    case '|':  // | and ||
    case '<':  // < <= <<
    case '>':  // > >= >>
      return true;
    case '=':  // `==` continues; `=` and `=>` don't (they aren't binary operators)
      advance(lexer);
      return lexer->lookahead == '=';
    case '!':  // `!=` continues; `!x` starts a new statement
      advance(lexer);
      return lexer->lookahead == '=';
    case '-':  // `-x` starts a new statement (a dedicated diagnostic in glass)
      if (!in_header) return false;
      advance(lexer);
      return lexer->lookahead == '>';
    case '{':
      return in_header;
    case 'e':
      advance(lexer);
      if (lexer->lookahead == 'l') return match_word(lexer, "lse");
      if (in_header && lexer->lookahead == 'n') return match_word(lexer, "nsures");
      return false;
    case 'r':
      return in_header && match_word(lexer, "requires");
    case 'u':
      return in_header && match_word(lexer, "uses");
    default:
      return false;
  }
}

static bool scan_newline(TSLexer *lexer, const bool *valid_symbols) {
  const bool want_newline = valid_symbols[NEWLINE];
  const bool in_header = !want_newline && valid_symbols[SIGNATURE_END];
  const enum TokenType token = want_newline ? NEWLINE : SIGNATURE_END;

  while (is_horizontal_space(lexer->lookahead)) skip(lexer);

  if (lexer->eof(lexer)) {
    // A file may end right after a signature; statements need no terminator there.
    if (!in_header) return false;
    lexer->result_symbol = token;
    lexer->mark_end(lexer);
    return true;
  }

  if (lexer->lookahead != '\n') {
    // `impl T { fn f() }`: a signature can also end right before a `}`.
    if (in_header && lexer->lookahead == '}') {
      lexer->result_symbol = token;
      lexer->mark_end(lexer);
      return true;
    }
    return false;
  }

  // The token is the newline plus any blank lines after it. Comment lines are
  // left for the lexer (they are extras), but the look-ahead skips them.
  advance(lexer);
  lexer->mark_end(lexer);
  bool blank_so_far = true;
  for (;;) {
    int32_t c = lexer->lookahead;
    if (lexer->eof(lexer)) break;
    if (is_horizontal_space(c)) {
      advance(lexer);
    } else if (c == '\n') {
      advance(lexer);
      if (blank_so_far) lexer->mark_end(lexer);
    } else if (c == '/') {
      advance(lexer);
      if (lexer->lookahead != '/') return false;  // a line starting with `/` continues
      blank_so_far = false;
      while (!lexer->eof(lexer) && lexer->lookahead != '\n') advance(lexer);
    } else {
      break;
    }
  }

  if (!lexer->eof(lexer) && continues_statement(lexer, in_header)) return false;

  lexer->result_symbol = token;
  return true;
}

bool tree_sitter_glass_external_scanner_scan(void *payload, TSLexer *lexer,
                                             const bool *valid_symbols) {
  (void)payload;

  // During error recovery every symbol is valid. Let the generated lexer handle
  // that; guessing here tends to swallow tokens recovery needs.
  if (valid_symbols[ERROR_SENTINEL]) return false;

  if (valid_symbols[STRING_CONTENT]) return scan_string_content(lexer, false);
  if (valid_symbols[MULTILINE_STRING_CONTENT]) return scan_string_content(lexer, true);

  if (valid_symbols[NEWLINE] || valid_symbols[SIGNATURE_END]) {
    return scan_newline(lexer, valid_symbols);
  }
  return false;
}
