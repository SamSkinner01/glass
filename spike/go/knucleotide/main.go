// k-nucleotide: count k-mers with map[string]int over substrings of one string.
package main

import (
	"bufio"
	"bytes"
	"fmt"
	"glassspike/internal/prof"
	"os"
	"sort"
	"strings"
	"time"
)

func count(seq string, k int) map[string]int {
	counts := make(map[string]int)
	for i := 0; i+k <= len(seq); i++ {
		counts[seq[i:i+k]]++
	}
	return counts
}

func main() {
	defer prof.Start()()
	t0 := time.Now()
	f, err := os.Open(os.Args[1])
	if err != nil {
		panic(err)
	}
	defer f.Close()
	var buf bytes.Buffer
	sc := bufio.NewScanner(f)
	inThree := false
	for sc.Scan() {
		line := sc.Bytes()
		if len(line) > 0 && line[0] == '>' {
			inThree = bytes.HasPrefix(line, []byte(">THREE"))
		} else if inThree {
			buf.Write(line)
		}
	}
	seq := strings.ToUpper(buf.String())
	fmt.Fprintf(os.Stderr, "phase read %.4f\n", time.Since(t0).Seconds())

	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for _, k := range []int{1, 2} {
		counts := count(seq, k)
		type kv struct {
			k string
			n int
		}
		var kvs []kv
		for key, n := range counts {
			kvs = append(kvs, kv{key, n})
		}
		sort.Slice(kvs, func(i, j int) bool {
			if kvs[i].n != kvs[j].n {
				return kvs[i].n > kvs[j].n
			}
			return kvs[i].k < kvs[j].k
		})
		for _, e := range kvs {
			fmt.Fprintf(out, "%s %d\n", e.k, e.n)
		}
		fmt.Fprintln(out)
		fmt.Fprintf(os.Stderr, "phase k%d %.4f\n", k, time.Since(t0).Seconds())
	}
	for _, s := range []string{"GGT", "GGTA", "GGTATT", "GGTATTTTAATT", "GGTATTTTAATTTATAGT"} {
		counts := count(seq, len(s))
		fmt.Fprintf(out, "%d\t%s\t(%d distinct)\n", counts[s], s, len(counts))
		fmt.Fprintf(os.Stderr, "phase k%d %.4f\n", len(s), time.Since(t0).Seconds())
	}
	fmt.Fprintf(os.Stderr, "phase total %.4f\n", time.Since(t0).Seconds())
}
