package main

import (
	"cmp"
	"fmt"
	"os"
	"slices"
	"strconv"
)

type Record struct {
	ID      int
	Name    string
	Score   int
	Balance float64
}

// next steps a 64-bit linear congruential generator and returns the top 31 bits.
func next(seed *uint64) uint64 {
	*seed = *seed*6364136223846793005 + 1442695040888963407
	return (*seed >> 33) & 0x7FFFFFFF
}

func names() []string {
	syllables := []string{"ka", "lo", "mi", "re", "su", "ta", "ve", "no", "pi", "da", "go", "be", "zu", "ri", "an", "el"}
	var out []string
	for _, a := range syllables {
		for _, b := range syllables {
			for _, c := range syllables {
				out = append(out, a+b+c)
			}
		}
	}
	return out
}

func show(r Record) string {
	return fmt.Sprintf("%d %s %d %.2f", r.ID, r.Name, r.Score, r.Balance)
}

func main() {
	n := 10_000_000
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			n = v
		}
	}
	names := names()
	seed := uint64(42)
	records := make([]Record, 0, n)
	for i := 0; i < n; i++ {
		name := names[next(&seed)%uint64(len(names))]
		score := int(next(&seed) % 1_000_000)
		balance := float64(next(&seed)%10_000_000) / 100
		records = append(records, Record{i, name, score, balance})
	}
	slices.SortFunc(records, func(a, b Record) int {
		return cmp.Or(cmp.Compare(a.Score, b.Score), cmp.Compare(a.ID, b.ID))
	})
	checksum := 0
	for _, r := range records {
		checksum = (checksum*31 + r.ID) % 1_000_000_007
	}
	fmt.Printf("%d records, checksum %d\n", len(records), checksum)
	for _, r := range records[:3] {
		fmt.Println(show(r))
	}
	for _, r := range records[len(records)-3:] {
		fmt.Println(show(r))
	}
}
