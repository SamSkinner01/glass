package main

import (
	"fmt"
	"os"
	"strconv"
	"sync"
)

// key is the key stored for entry i: a scrambled 32-bit number, so the keys aren't a dense range.
func key(i int) int {
	return i * 2654435761 % 4294967296
}

// scan looks up the keys of queries from..to; half of them are in the table.
func scan(table map[int]int, from, to, size int) (hits, sum int) {
	for q := from; q < to; q++ {
		if v, ok := table[key(q*7%(2*size))]; ok {
			hits++
			sum += v
		}
	}
	return hits, sum
}

func arg(i, def int) int {
	if len(os.Args) > i {
		if v, err := strconv.Atoi(os.Args[i]); err == nil {
			return v
		}
	}
	return def
}

func main() {
	size, workers := arg(1, 4_000_000), arg(2, 8)
	table := map[int]int{}
	for i := 0; i < size; i++ {
		table[key(i)] = i % 1000
	}
	lookups := 16 * size
	type result struct{ hits, sum int }
	results := make([]result, workers)
	var wg sync.WaitGroup
	for w := 0; w < workers; w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			h, s := scan(table, w*lookups/workers, (w+1)*lookups/workers, size)
			results[w] = result{h, s}
		}()
	}
	wg.Wait()
	hits, sum := 0, 0
	for _, r := range results {
		hits += r.hits
		sum += r.sum
	}
	fmt.Printf("%d entries, %d lookups, %d hits, sum %d\n", size, lookups, hits, sum)
}
