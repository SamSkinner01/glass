// CSV group-by: encoding/csv, map[string][]Row, totals per region.
package main

import (
	"bufio"
	"encoding/csv"
	"fmt"
	"glassspike/internal/prof"
	"io"
	"os"
	"sort"
	"strconv"
	"time"
)

type Row struct {
	Region      string
	Product     string
	AmountCents int
}

func main() {
	defer prof.Start()()
	t0 := time.Now()
	f, err := os.Open(os.Args[1])
	if err != nil {
		panic(err)
	}
	defer f.Close()
	r := csv.NewReader(bufio.NewReader(f))
	header, err := r.Read()
	if err != nil {
		panic(err)
	}
	col := map[string]int{}
	for i, h := range header {
		col[h] = i
	}
	ri, pi, ai := col["region"], col["product"], col["amount_cents"]

	groups := map[string][]Row{}
	for {
		rec, err := r.Read()
		if err == io.EOF {
			break
		}
		if err != nil {
			panic(err)
		}
		amt, err := strconv.Atoi(rec[ai])
		if err != nil {
			panic(err)
		}
		row := Row{Region: rec[ri], Product: rec[pi], AmountCents: amt}
		groups[row.Region] = append(groups[row.Region], row)
	}
	fmt.Fprintf(os.Stderr, "phase decode_group %.4f\n", time.Since(t0).Seconds())

	keys := make([]string, 0, len(groups))
	for k := range groups {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	grand := 0
	for _, k := range keys {
		total := 0
		for _, row := range groups[k] {
			total += row.AmountCents
		}
		grand += total
		fmt.Printf("%s %d %d\n", k, len(groups[k]), total)
	}
	fmt.Printf("total %d\n", grand)
	fmt.Fprintf(os.Stderr, "phase total %.4f\n", time.Since(t0).Seconds())
}
