package main

import (
	"bufio"
	"fmt"
	"os"
	"sort"
	"strings"
)

func frequencies(seq string, k int) map[string]int {
	counts := map[string]int{}
	for i := 0; i+k <= len(seq); i++ {
		counts[seq[i:i+k]]++
	}
	return counts
}

func printFrequencies(w *bufio.Writer, seq string, k int) {
	counts := frequencies(seq, k)
	total := float64(len(seq) - k + 1)
	type entry struct {
		kmer  string
		count int
	}
	entries := make([]entry, 0, len(counts))
	for kmer, c := range counts {
		entries = append(entries, entry{kmer, c})
	}
	sort.Slice(entries, func(i, j int) bool {
		if entries[i].count != entries[j].count {
			return entries[i].count > entries[j].count
		}
		return entries[i].kmer < entries[j].kmer
	})
	for _, e := range entries {
		fmt.Fprintf(w, "%s %.3f\n", e.kmer, 100*float64(e.count)/total)
	}
	fmt.Fprintln(w)
}

func main() {
	sc := bufio.NewScanner(os.Stdin)
	var sb strings.Builder
	inThree := false
	for sc.Scan() {
		line := sc.Text()
		if inThree {
			sb.WriteString(line)
		} else if strings.HasPrefix(line, ">THREE") {
			inThree = true
		}
	}
	seq := strings.ToUpper(sb.String())
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	printFrequencies(w, seq, 1)
	printFrequencies(w, seq, 2)
	for _, fragment := range []string{"GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"} {
		fmt.Fprintf(w, "%d\t%s\n", frequencies(seq, len(fragment))[fragment], fragment)
	}
}
