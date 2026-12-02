package main

import (
	"fmt"
	"math"
	"os"
	"strconv"
)

func a(i, j int) float64 {
	ij := i + j
	return 1.0 / float64(ij*(ij+1)/2+i+1)
}

func mulAv(v []float64) []float64 {
	out := make([]float64, 0, len(v))
	for i := range v {
		sum := 0.0
		for j := range v {
			sum += a(i, j) * v[j]
		}
		out = append(out, sum)
	}
	return out
}

func mulAtv(v []float64) []float64 {
	out := make([]float64, 0, len(v))
	for i := range v {
		sum := 0.0
		for j := range v {
			sum += a(j, i) * v[j]
		}
		out = append(out, sum)
	}
	return out
}

func mulAtAv(v []float64) []float64 {
	return mulAtv(mulAv(v))
}

func main() {
	n := 2000
	if len(os.Args) > 1 {
		if x, err := strconv.Atoi(os.Args[1]); err == nil {
			n = x
		}
	}
	u := make([]float64, n)
	for i := range u {
		u[i] = 1
	}
	var v []float64
	for i := 0; i < 10; i++ {
		v = mulAtAv(u)
		u = mulAtAv(v)
	}
	var vbv, vv float64
	for i := 0; i < n; i++ {
		vbv += u[i] * v[i]
		vv += v[i] * v[i]
	}
	fmt.Printf("%.9f\n", math.Sqrt(vbv/vv))
}
