// binary-trees, after the Benchmarks Game Go #2 program: one goroutine per depth.
package main

import (
	"flag"
	"fmt"
	"glassspike/internal/prof"
	"os"
	"strconv"
	"sync"
	"time"
)

type Node struct{ left, right *Node }

func bottomUpTree(depth int) *Node {
	if depth <= 0 {
		return &Node{}
	}
	return &Node{bottomUpTree(depth - 1), bottomUpTree(depth - 1)}
}

func (n *Node) check() int {
	if n.left == nil {
		return 1
	}
	return 1 + n.left.check() + n.right.check()
}

const minDepth = 4

func main() {
	defer prof.Start()()
	flag.Parse()
	maxDepth := 21
	if flag.NArg() > 0 {
		maxDepth, _ = strconv.Atoi(flag.Arg(0))
	}
	t0 := time.Now()
	stretch := maxDepth + 1
	fmt.Printf("stretch tree of depth %d\t check: %d\n", stretch, bottomUpTree(stretch).check())
	longLived := bottomUpTree(maxDepth)

	n := (maxDepth-minDepth)/2 + 1
	iters := make([]int, n)
	checks := make([]int, n)
	var wg sync.WaitGroup
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			depth := minDepth + 2*i
			iterations := 1 << uint(maxDepth-depth+minDepth)
			check := 0
			for j := 0; j < iterations; j++ {
				check += bottomUpTree(depth).check()
			}
			iters[i] = iterations
			checks[i] = check
		}(i)
	}
	wg.Wait()
	for i := 0; i < n; i++ {
		fmt.Printf("%d\t trees of depth %d\t check: %d\n", iters[i], minDepth+2*i, checks[i])
	}
	fmt.Printf("long lived tree of depth %d\t check: %d\n", maxDepth, longLived.check())
	fmt.Fprintf(os.Stderr, "phase total %.4f\n", time.Since(t0).Seconds())
}
