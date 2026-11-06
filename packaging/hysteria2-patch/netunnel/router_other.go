//go:build !darwin

package netunnel

import "net"

func (r *ruRouter) dialDirect(network, address string) (net.Conn, error) {
	return net.Dial(network, address)
}

func (r *ruRouter) dialDirectUDP(address string) (net.Conn, error) {
	return net.Dial("udp", address)
}
