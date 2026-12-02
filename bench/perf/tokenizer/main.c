#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum Kind { IDENT, KEYWORD, INT, FLOAT, STR, OP, PUNCT, COMMENT, UNKNOWN, NKINDS };

static const char *kind_names[NKINDS] = {"ident", "keyword", "int", "float", "string", "op", "punct", "comment", "unknown"};
static const char *keywords[] = {"fn", "let", "var", "if", "else", "for", "in", "while", "return", "match", "struct", "true", "false"};
#define NKEYWORDS (int)(sizeof keywords / sizeof keywords[0])
static const char *two_char_ops[] = {"==", "!=", "<=", ">=", "=>", "->", "&&", "||", "+=", "-=", ".."};

typedef struct {
    enum Kind kind;
    const char *text;
    size_t len;
    long line;
} Token;

typedef struct {
    Token *items;
    size_t len, cap;
} Tokens;

static int is_digit(char c) { return c >= '0' && c <= '9'; }
static int is_ident_start(char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_'; }

static int keyword_index(const char *s, size_t len) {
    for (int k = 0; k < NKEYWORDS; k++)
        if (strlen(keywords[k]) == len && memcmp(keywords[k], s, len) == 0)
            return k;
    return -1;
}

static int is_two_char_op(const char *s) {
    for (size_t k = 0; k < sizeof two_char_ops / sizeof two_char_ops[0]; k++)
        if (s[0] == two_char_ops[k][0] && s[1] == two_char_ops[k][1])
            return 1;
    return 0;
}

static Tokens tokenize(const char *src, size_t n) {
    Tokens t = {malloc(1024 * sizeof(Token)), 0, 1024};
    long line = 1;
    size_t i = 0;
    while (i < n) {
        char c = src[i];
        size_t start = i;
        enum Kind kind;
        if (c == '\n') {
            line++;
            i++;
            continue;
        } else if (c == ' ' || c == '\t' || c == '\r') {
            i++;
            continue;
        } else if (c == '/' && i + 1 < n && src[i + 1] == '/') {
            while (i < n && src[i] != '\n')
                i++;
            kind = COMMENT;
        } else if (is_ident_start(c)) {
            while (i < n && (is_ident_start(src[i]) || is_digit(src[i])))
                i++;
            kind = keyword_index(src + start, i - start) >= 0 ? KEYWORD : IDENT;
        } else if (is_digit(c)) {
            while (i < n && is_digit(src[i]))
                i++;
            kind = INT;
            if (i + 1 < n && src[i] == '.' && is_digit(src[i + 1])) {
                i++;
                while (i < n && is_digit(src[i]))
                    i++;
                kind = FLOAT;
            }
        } else if (c == '"') {
            i++;
            while (i < n && src[i] != '\n') {
                char d = src[i];
                i += d == '\\' ? 2 : 1;
                if (d == '"')
                    break;
            }
            if (i > n)
                i = n;
            kind = STR;
        } else if (i + 1 < n && is_two_char_op(src + i)) {
            i += 2;
            kind = OP;
        } else if (strchr("+-*/%=<>!&|.", c)) {
            i++;
            kind = OP;
        } else if (strchr("(){}[],;:", c)) {
            i++;
            kind = PUNCT;
        } else {
            /* One character: skip the UTF-8 continuation bytes. */
            i++;
            while (i < n && ((unsigned char)src[i] & 0xC0) == 0x80)
                i++;
            kind = UNKNOWN;
        }
        if (t.len == t.cap)
            t.items = realloc(t.items, (t.cap *= 2) * sizeof(Token));
        t.items[t.len++] = (Token){kind, src + start, i - start, line};
    }
    return t;
}

int main(void) {
    size_t cap = 1 << 20, n = 0, got;
    char *src = malloc(cap);
    while ((got = fread(src + n, 1, cap - n, stdin)) > 0) {
        n += got;
        if (n == cap)
            src = realloc(src, cap *= 2);
    }
    Tokens tokens = tokenize(src, n);
    long by_kind[NKINDS] = {0}, by_keyword[NKEYWORDS];
    memset(by_keyword, 0, sizeof by_keyword);
    long int_sum = 0, longest_line = 0;
    const Token *longest = NULL;
    for (size_t i = 0; i < tokens.len; i++) {
        const Token *t = &tokens.items[i];
        by_kind[t->kind]++;
        if (t->kind == KEYWORD) {
            by_keyword[keyword_index(t->text, t->len)]++;
        } else if (t->kind == INT) {
            int_sum += strtol(t->text, NULL, 10);
        } else if (t->kind == IDENT && (!longest || t->len > longest->len)) {
            longest = t;
            longest_line = t->line;
        }
    }
    long lines = 1;
    for (size_t i = 0; i < n; i++)
        lines += src[i] == '\n';
    printf("%ld lines, %zu tokens\n", lines, tokens.len);
    for (int k = 0; k < NKINDS; k++)
        printf("%s %ld\n", kind_names[k], by_kind[k]);
    printf("int literal sum %ld\n", int_sum);
    for (int k = 0; k < NKEYWORDS; k++)
        printf("%s%s %ld", k ? ", " : "", keywords[k], by_keyword[k]);
    printf("\n");
    if (longest)
        printf("longest identifier %.*s at line %ld\n", (int)longest->len, longest->text, longest_line);
    else
        printf("longest identifier  at line 0\n");
    free(tokens.items);
    free(src);
    return 0;
}
