package main

import (
	"fmt"
	"os"
	"runtime"
	"strconv"
	"sync"
)

const (
	blockSize = 1000
	limit     = 10_000_000
)

type Best struct {
	Start, Steps, Total int
}

func collatzSteps(start int) int {
	n, steps := start, 0
	for n != 1 {
		if n%2 == 0 {
			n /= 2
		} else {
			n = 3*n + 1
		}
		steps++
	}
	return steps
}

func block(b int) Best {
	best := Best{Steps: -1}
	for i := b * blockSize; i < (b+1)*blockSize; i++ {
		start := i*2654435761%limit + 1
		steps := collatzSteps(start)
		best.Total += steps
		if steps > best.Steps {
			best.Start, best.Steps = start, steps
		}
	}
	return best
}

func main() {
	blocks := 40000
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			blocks = v
		}
	}
	results := make([]Best, blocks)
	jobs := make(chan int)
	var wg sync.WaitGroup
	for w := 0; w < runtime.NumCPU(); w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for b := range jobs {
				results[b] = block(b)
			}
		}()
	}
	for b := 0; b < blocks; b++ {
		jobs <- b
	}
	close(jobs)
	wg.Wait()
	best := Best{Steps: -1}
	checksum := 0
	for _, r := range results {
		best.Total += r.Total
		if r.Steps > best.Steps {
			best.Start, best.Steps = r.Start, r.Steps
		}
		checksum = (checksum*31 + r.Steps) % 1_000_000_007
	}
	fmt.Printf("%d blocks, %d steps in total, checksum %d\n", blocks, best.Total, checksum)
	fmt.Printf("longest chain: %d takes %d steps\n", best.Start, best.Steps)
}
