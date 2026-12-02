package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"net"
	"net/http"
	"os"
	"strconv"
	"sync"
)

const (
	addr    = "127.0.0.1:18431"
	clients = 8
)

type Item struct {
	SKU       string  `json:"sku"`
	Qty       int     `json:"qty"`
	UnitPrice float64 `json:"unit_price"`
}

type Order struct {
	ID         int    `json:"id"`
	CustomerID int    `json:"customer_id"`
	Items      []Item `json:"items"`
}

type Summary struct {
	ID         int `json:"id"`
	Items      int `json:"items"`
	TotalCents int `json:"total_cents"`
}

func handle(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.NotFound(w, r)
		return
	}
	var order Order
	if err := json.NewDecoder(r.Body).Decode(&order); err != nil {
		http.Error(w, err.Error(), http.StatusBadRequest)
		return
	}
	s := Summary{ID: order.ID}
	for _, it := range order.Items {
		s.Items += it.Qty
		s.TotalCents += it.Qty * int(math.Round(it.UnitPrice*100))
	}
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(s)
}

// makeOrder is the order a client sends as request number i.
func makeOrder(i int) Order {
	items := make([]Item, 1+i%4)
	for j := range items {
		items[j] = Item{
			SKU:       fmt.Sprintf("SKU-%d", (i*7+j)%500),
			Qty:       1 + (i+j)%5,
			UnitPrice: float64((i*13+j*7)%10000+99) / 100,
		}
	}
	return Order{ID: i, CustomerID: i % 1000, Items: items}
}

// client sends requests worker, worker+clients, ... below n.
func client(c *http.Client, worker, n int) (items, cents int, err error) {
	for i := worker; i < n; i += clients {
		body, err := json.Marshal(makeOrder(i))
		if err != nil {
			return 0, 0, err
		}
		resp, err := c.Post("http://"+addr+"/orders", "application/json", bytes.NewReader(body))
		if err != nil {
			return 0, 0, err
		}
		data, err := io.ReadAll(resp.Body)
		resp.Body.Close()
		if err != nil {
			return 0, 0, err
		}
		if resp.StatusCode != http.StatusOK {
			return 0, 0, fmt.Errorf("request %d: status %d: %s", i, resp.StatusCode, data)
		}
		var s Summary
		if err := json.Unmarshal(data, &s); err != nil {
			return 0, 0, err
		}
		if s.ID != i {
			return 0, 0, fmt.Errorf("request %d: answer for %d", i, s.ID)
		}
		items += s.Items
		cents += s.TotalCents
	}
	return items, cents, nil
}

func main() {
	n := 50000
	if len(os.Args) > 1 {
		if v, err := strconv.Atoi(os.Args[1]); err == nil {
			n = v
		}
	}
	ln, err := net.Listen("tcp", addr)
	if err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
	mux := http.NewServeMux()
	mux.HandleFunc("/orders", handle)
	go http.Serve(ln, mux)

	// Like the Glass client, a fresh connection per request.
	c := &http.Client{Transport: &http.Transport{DisableKeepAlives: true}}
	type result struct {
		items, cents int
		err          error
	}
	results := make([]result, clients)
	var wg sync.WaitGroup
	for w := 0; w < clients; w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			items, cents, err := client(c, w, n)
			results[w] = result{items, cents, err}
		}()
	}
	wg.Wait()
	items, cents := 0, 0
	for _, r := range results {
		if r.err != nil {
			fmt.Fprintln(os.Stderr, "error:", r.err)
			os.Exit(1)
		}
		items += r.items
		cents += r.cents
	}
	fmt.Printf("%d requests, %d items, %d cents\n", n, items, cents)
}
