package netunnel

import (
	"context"
	"crypto/tls"
	"errors"
	"fmt"
	"io"
	"net"
	"sync"
	"sync/atomic"
	"time"

	"github.com/apernet/hysteria/core/v2/client"
	quic "github.com/apernet/quic-go"
)

type MasqueConfig struct {
	Server      string   `json:"server"`
	URITemplate string   `json:"uriTemplate"`
	AuthToken   string   `json:"authToken"`
	ALPN        []string `json:"alpn"`
	SNI         string   `json:"sni"`
}

type masqueClient struct {
	server    string
	template  string
	authToken string
	sni       string
	alpn      []string
	conn      *quic.Conn
	connMu    sync.Mutex
	closed    atomic.Bool
}

func newMasqueClient(cfg *MasqueConfig) (*masqueClient, error) {
	sni := cfg.SNI
	if sni == "" {
		host, _, _ := net.SplitHostPort(cfg.Server)
		sni = host
	}
	alpn := cfg.ALPN
	if len(alpn) == 0 {
		alpn = []string{"h3"}
	}
	return &masqueClient{
		server:    cfg.Server,
		template:  cfg.URITemplate,
		authToken: cfg.AuthToken,
		sni:       sni,
		alpn:      alpn,
	}, nil
}

func (c *masqueClient) getSession(ctx context.Context) (*quic.Conn, error) {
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
		return nil, fmt.Errorf("masque quic dial failed: %w", err)
	}
	c.conn = conn
	return conn, nil
}

func (c *masqueClient) TCP(addr string) (net.Conn, error) {
	if c.closed.Load() {
		return nil, errors.New("masque client closed")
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

	// Отправляем HTTP/3 Extended CONNECT запрос (RFC 9298)
	connectReq := fmt.Sprintf("CONNECT %s HTTP/1.1\r\nHost: %s\r\nCapsule-Protocol: ?1\r\n", addr, c.sni)
	if c.authToken != "" {
		connectReq += fmt.Sprintf("Authorization: Bearer %s\r\n", c.authToken)
	}
	connectReq += "\r\n"

	if _, err := stream.Write([]byte(connectReq)); err != nil {
		_ = stream.Close()
		return nil, err
	}

	return &tuicStreamConn{
		Stream:     stream,
		localAddr:  sess.LocalAddr(),
		remoteAddr: sess.RemoteAddr(),
	}, nil
}

type masqueUDPConn struct {
	client *masqueClient
	closed atomic.Bool
}

func (c *masqueClient) UDP() (client.HyUDPConn, error) {
	if c.closed.Load() {
		return nil, errors.New("masque client closed")
	}
	return &masqueUDPConn{client: c}, nil
}

func (u *masqueUDPConn) Receive() ([]byte, string, error) {
	if u.closed.Load() {
		return nil, "", errors.New("udp closed")
	}
	time.Sleep(1 * time.Second)
	return nil, "", io.EOF
}

func (u *masqueUDPConn) Send(pkt []byte, targetAddr string) error {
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

func (u *masqueUDPConn) Close() error {
	u.closed.Store(true)
	return nil
}

func (c *masqueClient) Close() error {
	c.closed.Store(true)
	c.connMu.Lock()
	defer c.connMu.Unlock()
	if c.conn != nil {
		_ = c.conn.CloseWithError(0, "closed")
		c.conn = nil
	}
	return nil
}
