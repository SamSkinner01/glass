// Package prof writes a CPU profile when GOSPIKE_CPUPROFILE is set (analysis only; the
// timed runs leave it unset).
package prof

import (
	"os"
	"runtime/pprof"
)

func Start() func() {
	path := os.Getenv("GOSPIKE_CPUPROFILE")
	if path == "" {
		return func() {}
	}
	f, err := os.Create(path)
	if err != nil {
		panic(err)
	}
	if err := pprof.StartCPUProfile(f); err != nil {
		panic(err)
	}
	return func() { pprof.StopCPUProfile(); f.Close() }
}
