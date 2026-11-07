package netunnel

import (
	"errors"
	"io"
	"net"
	"net/netip"
	"strconv"
	"sync"
	"sync/atomic"
	"time"

	"gvisor.dev/gvisor/pkg/tcpip/adapters/gonet"
	"gvisor.dev/gvisor/pkg/tcpip/transport/tcp"
	"gvisor.dev/gvisor/pkg/tcpip/transport/udp"
	"gvisor.dev/gvisor/pkg/waiter"

	"github.com/apernet/hysteria/core/v2/client"
	coreErrs "github.com/apernet/hysteria/core/v2/errors"
)

// copyBufPool — пул буферов для io.CopyBuffer. 4 КиБ вместо дефолтных
// 32 КиБ io.Copy: при 64 TCP-relay (2 копии на каждый) экономия
// (32−4)×2×64 = 3.5 МиБ живой памяти. На throughput не влияет — данные
// всё равно уходят в QUIC-stream, который сам буферизует.
var copyBufPool = sync.Pool{
	New: func() any {
		buf := make([]byte, 4<<10)
		return &buf
	},
}

// udpBufPool — пул буферов для чтения UDP-датаграмм из gVisor-endpoint.
// Без пула каждый relayUDP аллоцировал 65535 байт навсегда (до конца
// жизни горутины) — при 32 relay это 2 МиБ, которые не возвращались в
// кучу, пока relay не закроется.
var udpBufPool = sync.Pool{
	New: func() any {
		buf := make([]byte, 65535)
		return &buf
	},
}

// maxTCPRelays/maxUDPRelays — раздельные потолки, выставляются
// applyRelayLimits по режиму памяти. Дефолты 64/32 —
// агрессивно низкие для iOS NE (~50 МиБ jetsam): каждый TCP relay
// стоит ~50–100 КиБ живой памяти (gVisor-буфера + goroutine stacks +
// io.CopyBuffer). Сверх лимита — TCP получает RST (клиент сам
// переподключится/отвалится на это конкретное соединение, остальной
// браузинг не страдает), UDP-датаграмма тихо дропается (как обычный
// packet loss, нормально для UDP).
const (
	defaultMaxTCPRelays = 64
	defaultMaxUDPRelays = 32
	defaultIdleTimeout  = 30 * time.Second
)

// Лимиты без jetsam (macOS и iOS-сборка на Mac, см.
// Config.MemoryConstrained): 300с — дефолт Happ, долгие соединения не
// рвутся; потолки с запасом на браузер с десятками вкладок и на DNS
// (каждый запрос — отдельный UDP-поток до idle timeout).
const (
	unconstrainedMaxRelays   = 2048
	unconstrainedIdleTimeout = 300 * time.Second
)

var (
	maxTCPRelays = int32(defaultMaxTCPRelays)
	maxUDPRelays = int32(defaultMaxUDPRelays)

	activeTCPRelays atomic.Int32
	activeUDPRelays atomic.Int32
)

// applyRelayLimits выставляет лимиты, которые реально читают
// tcpForwarderHandler/udpForwarderHandler/relayTCP/relayUDP, по режиму
// памяти (Config.MemoryConstrained). Раньше лимиты iPhone настраивались
// из UI (Settings → Performance) и приезжали из Rust; настройку убрали —
// значения подобраны на устройстве, менять их руками нет смысла, так что
// единственный источник теперь здесь.
func applyRelayLimits(cfg *Config) {
	if !cfg.MemoryConstrained {
		maxTCPRelays, maxUDPRelays = unconstrainedMaxRelays, unconstrainedMaxRelays
		tcpIdleTimeout, udpIdleTimeout = unconstrainedIdleTimeout, unconstrainedIdleTimeout
		return
	}
	maxTCPRelays, maxUDPRelays = defaultMaxTCPRelays, defaultMaxUDPRelays
	tcpIdleTimeout, udpIdleTimeout = defaultIdleTimeout, defaultIdleTimeout
}

// Реестр активных relay-соединений с временем создания — нужен, чтобы
// под реальным давлением памяти (см. evictOldestConn,
// netunnel.go::evictUnderMemoryPressurePeriodically) закрывать САМЫЕ
// СТАРЫЕ соединения, а не просто ждать, пока iOS убьёт всё расширение
// разом. До этого maxActiveRelays выше только не пускал НОВЫЕ
// соединения сверх потолка — старые при этом копились без разбора, raз
// открытые могли жить хоть до конца сессии. closeFn просто закрывает
// сторону(ы) net.Conn — существующие defer'ы в relayTCP/relayUDP сами
// разберут оставшуюся теardown-логику (ровно как при обычной ошибке
// чтения/записи), отдельного пути остановки не нужно.
type registeredConn struct {
	createdAt time.Time
	close     func()
}

var (
	connRegistryMu sync.Mutex
	connRegistry   = make(map[uint64]*registeredConn)
	nextConnID     uint64
)

func registerConn(closeFn func()) uint64 {
	connRegistryMu.Lock()
	defer connRegistryMu.Unlock()
	nextConnID++
	id := nextConnID
	connRegistry[id] = &registeredConn{createdAt: time.Now(), close: closeFn}
	return id
}

func unregisterConn(id uint64) {
	connRegistryMu.Lock()
	defer connRegistryMu.Unlock()
	delete(connRegistry, id)
}

// evictOldestConn закрывает самое долгоживущее активное соединение.
// Возвращает false, если эвиктить уже больше нечего.
func evictOldestConn() bool {
	connRegistryMu.Lock()
	var oldestID uint64
	var oldestTime time.Time
	found := false
	for id, c := range connRegistry {
		if !found || c.createdAt.Before(oldestTime) {
			oldestID, oldestTime, found = id, c.createdAt, true
		}
	}
	var closeFn func()
	if found {
		closeFn = connRegistry[oldestID].close
		delete(connRegistry, oldestID)
	}
	connRegistryMu.Unlock()
	if closeFn == nil {
		return false
	}
	closeFn()
	return true
}

// udpIdleTimeout — сколько ждать следующий пакет в UDP-"сессии" прежде
// чем её закрыть. 30с — агрессивно для iOS NE: DNS-запросы fire-and-
// forget (ответ за <1с), другие UDP-потоки (QUIC-inside-tunnel) имеют
// свой keepalive. Было 300с (дефолт Happ), что копило десятки мёртвых
// UDP-сессий при долгом браузинге. Настраивается из UI (applyRelayLimits).
var udpIdleTimeout = defaultIdleTimeout

// tcpForwarderHandler и udpForwarderHandler — обработчики для
// tcp.Forwarder/udp.Forwarder gVisor-стека (см. netunnel.go::StartTunnel,
// где они регистрируются через s.SetTransportProtocolHandler). Логика
// relay (дозвон через HyClient.TCP/UDP + io.Copy) — та же идея, что в
// app/internal/tun/server.go (sidecar-путь, tunHandler.NewConnection/
// NewPacketConnection), но точка входа другая: там — sing-tun's
// tun.Handler, здесь — gVisor's forwarder request.
//
// `stack.TransportEndpointID.LocalAddress`/`LocalPort` — это адрес
// НАЗНАЧЕНИЯ исходного пакета (с точки зрения стека, принимающего
// входящий SYN/датаграмму, "локальный" — это он сам, то есть та сторона,
// которую приложение пыталось достичь); `RemoteAddress`/`RemotePort` —
// отправитель внутри тоннеля. Дозваниваемся по Local*, а не Remote*.
//
// directDomains (обход VPN по доменам через DNS-сниффинг) здесь
// СОЗНАТЕЛЬНО не перенесён — по плану (docs/ARCHITECTURE.md, раздел
// macOS/NetworkExtension, Фаза 3) на NE-пути это становится статическим
// excludedRoutes на стороне Rust (config_gen.rs), а не runtime-сниффингом.

type bufferedConn struct {
	net.Conn
	initial []byte
}

func (c *bufferedConn) Read(b []byte) (int, error) {
	if len(c.initial) > 0 {
		n := copy(b, c.initial)
		c.initial = c.initial[n:]
		return n, nil
	}
	return c.Conn.Read(b)
}

func tcpForwarderHandler(h *TunnelHandle) func(*tcp.ForwarderRequest) {
	return func(r *tcp.ForwarderRequest) {
		if activeTCPRelays.Load() >= maxTCPRelays {
			r.Complete(true)
			return
		}

		id := r.ID()
		destIP, _ := netip.ParseAddr(id.LocalAddress.String())
		reqAddr := net.JoinHostPort(id.LocalAddress.String(), strconv.Itoa(int(id.LocalPort)))

		// Если это IPv6 и адрес прямой (RU bypass) или кандидат десинхронизации (YouTube/Discord):
		// На физическом интерфейсе в РФ зачастую нет связности IPv6 ("no route to host").
		// Мгновенный TCP RST заставляет Apple Happy Eyeballs v2 мгновенно (за 0 мс)
		// переключиться на IPv4, где ByeDPI split-at-SNI работает на полной скорости провайдера.
		if destIP.Is6() && h.router != nil && (h.router.isDesyncCandidate(destIP) || h.router.isDirect(destIP)) {
			r.Complete(true)
			return
		}

		// In-Tunnel Smart Routing: если целевой IP прямой (по GeoIP CIDR или DNS-кэшу ru_domains/desync_domains),
		// выпускаем напрямую через физический интерфейс.
		if h.router != nil && h.router.isDirect(destIP) {
			directConn, err := h.router.dialDirect("tcp", reqAddr)
			if err != nil {
				Logf("ROUTE", "TCP %s direct dial failed: %v", reqAddr, err)
				r.Complete(true)
				return
			}
			var wq waiter.Queue
			ep, tcpErr := r.CreateEndpoint(&wq)
			if tcpErr != nil {
				r.Complete(true)
				_ = directConn.Close()
				return
			}
			r.Complete(false)

			Logf("ROUTE", "TCP %s -> DIRECT (bypass/desync)", reqAddr)
			activeTCPRelays.Add(1)
			conn := gonet.NewTCPConn(&wq, ep)
			connID := registerConn(func() { _ = conn.Close() })
			go relayTCPDirect(connID, conn, directConn, h.router.isDesyncEnabled(), h.router.getDesyncDomains())
			return
		}

		// Для кандидатов десинхронизации (YouTube/Discord по подсетям или DNS):
		// перехватываем ClientHello и проверяем SNI, чтобы при совпадении направить
		// напрямую с ByeDPI split-at-SNI, а остальные сервисы (напр. Gemini) оставить в туннеле.
		if id.LocalPort == 443 && h.router != nil && h.router.isDesyncCandidate(destIP) {
			var wq waiter.Queue
			ep, tcpErr := r.CreateEndpoint(&wq)
			if tcpErr != nil {
				r.Complete(true)
				return
			}
			r.Complete(false)

			conn := gonet.NewTCPConn(&wq, ep)
			_ = conn.SetReadDeadline(time.Now().Add(1 * time.Second))
			buf := make([]byte, 2048)
			n, err := conn.Read(buf)
			_ = conn.SetReadDeadline(time.Time{})
			if err != nil || n == 0 {
				_ = conn.Close()
				return
			}
			initialData := buf[:n]

			sni, _, ok := extractSNI(initialData)
			if ok && isDesyncTarget(sni, h.router.getDesyncDomains()) {
				directConn, dErr := h.router.dialDirect("tcp", reqAddr)
				if dErr == nil {
					h.router.markDirectIP(destIP.String(), 600)
					activeTCPRelays.Add(1)
					connID := registerConn(func() { _ = conn.Close() })
					var wrappedConn net.Conn = &bufferedConn{Conn: conn, initial: initialData}
					Logf("ROUTE", "TCP %s -> DIRECT (ByeDPI: %s)", reqAddr, sni)
					go relayTCPDirect(connID, wrappedConn, directConn, true, h.router.getDesyncDomains())
					return
				}
				Logf("ROUTE", "TCP %s direct dial error: %v, falling back to tunnel", reqAddr, dErr)
			}

			// Если SNI не целевой (напр. gemini.google.com) или прямой дозвон не удался:
			hyConn, hyErr := h.getClient().TCP(reqAddr)
			if hyErr != nil {
				var dialErr coreErrs.DialError
				h.noteDialResult(errors.As(hyErr, &dialErr))
				Logf("ROUTE", "TCP %s -> TUNNEL dial error: %v", reqAddr, hyErr)
				_ = conn.Close()
				return
			}
			h.noteDialResult(true)

			activeTCPRelays.Add(1)
			connID := registerConn(func() { _ = conn.Close() })
			var wrappedConn net.Conn = &bufferedConn{Conn: conn, initial: initialData}
			if ok && sni != "" {
				Logf("ROUTE", "TCP %s (SNI: %s) -> TUNNEL", reqAddr, sni)
			} else {
				Logf("ROUTE", "TCP %s -> TUNNEL", reqAddr)
			}
			go relayTCP(connID, wrappedConn, hyConn)
			return
		}

		hyConn, err := h.getClient().TCP(reqAddr)
		if err != nil {
			// DialError — сервер жив и ответил, просто сам не дозвонился до
			// адреса (типичный случай — IPv6-сайт, а у выхода нет IPv6).
			// Раньше такая ошибка копила streak "мёртвого тоннеля" и через
			// reconnectFailThreshold рвала рабочее соединение реконнектом;
			// с IPv6 в тоннеле на iOS (до этого Swift его вообще не
			// заворачивал) таких отказов стало бы много. Браузер на RST
			// сразу откатывается на IPv4 (Happy Eyeballs).
			var dialErr coreErrs.DialError
			h.noteDialResult(errors.As(err, &dialErr))
			Logf("ROUTE", "TCP %s -> TUNNEL dial error: %v", reqAddr, err)
			r.Complete(true)
			return
		}
		h.noteDialResult(true)

		var wq waiter.Queue
		ep, tcpErr := r.CreateEndpoint(&wq)
		if tcpErr != nil {
			r.Complete(true)
			_ = hyConn.Close()
			return
		}
		r.Complete(false)

		activeTCPRelays.Add(1)
		conn := gonet.NewTCPConn(&wq, ep)
		connID := registerConn(func() { _ = conn.Close() })
		go relayTCP(connID, conn, hyConn)
	}
}

// tcpIdleTimeout — главный рычаг против накопления памяти при листании
// Reels: браузер держит HTTP keep-alive TCP-соединения от КАЖДОГО видео
// открытыми после загрузки — это живые (не мусорные) соединения, GC их
// не освободит. При 300с таймауте (старый дефолт) за 5 минут листания
// копилось 50-150 соединений × ~100 КиБ = 5-15 МиБ только в relay-
// overhead. 30с — соединения от видео 30-секундной давности уже мертвы,
// базовый RSS остаётся низким. Настраивается из UI (applyRelayLimits).
var tcpIdleTimeout = defaultIdleTimeout

// activityReader оборачивает io.Reader и отмечает время последнего
// успешного чтения — используется для отслеживания активности в обе
// стороны (от браузера и от сервера), io.Copy сам такой хук не даёт.
type activityReader struct {
	r    io.Reader
	last *atomic.Int64 // unix-нано последней активности
}

func (a *activityReader) Read(p []byte) (int, error) {
	n, err := a.r.Read(p)
	if n > 0 {
		a.last.Store(time.Now().UnixNano())
	}
	return n, err
}

func relayTCP(connID uint64, local net.Conn, remote io.ReadWriteCloser) {
	defer unregisterConn(connID)
	defer activeTCPRelays.Add(-1)
	defer local.Close()
	defer remote.Close()

	var lastActivity atomic.Int64
	lastActivity.Store(time.Now().UnixNano())

	copyErrChan := make(chan error, 2)
	go func() {
		bp := copyBufPool.Get().(*[]byte)
		_, copyErr := io.CopyBuffer(remote, &activityReader{r: local, last: &lastActivity}, *bp)
		copyBufPool.Put(bp)
		copyErrChan <- copyErr
	}()
	go func() {
		bp := copyBufPool.Get().(*[]byte)
		_, copyErr := io.CopyBuffer(local, &activityReader{r: remote, last: &lastActivity}, *bp)
		copyBufPool.Put(bp)
		copyErrChan <- copyErr
	}()

	idleTicker := time.NewTicker(10 * time.Second)
	defer idleTicker.Stop()
	for {
		select {
		case <-copyErrChan:
			return
		case <-idleTicker.C:
			if time.Since(time.Unix(0, lastActivity.Load())) > tcpIdleTimeout {
				// Закрываем local — оба io.Copy получат ошибку чтения/
				// записи, цикл выйдет на следующей итерации через
				// copyErrChan, остальную teardown-логику доделают defer'ы.
				_ = local.Close()
			}
		}
	}
}

func relayTCPDirect(connID uint64, local net.Conn, remote io.ReadWriteCloser, desyncEnabled bool, customDomains []string) {
	defer unregisterConn(connID)
	defer activeTCPRelays.Add(-1)
	defer local.Close()
	defer remote.Close()

	var lastActivity atomic.Int64
	lastActivity.Store(time.Now().UnixNano())

	copyErrChan := make(chan error, 2)
	go func() {
		bp := copyBufPool.Get().(*[]byte)
		var writer io.Writer = remote
		if desyncEnabled {
			writer = newDesyncRelayWriter(remote, customDomains)
		}
		_, copyErr := io.CopyBuffer(writer, &activityReader{r: local, last: &lastActivity}, *bp)
		copyBufPool.Put(bp)
		copyErrChan <- copyErr
	}()
	go func() {
		bp := copyBufPool.Get().(*[]byte)
		_, copyErr := io.CopyBuffer(local, &activityReader{r: remote, last: &lastActivity}, *bp)
		copyBufPool.Put(bp)
		copyErrChan <- copyErr
	}()

	idleTicker := time.NewTicker(10 * time.Second)
	defer idleTicker.Stop()
	for {
		select {
		case <-copyErrChan:
			return
		case <-idleTicker.C:
			if time.Since(time.Unix(0, lastActivity.Load())) > tcpIdleTimeout {
				_ = local.Close()
			}
		}
	}
}

func udpForwarderHandler(h *TunnelHandle) func(*udp.ForwarderRequest) bool {
	return func(r *udp.ForwarderRequest) bool {
		if activeUDPRelays.Load() >= maxUDPRelays {
			return false
		}

		id := r.ID()
		destIP, _ := netip.ParseAddr(id.LocalAddress.String())
		reqAddr := net.JoinHostPort(id.LocalAddress.String(), strconv.Itoa(int(id.LocalPort)))
		isDNS := id.LocalPort == 53

		var wq waiter.Queue
		ep, tcpErr := r.CreateEndpoint(&wq)
		if tcpErr != nil {
			return false
		}
		local := gonet.NewUDPConn(&wq, ep)

		// Российский/прямой UDP (не DNS): выпускаем напрямую через физический интерфейс
		if h.router != nil && !isDNS && h.router.isDirect(destIP) {
			// Для прямых доменов (например, YouTube при десинхронизации):
			// В РФ QUIC (UDP 443) на прямых соединениях блокируется ТСПУ.
			// Сброс UDP 443 ТОЛЬКО для direct-адресов заставляет клиента (YouTube)
			// мгновенно переключиться на TCP 443, где работает ByeDPI split-at-SNI.
			// Для остальных (VPN) направлений QUIC передаётся без ограничений.
			if id.LocalPort == 443 && h.router.isDesyncEnabled() {
				_ = local.Close()
				return false
			}
			directConn, err := h.router.dialDirectUDP(reqAddr)
			if err != nil {
				_ = local.Close()
				return false
			}
			activeUDPRelays.Add(1)
			connID := registerConn(func() { _ = local.Close() })
			go relayDirectUDP(connID, local, directConn)
			return true
		}

		// Сброс QUIC для кандидатов десинхронизации (YouTube/Discord) до входа в туннель:
		// это вынуждает клиент (YouTube) мгновенно перейти на TCP 443, где работает ByeDPI.
		if id.LocalPort == 443 && h.router != nil && h.router.isDesyncCandidate(destIP) {
			_ = local.Close()
			return false
		}

		rc, err := h.getClient().UDP()
		if err != nil {
			if isDNS && h.router != nil {
				directConn, dErr := h.router.dialDirectUDP(reqAddr)
				if dErr == nil {
					activeUDPRelays.Add(1)
					connID := registerConn(func() { _ = local.Close() })
					go relayDirectDNS(connID, local, directConn, h.router)
					return true
				}
			}
			h.noteDialResult(false)
			_ = local.Close()
			return false
		}
		h.noteDialResult(true)

		activeUDPRelays.Add(1)
		connID := registerConn(func() { _ = local.Close() })
		go relayUDP(connID, local, rc, reqAddr, h.router, isDNS)
		return true
	}
}

func relayUDP(connID uint64, local net.Conn, remote client.HyUDPConn, reqAddr string, router *ruRouter, isDNS bool) {
	defer unregisterConn(connID)
	defer activeUDPRelays.Add(-1)
	defer local.Close()
	defer remote.Close()

	copyErrChan := make(chan error, 2)
	go func() {
		bp := udpBufPool.Get().(*[]byte)
		defer udpBufPool.Put(bp)
		buf := *bp
		for {
			_ = local.SetReadDeadline(time.Now().Add(udpIdleTimeout))
			n, err := local.Read(buf)
			if err != nil {
				copyErrChan <- err
				return
			}
			if sendErr := remote.Send(append([]byte(nil), buf[:n]...), reqAddr); sendErr != nil {
				copyErrChan <- sendErr
				return
			}
		}
	}()
	go func() {
		for {
			bs, _, err := remote.Receive()
			if err != nil {
				copyErrChan <- err
				return
			}
			if isDNS && router != nil {
				router.observeDNSResponse(bs)
			}
			_ = local.SetWriteDeadline(time.Now().Add(udpIdleTimeout))
			if _, writeErr := local.Write(bs); writeErr != nil {
				copyErrChan <- writeErr
				return
			}
		}
	}()
	<-copyErrChan
}

func relayDirectUDP(connID uint64, local net.Conn, remote net.Conn) {
	defer unregisterConn(connID)
	defer activeUDPRelays.Add(-1)
	defer local.Close()
	defer remote.Close()

	copyErrChan := make(chan error, 2)
	go func() {
		bp := udpBufPool.Get().(*[]byte)
		defer udpBufPool.Put(bp)
		buf := *bp
		for {
			_ = local.SetReadDeadline(time.Now().Add(udpIdleTimeout))
			n, err := local.Read(buf)
			if err != nil {
				copyErrChan <- err
				return
			}
			_ = remote.SetWriteDeadline(time.Now().Add(udpIdleTimeout))
			if _, sendErr := remote.Write(buf[:n]); sendErr != nil {
				copyErrChan <- sendErr
				return
			}
		}
	}()
	go func() {
		bp := udpBufPool.Get().(*[]byte)
		defer udpBufPool.Put(bp)
		buf := *bp
		for {
			_ = remote.SetReadDeadline(time.Now().Add(udpIdleTimeout))
			n, err := remote.Read(buf)
			if err != nil {
				copyErrChan <- err
				return
			}
			_ = local.SetWriteDeadline(time.Now().Add(udpIdleTimeout))
			if _, sendErr := local.Write(buf[:n]); sendErr != nil {
				copyErrChan <- sendErr
				return
			}
		}
	}()
	<-copyErrChan
}

func relayDirectDNS(connID uint64, local net.Conn, remote net.Conn, router *ruRouter) {
	defer unregisterConn(connID)
	defer activeUDPRelays.Add(-1)
	defer local.Close()
	defer remote.Close()

	copyErrChan := make(chan error, 2)
	go func() {
		bp := udpBufPool.Get().(*[]byte)
		defer udpBufPool.Put(bp)
		buf := *bp
		for {
			_ = local.SetReadDeadline(time.Now().Add(udpIdleTimeout))
			n, err := local.Read(buf)
			if err != nil {
				copyErrChan <- err
				return
			}
			_ = remote.SetWriteDeadline(time.Now().Add(udpIdleTimeout))
			if _, sendErr := remote.Write(buf[:n]); sendErr != nil {
				copyErrChan <- sendErr
				return
			}
		}
	}()
	go func() {
		bp := udpBufPool.Get().(*[]byte)
		defer udpBufPool.Put(bp)
		buf := *bp
		for {
			_ = remote.SetReadDeadline(time.Now().Add(udpIdleTimeout))
			n, err := remote.Read(buf)
			if err != nil {
				copyErrChan <- err
				return
			}
			if router != nil {
				router.observeDNSResponse(buf[:n])
			}
			_ = local.SetWriteDeadline(time.Now().Add(udpIdleTimeout))
			if _, writeErr := local.Write(buf[:n]); writeErr != nil {
				copyErrChan <- writeErr
				return
			}
		}
	}()
	<-copyErrChan
}

