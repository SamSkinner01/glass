// JSON decode into typed structs with encoding/json, then sum fields.
package main

import (
	"encoding/json"
	"fmt"
	"glassspike/internal/prof"
	"os"
	"time"
	"unicode/utf8"
)

type Record struct {
	Name   string   `json:"name"`
	ID     int64    `json:"id"`
	Score  float64  `json:"score"`
	Active bool     `json:"active"`
	Tags   []string `json:"tags"`
	Note   *string  `json:"note"`
}

func main() {
	defer prof.Start()()
	t0 := time.Now()
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	var records []Record
	if err := json.Unmarshal(data, &records); err != nil {
		panic(err)
	}
	fmt.Fprintf(os.Stderr, "phase decode %.4f\n", time.Since(t0).Seconds())

	var idSum int64
	var scoreSum float64
	active, tags, notes, nameChars := 0, 0, 0, 0
	for i := range records {
		r := &records[i]
		idSum += r.ID
		scoreSum += r.Score
		if r.Active {
			active++
		}
		tags += len(r.Tags)
		if r.Note != nil {
			notes++
		}
		nameChars += utf8.RuneCountInString(r.Name)
	}
	fmt.Printf("records %d\n", len(records))
	fmt.Printf("id_sum %d\n", idSum)
	fmt.Printf("score_sum %.4f\n", scoreSum)
	fmt.Printf("active %d\n", active)
	fmt.Printf("tags %d\n", tags)
	fmt.Printf("notes %d\n", notes)
	fmt.Printf("name_chars %d\n", nameChars)
	fmt.Fprintf(os.Stderr, "phase total %.4f\n", time.Since(t0).Seconds())
}
