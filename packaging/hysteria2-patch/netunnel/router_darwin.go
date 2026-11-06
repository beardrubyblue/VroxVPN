//go:build darwin

package netunnel

import (
	"net"
	"strings"
	"syscall"

	"golang.org/x/sys/unix"
)

// dialDirect открывает TCP соединение мимо VPN-туннеля.
// На macOS в NetworkExtension процесс расширения по умолчанию не заворачивается
// в собственный utun. Для гарантии выхода на физический интерфейс привязываем сокет
// через IP_BOUND_IF (если физический интерфейс найден).
func (r *ruRouter) dialDirect(network, address string) (net.Conn, error) {
	dialer := net.Dialer{
		Control: func(_, _ string, c syscall.RawConn) error {
			if iface, err := getPhysicalInterface(); err == nil && iface != nil {
				var setErr error
				_ = c.Control(func(fd uintptr) {
					setErr = unix.SetsockoptInt(int(fd), unix.IPPROTO_IP, unix.IP_BOUND_IF, iface.Index)
				})
				return setErr
			}
			return nil
		},
	}
	return dialer.Dial(network, address)
}

func (r *ruRouter) dialDirectUDP(address string) (net.Conn, error) {
	dialer := net.Dialer{
		Control: func(_, _ string, c syscall.RawConn) error {
			if iface, err := getPhysicalInterface(); err == nil && iface != nil {
				var setErr error
				_ = c.Control(func(fd uintptr) {
					setErr = unix.SetsockoptInt(int(fd), unix.IPPROTO_IP, unix.IP_BOUND_IF, iface.Index)
				})
				return setErr
			}
			return nil
		},
	}
	return dialer.Dial("udp", address)
}

func getPhysicalInterface() (*net.Interface, error) {
	ifaces, err := net.Interfaces()
	if err != nil {
		return nil, err
	}
	// Ищем первый активный интерфейс en (en0, en1...), не loopback и не utun
	for _, iface := range ifaces {
		if iface.Flags&net.FlagUp != 0 && iface.Flags&net.FlagLoopback == 0 {
			if strings.HasPrefix(iface.Name, "en") {
				addrs, _ := iface.Addrs()
				if len(addrs) > 0 {
					return &iface, nil
				}
			}
		}
	}
	return nil, nil
}
