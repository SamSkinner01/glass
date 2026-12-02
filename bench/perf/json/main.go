package main

import (
	"encoding/json"
	"fmt"
	"io"
	"math"
	"os"
	"sort"
)

type Customer struct {
	ID      int    `json:"id"`
	Name    string `json:"name"`
	Country string `json:"country"`
	VIP     bool   `json:"vip"`
}

type Item struct {
	SKU       string  `json:"sku"`
	Qty       int     `json:"qty"`
	UnitPrice float64 `json:"unit_price"`
}

type Order struct {
	ID        int      `json:"id"`
	CreatedAt string   `json:"created_at"`
	Status    string   `json:"status"`
	Customer  Customer `json:"customer"`
	Items     []Item   `json:"items"`
	Tags      []string `json:"tags"`
	Note      *string  `json:"note"`
	Coupon    *string  `json:"coupon"`
}

type StatusCount struct {
	Status string `json:"status"`
	Orders int    `json:"orders"`
}

type CountryTotal struct {
	Country      string `json:"country"`
	Orders       int    `json:"orders"`
	RevenueCents int    `json:"revenue_cents"`
}

type CustomerTotal struct {
	ID           int    `json:"id"`
	Name         string `json:"name"`
	RevenueCents int    `json:"revenue_cents"`
}

type Report struct {
	Orders       int             `json:"orders"`
	Items        int             `json:"items"`
	WithCoupon   int             `json:"with_coupon"`
	WithNote     int             `json:"with_note"`
	ByStatus     []StatusCount   `json:"by_status"`
	Countries    []CountryTotal  `json:"countries"`
	TopCustomers []CustomerTotal `json:"top_customers"`
}

func orderCents(o *Order) int {
	sum := 0
	for _, it := range o.Items {
		sum += it.Qty * int(math.Round(it.UnitPrice*100))
	}
	return sum
}

func main() {
	data, err := io.ReadAll(os.Stdin)
	if err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
	var orders []Order
	if err := json.Unmarshal(data, &orders); err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
	r := Report{Orders: len(orders)}
	byStatus := map[string]int{}
	countries := map[string]*CountryTotal{}
	customers := map[int]*CustomerTotal{}
	for i := range orders {
		o := &orders[i]
		for _, it := range o.Items {
			r.Items += it.Qty
		}
		if o.Coupon != nil {
			r.WithCoupon++
		}
		if o.Note != nil {
			r.WithNote++
		}
		byStatus[o.Status]++
		if o.Status == "cancelled" || o.Status == "refunded" {
			continue
		}
		cents := orderCents(o)
		c := countries[o.Customer.Country]
		if c == nil {
			c = &CountryTotal{Country: o.Customer.Country}
			countries[o.Customer.Country] = c
		}
		c.Orders++
		c.RevenueCents += cents
		t := customers[o.Customer.ID]
		if t == nil {
			t = &CustomerTotal{ID: o.Customer.ID}
			customers[o.Customer.ID] = t
		}
		t.Name = o.Customer.Name
		t.RevenueCents += cents
	}
	for s, n := range byStatus {
		r.ByStatus = append(r.ByStatus, StatusCount{s, n})
	}
	sort.Slice(r.ByStatus, func(i, j int) bool { return r.ByStatus[i].Status < r.ByStatus[j].Status })
	for _, c := range countries {
		r.Countries = append(r.Countries, *c)
	}
	sort.Slice(r.Countries, func(i, j int) bool { return r.Countries[i].Country < r.Countries[j].Country })
	top := make([]CustomerTotal, 0, len(customers))
	for _, t := range customers {
		top = append(top, *t)
	}
	sort.Slice(top, func(i, j int) bool {
		if top[i].RevenueCents != top[j].RevenueCents {
			return top[i].RevenueCents > top[j].RevenueCents
		}
		return top[i].ID < top[j].ID
	})
	r.TopCustomers = top[:min(5, len(top))]
	out, err := json.Marshal(r)
	if err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
	os.Stdout.Write(append(out, '\n'))
}
