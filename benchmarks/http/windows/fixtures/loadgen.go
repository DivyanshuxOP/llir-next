//go:build windows

package main

import (
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"runtime"
	"sort"
	"strconv"
	"sync"
	"sync/atomic"
	"syscall"
	"time"
)

type routeMetrics struct {
	Completed  int     `json:"completed"`
	RPS        float64 `json:"completed_rps"`
	P50        float64 `json:"latency_ms_p50"`
	P95        float64 `json:"latency_ms_p95"`
	P99        float64 `json:"latency_ms_p99"`
	Service95  float64 `json:"service_ms_p95"`
	Dispatch95 float64 `json:"dispatch_queue_ms_p95"`
}

type result struct {
	Rate                 int            `json:"offered_rate_rps"`
	Planned              int            `json:"planned"`
	Accepted             int            `json:"accepted"`
	Dropped              int            `json:"queue_dropped"`
	Completed            int            `json:"completed"`
	Uncompleted          int            `json:"uncompleted_at_end"`
	DrainTimeout         bool           `json:"drain_timeout"`
	DrainElapsed         float64        `json:"drain_elapsed_s"`
	GenerationElapsed    float64        `json:"generation_elapsed_s"`
	GenerationRate       float64        `json:"actual_generation_rate_rps"`
	Errors               map[string]int `json:"errors"`
	FirstResponseFailure string         `json:"first_response_failure,omitempty"`
	SchedulerLagP95      float64        `json:"scheduler_lag_ms_p95"`
	SchedulerLagMax      float64        `json:"scheduler_lag_ms_max"`
	Fast                 routeMetrics   `json:"fast"`
	Slow                 routeMetrics   `json:"slow"`
}

type observations struct {
	latency              [2][]float64
	service              [2][]float64
	dispatch             [2][]float64
	errors               map[string]int
	firstResponseFailure string
	completed            int
}

func percentile(values []float64, p float64) float64 {
	if len(values) == 0 {
		return 0
	}
	sort.Float64s(values)
	idx := int(float64(len(values)-1) * p)
	return values[idx] * 1000
}

func summarize(latency, service, dispatch []float64, seconds float64) routeMetrics {
	return routeMetrics{
		Completed:  len(latency),
		RPS:        float64(len(latency)) / seconds,
		P50:        percentile(latency, .50),
		P95:        percentile(latency, .95),
		P99:        percentile(latency, .99),
		Service95:  percentile(service, .95),
		Dispatch95: percentile(dispatch, .95),
	}
}

func waitUntil(due time.Time) {
	for {
		remaining := time.Until(due)
		if remaining <= 0 {
			return
		}
		if remaining > time.Millisecond {
			time.Sleep(remaining - time.Millisecond)
		} else {
			runtime.Gosched()
		}
	}
}

func main() {
	rate := flag.Int("rate", 1000, "offered requests per second")
	seconds := flag.Float64("seconds", 5, "arrival generation duration")
	timeout := flag.Duration("timeout", 2*time.Second, "per-request timeout")
	drainTimeout := flag.Duration("drain-timeout", 5*time.Second, "maximum response drain time")
	port := flag.Int("port", 19000, "server port")
	sourceCount := flag.Int("source-count", 16, "loopback source addresses")
	maxInFlight := flag.Int("max-inflight", 4096, "maximum simultaneous requests; excess arrivals are dropped")
	flag.Parse()
	if *rate <= 0 || *seconds <= 0 || *sourceCount < 1 || *sourceCount > 250 || *maxInFlight <= 0 {
		os.Exit(2)
	}

	timeBeginPeriod := syscall.NewLazyDLL("winmm.dll").NewProc("timeBeginPeriod")
	timeEndPeriod := syscall.NewLazyDLL("winmm.dll").NewProc("timeEndPeriod")
	if r, _, _ := timeBeginPeriod.Call(1); r != 0 {
		os.Exit(2)
	}
	defer timeEndPeriod.Call(1)

	var sourceNext atomic.Uint64
	transport := &http.Transport{
		MaxIdleConns:        *maxInFlight,
		MaxIdleConnsPerHost: *maxInFlight,
		MaxConnsPerHost:     *maxInFlight,
		IdleConnTimeout:     30 * time.Second,
		DialContext: func(ctx context.Context, network, address string) (net.Conn, error) {
			idx := sourceNext.Add(1) % uint64(*sourceCount)
			localIP := net.ParseIP("127.0.0." + strconv.Itoa(2+int(idx)))
			dialer := net.Dialer{LocalAddr: &net.TCPAddr{IP: localIP}}
			return dialer.DialContext(ctx, network, address)
		},
	}
	client := &http.Client{Transport: transport}
	defer transport.CloseIdleConnections()

	observed := observations{errors: map[string]int{"connect": 0, "timeout": 0, "http_status": 0, "validation": 0, "io": 0}}
	var lock sync.Mutex
	var slots = make(chan struct{}, *maxInFlight)
	var pending sync.WaitGroup
	var accepted, dropped atomic.Int64
	var schedulerLags []float64
	planned := int(float64(*rate) * *seconds)
	start := time.Now().Add(250 * time.Millisecond)

	for sequence := 0; sequence < planned; sequence++ {
		due := start.Add(time.Duration(sequence) * time.Second / time.Duration(*rate))
		waitUntil(due)
		lag := time.Since(due).Seconds()
		schedulerLags = append(schedulerLags, lag)
		select {
		case slots <- struct{}{}:
			accepted.Add(1)
			pending.Add(1)
			go func(sequence int, due time.Time) {
				defer pending.Done()
				defer func() { <-slots }()
				route := 0
				path := "/bench"
				if sequence%5 == 4 {
					route, path = 1, "/slow"
				}
				requestID := "mix-" + strconv.Itoa(sequence)
				ctx, cancel := context.WithTimeout(context.Background(), *timeout)
				defer cancel()
				req, err := http.NewRequestWithContext(ctx, http.MethodGet, "http://127.0.0.1:"+strconv.Itoa(*port)+path, nil)
				if err == nil {
					req.Header.Set("X-Request-Id", requestID)
				}
				began := time.Now()
				responseErrClass := ""
				if err == nil {
					var resp *http.Response
					resp, err = client.Do(req)
					if err == nil {
						body, readErr := io.ReadAll(io.LimitReader(resp.Body, 64))
						closeErr := resp.Body.Close()
						expectedBody := "ok"
						if route == 1 {
							expectedBody = "slow"
						}
						switch {
						case readErr != nil:
							err = fmt.Errorf("response body read failed: %w", readErr)
							responseErrClass = "io"
						case closeErr != nil:
							err = fmt.Errorf("response body close failed: %w", closeErr)
							responseErrClass = "io"
						case resp.StatusCode != http.StatusOK:
							err = fmt.Errorf("unexpected HTTP status %d", resp.StatusCode)
							responseErrClass = "http_status"
						case resp.Header.Get("X-Request-Id") != requestID:
							err = fmt.Errorf("request-id mismatch: expected %s got %s", requestID, resp.Header.Get("X-Request-Id"))
							responseErrClass = "validation"
						case string(body) != expectedBody:
							err = fmt.Errorf("body mismatch for %s: got %q", path, string(body))
							responseErrClass = "validation"
						}
					}
				}
				finished := time.Now()
				lock.Lock()
				defer lock.Unlock()
				if err != nil {
					if responseErrClass != "" {
						observed.errors[responseErrClass]++
						if observed.firstResponseFailure == "" {
							observed.firstResponseFailure = err.Error()
						}
					} else if ctx.Err() != nil {
						observed.errors["timeout"]++
					} else if opErr, ok := err.(*net.OpError); ok && opErr.Op == "dial" {
						observed.errors["connect"]++
					} else {
						observed.errors["io"]++
					}
					return
				}
				observed.completed++
				observed.latency[route] = append(observed.latency[route], finished.Sub(due).Seconds())
				observed.service[route] = append(observed.service[route], finished.Sub(began).Seconds())
				observed.dispatch[route] = append(observed.dispatch[route], began.Sub(due).Seconds())
			}(sequence, due)
		default:
			dropped.Add(1)
		}
	}
	generationDone := time.Now()
	drainStart := time.Now()
	done := make(chan struct{})
	go func() { pending.Wait(); close(done) }()
	drainTimeoutHit := false
	select {
	case <-done:
	case <-time.After(*drainTimeout):
		drainTimeoutHit = true
		transport.CloseIdleConnections()
		<-done
	}
	drainElapsed := time.Since(drainStart).Seconds()

	lock.Lock()
	fast := summarize(observed.latency[0], observed.service[0], observed.dispatch[0], *seconds)
	slow := summarize(observed.latency[1], observed.service[1], observed.dispatch[1], *seconds)
	completed := observed.completed
	errors := observed.errors
	firstResponseFailure := observed.firstResponseFailure
	lock.Unlock()
	generated := generationDone.Sub(start).Seconds() + 1/float64(*rate)
	if generated <= 0 {
		generated = *seconds
	}
	result := result{
		Rate: *rate, Planned: planned, Accepted: int(accepted.Load()), Dropped: int(dropped.Load()),
		Completed: completed, Uncompleted: max(0, int(accepted.Load())-completed-totalErrors(errors)),
		DrainTimeout: drainTimeoutHit, DrainElapsed: drainElapsed,
		GenerationElapsed: generated, GenerationRate: float64(planned) / generated,
		Errors: errors, FirstResponseFailure: firstResponseFailure, SchedulerLagP95: percentile(append([]float64(nil), schedulerLags...), .95),
		SchedulerLagMax: percentile(append([]float64(nil), schedulerLags...), 1.0), Fast: fast, Slow: slow,
	}
	encoded, _ := json.Marshal(result)
	_, _ = os.Stdout.Write(append(encoded, '\n'))
	_, _ = io.CopyN(io.Discard, os.Stdin, 1)
}

func totalErrors(errors map[string]int) int {
	total := 0
	for _, count := range errors {
		total += count
	}
	return total
}
