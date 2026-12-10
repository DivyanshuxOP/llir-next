package main

import "fmt"

func main() {
	var acc int64 = 0
	for i := int64(0); i < 10000; i++ {
		acc += i*3 + 1
	}
	fmt.Println(acc)
}
