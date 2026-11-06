//go:build !darwin

package netunnel

import (
	"net"
	"time"
)

func (r *ruRouter) dialDirect(network, address string) (net.Conn, error) {
	d := net.Dialer{Timeout: 10 * time.Second}
	return d.Dial(network, address)
}

func (r *ruRouter) dialDirectUDP(address string) (net.Conn, error) {
	d := net.Dialer{Timeout: 10 * time.Second}
	return d.Dial("udp", address)
}
