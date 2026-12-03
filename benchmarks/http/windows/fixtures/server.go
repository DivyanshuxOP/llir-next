package main

import (
	"context"
	"encoding/json"
	"io"
	"net"
	"net/http"
	"os"
	"runtime"
	"strconv"
	"time"
)

type connCountKey struct{}

type jsonPayload struct {
	Ok    int      `json:"ok"`
	N     int      `json:"n"`
	Items []string `json:"items"`
}

func main() {
	runtime.GOMAXPROCS(4)
	port := "18080"
	if len(os.Args) > 2 {
		port = os.Args[2]
	}
	server := &http.Server{
		Addr: "127.0.0.1:" + port,
		ConnContext: func(ctx context.Context, _ net.Conn) context.Context {
			return context.WithValue(ctx, connCountKey{}, new(int))
		},
		Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			count := r.Context().Value(connCountKey{}).(*int)
			*count++
			closeConn := r.Close || *count >= 64
			if closeConn {
				w.Header().Set("Connection", "close")
			} else {
				w.Header().Set("Connection", "keep-alive")
			}
			w.Header().Set("X-Request-Id", r.Header.Get("X-Request-Id"))

			switch {
			case r.Method == "GET" && r.URL.Path == "/slow":
				time.Sleep(20 * time.Millisecond)
				w.Header().Set("Content-Type", "text/plain")
				w.Header().Set("Content-Length", "4")
				w.WriteHeader(http.StatusOK)
				_, _ = w.Write([]byte("slow"))
			case r.Method == "GET" && r.URL.Path == "/bench":
				w.Header().Set("Content-Type", "text/plain")
				w.Header().Set("Content-Length", "2")
				w.WriteHeader(http.StatusOK)
				_, _ = w.Write([]byte("ok"))
			case r.Method == "GET" && r.URL.Path == "/json":
				b, _ := json.Marshal(jsonPayload{Ok: 1, N: 42, Items: []string{"alpha", "beta", "gamma"}})
				w.Header().Set("Content-Type", "application/json")
				w.Header().Set("Content-Length", strconv.Itoa(len(b)))
				w.WriteHeader(http.StatusOK)
				_, _ = w.Write(b)
			case r.Method == "POST" && r.URL.Path == "/echo":
				b, _ := io.ReadAll(io.LimitReader(r.Body, 1<<20))
				w.Header().Set("Content-Type", "text/plain")
				w.Header().Set("Content-Length", strconv.Itoa(len(b)))
				w.WriteHeader(http.StatusOK)
				_, _ = w.Write(b)
			default:
				w.Header().Set("Content-Length", "0")
				w.WriteHeader(http.StatusNotFound)
			}
		}),
	}
	_ = server.ListenAndServe()
}
