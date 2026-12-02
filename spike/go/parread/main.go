// Parallel read-only lookups in one shared map[string]int, one goroutine per core.
package main

import (
	"fmt"
	"glassspike/internal/prof"
	"os"
	"runtime"
	"strconv"
	"sync"
	"time"
)

func main() {
	defer prof.Start()()
	n, rounds := 5_000_000, 4
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	if len(os.Args) > 2 {
		rounds, _ = strconv.Atoi(os.Args[2])
	}
	t0 := time.Now()
	m := make(map[string]int)
	for i := 0; i < n; i++ {
		m["user:"+strconv.Itoa(i)] = i
	}
	fmt.Fprintf(os.Stderr, "phase build_map %.4f\n", time.Since(t0).Seconds())
	t1 := time.Now()
	keys := make([]string, n)
	for j := range keys {
		keys[j] = "user:" + strconv.Itoa((j*1_000_003)%n)
	}
	fmt.Fprintf(os.Stderr, "phase build_keys %.4f\n", time.Since(t1).Seconds())

	t2 := time.Now()
	workers := runtime.NumCPU()
	chunk := (n + workers - 1) / workers
	sums := make([]int, workers)
	var wg sync.WaitGroup
	for t := 0; t < workers; t++ {
		wg.Add(1)
		go func(t int) {
			defer wg.Done()
			lo, hi := t*chunk, min((t+1)*chunk, n)
			s := 0
			for r := 0; r < rounds; r++ {
				for _, k := range keys[lo:hi] {
					s += m[k]
				}
			}
			sums[t] = s
		}(t)
	}
	wg.Wait()
	total := 0
	for _, s := range sums {
		total += s
	}
	fmt.Fprintf(os.Stderr, "phase parallel_lookups %.4f\n", time.Since(t2).Seconds())
	fmt.Printf("total %d\n", total)
}
