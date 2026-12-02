package main

import (
	"fmt"
	"os"
	"strconv"
)

func inSet(cr, ci float64) bool {
	zr, zi := 0.0, 0.0
	for i := 0; i < 50; i++ {
		tr := zr*zr - zi*zi + cr
		zi = 2*zr*zi + ci
		zr = tr
		if zr*zr+zi*zi > 4 {
			return false
		}
	}
	return true
}

func main() {
	n := 4000
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			n = v
		}
	}
	count := 0
	for y := 0; y < n; y++ {
		ci := 2*float64(y)/float64(n) - 1
		for x := 0; x < n; x++ {
			cr := 2*float64(x)/float64(n) - 1.5
			if inSet(cr, ci) {
				count++
			}
		}
	}
	fmt.Printf("%dx%d: %d points in the set\n", n, n, count)
}
