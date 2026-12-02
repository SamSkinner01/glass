package main

import (
	"bufio"
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
)

type Sale struct {
	Region, Product string
	Qty             int
	Price           float64
}

type Summary struct {
	Region      string
	Orders      int
	Units       int
	Revenue     float64
	TopProduct  string
}

func parse(line string) (Sale, bool) {
	f := strings.Split(line, ",")
	if len(f) != 5 {
		return Sale{}, false
	}
	qty, err := strconv.Atoi(f[3])
	if err != nil {
		return Sale{}, false
	}
	price, err := strconv.ParseFloat(f[4], 64)
	if err != nil {
		return Sale{}, false
	}
	return Sale{f[1], f[2], qty, price}, true
}

func summarize(region string, rows []Sale) Summary {
	units := 0
	revenue := 0.0
	byProduct := map[string]int{}
	for _, r := range rows {
		units += r.Qty
		revenue += float64(r.Qty) * r.Price
		byProduct[r.Product] += r.Qty
	}
	top, topUnits := "", -1
	for k, v := range byProduct {
		if v > topUnits || (v == topUnits && k < top) {
			top, topUnits = k, v
		}
	}
	return Summary{region, len(rows), units, revenue, top}
}

func main() {
	sc := bufio.NewScanner(os.Stdin)
	groups := map[string][]Sale{}
	bad := 0
	sc.Scan()
	for sc.Scan() {
		if s, ok := parse(sc.Text()); ok {
			groups[s.Region] = append(groups[s.Region], s)
		} else {
			bad++
		}
	}
	summaries := make([]Summary, 0, len(groups))
	for k, v := range groups {
		summaries = append(summaries, summarize(k, v))
	}
	sort.Slice(summaries, func(i, j int) bool { return summaries[i].Region < summaries[j].Region })
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	for _, s := range summaries {
		fmt.Fprintf(w, "%s: %d orders, %d units, revenue %.2f, top %s\n", s.Region, s.Orders, s.Units, s.Revenue, s.TopProduct)
	}
	fmt.Fprintf(w, "skipped %d bad rows\n", bad)
}
