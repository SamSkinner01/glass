package main

import (
	"fmt"
	"os"
	"strconv"
)

type Tree struct {
	Left, Right *Tree
}

func make_(depth int) *Tree {
	if depth == 0 {
		return &Tree{&Tree{}, &Tree{}}
	}
	return &Tree{make_(depth - 1), make_(depth - 1)}
}

func (t *Tree) Check() int {
	if t.Left == nil {
		return 0
	}
	return 1 + t.Left.Check() + t.Right.Check()
}

func main() {
	n := 18
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			n = v
		}
	}
	maxDepth := n
	if maxDepth < 6 {
		maxDepth = 6
	}
	stretch := maxDepth + 1
	fmt.Printf("stretch tree of depth %d\t check: %d\n", stretch, make_(stretch).Check())
	longLived := make_(maxDepth)
	for depth := 4; depth <= maxDepth; depth += 2 {
		iterations := 1 << (maxDepth - depth + 4)
		sum := 0
		for i := 0; i < iterations; i++ {
			sum += make_(depth).Check()
		}
		fmt.Printf("%d\t trees of depth %d\t check: %d\n", iterations, depth, sum)
	}
	fmt.Printf("long lived tree of depth %d\t check: %d\n", maxDepth, longLived.Check())
}
