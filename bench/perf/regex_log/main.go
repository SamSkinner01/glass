package main

import (
	"bufio"
	"fmt"
	"os"
	"regexp"
	"sort"
)

func main() {
	re := regexp.MustCompile(`\[([a-z]+)\] (GET|POST|PUT|DELETE) /api/v[0-9]+/([a-z]+)/[0-9]+ status=(5[0-9][0-9])`)
	counts := map[string]int{}
	lines, matched := 0, 0
	sc := bufio.NewScanner(os.Stdin)
	for sc.Scan() {
		lines++
		if m := re.FindStringSubmatch(sc.Text()); m != nil {
			matched++
			counts[m[1]+" "+m[4]]++
		}
	}
	keys := make([]string, 0, len(counts))
	for k := range counts {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	fmt.Fprintf(w, "%d lines, %d failed API requests\n", lines, matched)
	for _, k := range keys {
		fmt.Fprintf(w, "%s: %d\n", k, counts[k])
	}
}
