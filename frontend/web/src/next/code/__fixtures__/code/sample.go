// Package hello says hello.
package hello

import "fmt"

type Greeter struct{ Name string }

func (g Greeter) Greet() string {
	return fmt.Sprintf("hello, %s", g.Name)
}
