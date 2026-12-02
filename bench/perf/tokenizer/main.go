package main

import (
	"fmt"
	"io"
	"os"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"
)

type Kind int

const (
	Ident Kind = iota
	Keyword
	Int
	Float
	Str
	Op
	Punct
	Comment
	Unknown
)

var kindNames = []string{"ident", "keyword", "int", "float", "string", "op", "punct", "comment", "unknown"}
var keywords = []string{"fn", "let", "var", "if", "else", "for", "in", "while", "return", "match", "struct", "true", "false"}
var twoCharOps = []string{"==", "!=", "<=", ">=", "=>", "->", "&&", "||", "+=", "-=", ".."}

type Token struct {
	Kind Kind
	Text string
	Line int
}

func isDigit(c byte) bool      { return c >= '0' && c <= '9' }
func isIdentStart(c byte) bool { return c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c == '_' }

func tokenize(src string) []Token {
	var tokens []Token
	line := 1
	n := len(src)
	for i := 0; i < n; {
		c := src[i]
		start := i
		var kind Kind
		switch {
		case c == '\n':
			line++
			i++
			continue
		case c == ' ' || c == '\t' || c == '\r':
			i++
			continue
		case c == '/' && i+1 < n && src[i+1] == '/':
			for i < n && src[i] != '\n' {
				i++
			}
			kind = Comment
		case isIdentStart(c):
			for i < n && (isIdentStart(src[i]) || isDigit(src[i])) {
				i++
			}
			kind = Ident
			if slices.Contains(keywords, src[start:i]) {
				kind = Keyword
			}
		case isDigit(c):
			for i < n && isDigit(src[i]) {
				i++
			}
			kind = Int
			if i+1 < n && src[i] == '.' && isDigit(src[i+1]) {
				i++
				for i < n && isDigit(src[i]) {
					i++
				}
				kind = Float
			}
		case c == '"':
			i++
			for i < n && src[i] != '\n' {
				d := src[i]
				if d == '\\' {
					i += 2
				} else {
					i++
				}
				if d == '"' {
					break
				}
			}
			i = min(i, n)
			kind = Str
		case i+1 < n && slices.Contains(twoCharOps, src[i:i+2]):
			i += 2
			kind = Op
		case strings.IndexByte("+-*/%=<>!&|.", c) >= 0:
			i++
			kind = Op
		case strings.IndexByte("(){}[],;:", c) >= 0:
			i++
			kind = Punct
		default:
			_, size := utf8.DecodeRuneInString(src[i:])
			i += size
			kind = Unknown
		}
		tokens = append(tokens, Token{kind, src[start:i], line})
	}
	return tokens
}

func main() {
	data, err := io.ReadAll(os.Stdin)
	if err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
	src := string(data)
	tokens := tokenize(src)
	byKind := make([]int, len(kindNames))
	byKeyword := map[string]int{}
	intSum := 0
	longest, longestLine := "", 0
	for _, t := range tokens {
		byKind[t.Kind]++
		switch t.Kind {
		case Keyword:
			byKeyword[t.Text]++
		case Int:
			v, err := strconv.Atoi(t.Text)
			if err != nil {
				panic(err)
			}
			intSum += v
		case Ident:
			if len(t.Text) > len(longest) {
				longest, longestLine = t.Text, t.Line
			}
		}
	}
	fmt.Printf("%d lines, %d tokens\n", strings.Count(src, "\n")+1, len(tokens))
	for k, name := range kindNames {
		fmt.Printf("%s %d\n", name, byKind[k])
	}
	fmt.Printf("int literal sum %d\n", intSum)
	counts := make([]string, len(keywords))
	for i, k := range keywords {
		counts[i] = fmt.Sprintf("%s %d", k, byKeyword[k])
	}
	fmt.Println(strings.Join(counts, ", "))
	fmt.Printf("longest identifier %s at line %d\n", longest, longestLine)
}
