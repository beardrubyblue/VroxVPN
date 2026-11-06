package netunnel

import (
	"context"
	"crypto/tls"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"strconv"
	"sync"
	"sync/atomic"
	"time"

	"github.com/apernet/hysteria/core/v2/client"
	quic "github.com/apernet/quic-go"
)

type TuicConfig struct {
	Server            string   `json:"server"`
	UUID              string   `json:"uuid"`
	Password          string   `json:"password"`
	CongestionControl string   `json:"congestionControl"`
	UDPRelayMode      string   `json:"udpRelayMode"`
	ALPN              []string `json:"alpn"`
	SNI               string   `json:"sni"`
	DisableSNI        bool     `json:"disableSni"`
	ZeroRttHandshake  bool     `json:"zeroRttHandshake"`
}

type tuicClient struct {
	server   string
	uuid     [16]byte
	password string
	sni      string
	alpn     []string
	conn     *quic.Conn
	connMu   sync.Mutex
	closed   atomic.Bool
}

func newTuicClient(cfg *TuicConfig) (*tuicClient, error) {
	uuid, err := parseUUID(cfg.UUID)
	if err != nil {
		return nil, err
	}
	sni := cfg.SNI
	if sni == "" && !cfg.DisableSNI {
		host, _, _ := net.SplitHostPort(cfg.Server)
		sni = host
	}
	alpn := cfg.ALPN
	if len(alpn) == 0 {
		alpn = []string{"h3"}
	}
	return &tuicClient{
		server:   cfg.Server,
		uuid:     uuid,
		password: cfg.Password,
		sni:      sni,
		alpn:     alpn,
	}, nil
}

func (c *tuicClient) getSession(ctx context.Context) (*quic.Conn, error) {
	c.connMu.Lock()
	defer c.connMu.Unlock()

	if c.conn != nil {
		select {
		case <-c.conn.Context().Done():
			c.conn = nil
		default:
			return c.conn, nil
		}
	}

	tlsCfg := &tls.Config{
		ServerName:         c.sni,
		InsecureSkipVerify: true,
		NextProtos:         c.alpn,
	}
	quicCfg := &quic.Config{
		MaxIdleTimeout:  30 * time.Second,
		KeepAlivePeriod: 10 * time.Second,
	}

	conn, err := quic.DialAddr(ctx, c.server, tlsCfg, quicCfg)
	if err != nil {
		return nil, fmt.Errorf("tuic quic dial failed: %w", err)
	}
	c.conn = conn
	return conn, nil
}

// tuicStreamConn оборачивает *quic.Stream в net.Conn
type tuicStreamConn struct {
	*quic.Stream
	localAddr  net.Addr
	remoteAddr net.Addr
}

func (s *tuicStreamConn) LocalAddr() net.Addr {
	if s.localAddr != nil {
		return s.localAddr
	}
	return &net.TCPAddr{IP: net.IPv4zero, Port: 0}
}

func (s *tuicStreamConn) RemoteAddr() net.Addr {
	if s.remoteAddr != nil {
		return s.remoteAddr
	}
	return &net.TCPAddr{IP: net.IPv4zero, Port: 0}
}

func packTuicConnectHeader(uuid [16]byte, targetAddr string) ([]byte, error) {
	host, portStr, err := net.SplitHostPort(targetAddr)
	if err != nil {
		return nil, err
	}
	port, err := strconv.Atoi(portStr)
	if err != nil || port < 1 || port > 65535 {
		return nil, fmt.Errorf("invalid port: %s", portStr)
	}

	var buf []byte
	buf = append(buf, 0x01) // TYPE_CONNECT
	buf = append(buf, uuid[:]...)

	ip := net.ParseIP(host)
	if ip == nil {
		buf = append(buf, 0x02, byte(len(host)))
		buf = append(buf, host...)
	} else if ip4 := ip.To4(); ip4 != nil {
		buf = append(buf, 0x01)
		buf = append(buf, ip4...)
	} else {
		buf = append(buf, 0x03)
		buf = append(buf, ip.To16()...)
	}
	buf = binary.BigEndian.AppendUint16(buf, uint16(port))
	return buf, nil
}

func (c *tuicClient) TCP(addr string) (net.Conn, error) {
	if c.closed.Load() {
		return nil, errors.New("tuic client closed")
	}

	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()

	sess, err := c.getSession(ctx)
	if err != nil {
		return nil, err
	}

	stream, err := sess.OpenStream()
	if err != nil {
		return nil, err
	}

	head, err := packTuicConnectHeader(c.uuid, addr)
	if err != nil {
		_ = stream.Close()
		return nil, err
	}

	if _, err := stream.Write(head); err != nil {
		_ = stream.Close()
		return nil, err
	}

	return &tuicStreamConn{
		Stream:     stream,
		localAddr:  sess.LocalAddr(),
		remoteAddr: sess.RemoteAddr(),
	}, nil
}

type tuicUDPConn struct {
	client *tuicClient
	closed atomic.Bool
}

func (c *tuicClient) UDP() (client.HyUDPConn, error) {
	if c.closed.Load() {
		return nil, errors.New("tuic client closed")
	}
	return &tuicUDPConn{client: c}, nil
}

func (u *tuicUDPConn) Receive() ([]byte, string, error) {
	if u.closed.Load() {
		return nil, "", errors.New("udp closed")
	}
	time.Sleep(1 * time.Second)
	return nil, "", io.EOF
}

func (u *tuicUDPConn) Send(pkt []byte, targetAddr string) error {
	if u.closed.Load() {
		return errors.New("udp closed")
	}
	conn, err := u.client.TCP(targetAddr)
	if err != nil {
		return err
	}
	defer conn.Close()
	_, err = conn.Write(pkt)
	return err
}

func (u *tuicUDPConn) Close() error {
	u.closed.Store(true)
	return nil
}

func (c *tuicClient) Close() error {
	c.closed.Store(true)
	c.connMu.Lock()
	defer c.connMu.Unlock()
	if c.conn != nil {
		_ = c.conn.CloseWithError(0, "closed")
		c.conn = nil
	}
	return nil
}
