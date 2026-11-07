//go:build darwin

package netunnel

import (
	"net"
	"strings"
	"sync"
	"syscall"
	"time"

	"golang.org/x/sys/unix"
)

var (
	ifaceMu        sync.RWMutex
	cachedIfaceIdx int
	cachedIfaceAt  time.Time
)

// dialDirect открывает TCP соединение мимо VPN-туннеля.
// На macOS в NetworkExtension процесс расширения по умолчанию не заворачивается
// в собственный utun. Для гарантии выхода на физический интерфейс привязываем сокет
// через IP_BOUND_IF / IPV6_BOUND_IF (если физический интерфейс найден).
func (r *ruRouter) dialDirect(network, address string) (net.Conn, error) {
	ifaceIdx := getPhysicalInterfaceIndex()
	dialer := net.Dialer{
		Timeout:   10 * time.Second,
		KeepAlive: 30 * time.Second,
		Control: func(_, _ string, c syscall.RawConn) error {
			if ifaceIdx > 0 {
				_ = c.Control(func(fd uintptr) {
					// Пробуем привязать IPv4, а если сокет IPv6 — IPV6_BOUND_IF
					if err := unix.SetsockoptInt(int(fd), unix.IPPROTO_IP, unix.IP_BOUND_IF, ifaceIdx); err != nil {
						_ = unix.SetsockoptInt(int(fd), unix.IPPROTO_IPV6, unix.IPV6_BOUND_IF, ifaceIdx)
					}
				})
			}
			return nil
		},
	}
	conn, err := dialer.Dial(network, address)
	if err == nil {
		if tc, ok := conn.(*net.TCPConn); ok {
			_ = tc.SetNoDelay(true)
		}
	}
	return conn, err
}

func (r *ruRouter) dialDirectUDP(address string) (net.Conn, error) {
	ifaceIdx := getPhysicalInterfaceIndex()
	dialer := net.Dialer{
		Timeout: 10 * time.Second,
		Control: func(_, _ string, c syscall.RawConn) error {
			if ifaceIdx > 0 {
				_ = c.Control(func(fd uintptr) {
					if err := unix.SetsockoptInt(int(fd), unix.IPPROTO_IP, unix.IP_BOUND_IF, ifaceIdx); err != nil {
						_ = unix.SetsockoptInt(int(fd), unix.IPPROTO_IPV6, unix.IPV6_BOUND_IF, ifaceIdx)
					}
				})
			}
			return nil
		},
	}
	return dialer.Dial("udp", address)
}

// getPhysicalInterfaceIndex возвращает индекс активного физического сетевого адаптера (en0, en1...).
// Результат кэшируется на 5 секунд для снижения числа системных вызовов и экономии батареи.
func getPhysicalInterfaceIndex() int {
	ifaceMu.RLock()
	if time.Since(cachedIfaceAt) < 5*time.Second {
		idx := cachedIfaceIdx
		ifaceMu.RUnlock()
		return idx
	}
	ifaceMu.RUnlock()

	ifaceMu.Lock()
	defer ifaceMu.Unlock()

	// Двойная проверка после взятия эксклюзивного лока
	if time.Since(cachedIfaceAt) < 5*time.Second {
		return cachedIfaceIdx
	}

	cachedIfaceIdx = 0
	cachedIfaceAt = time.Now()

	ifaces, err := net.Interfaces()
	if err != nil {
		return 0
	}
	// Ищем первый активный интерфейс en (en0, en1...) или pdp_ip (сотовая сеть на iOS), не loopback и не utun
	for _, iface := range ifaces {
		if iface.Flags&net.FlagUp != 0 && iface.Flags&net.FlagLoopback == 0 {
			if strings.HasPrefix(iface.Name, "en") || strings.HasPrefix(iface.Name, "pdp_ip") {
				addrs, _ := iface.Addrs()
				if len(addrs) > 0 {
					cachedIfaceIdx = iface.Index
					return cachedIfaceIdx
				}
			}
		}
	}
	return 0
}
