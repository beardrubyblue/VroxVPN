import Darwin
import GoNetunnel
import NetworkExtension
import os.log

/// Память ЭТОГО процесса (.appex) в байтах — через task_vm_info.
/// phys_footprint, НЕ mach_task_basic_info.resident_size (старая версия
/// этой функции читала именно его — то же, что показывает Activity
/// Monitor по умолчанию, но это НЕ та метрика, по которой iOS принимает
/// решение об OOM-убийстве NE-расширения). phys_footprint — это именно
/// то число, по которому jetsam считает лимит (~50МБ): учитывает сжатую
/// память и purgeable-состояние так, как делает сам kernel, а
/// resident_size может ОТСТАВАТЬ от реальности — Go на Darwin возвращает
/// память через madvise(MADV_FREE), который не сразу убирает страницы из
/// resident_size (ядро держит их "на всякий случай" до реального
/// переиспользования), из-за чего наш собственный индикатор показывал
/// "память не падает" даже после реального освобождения на стороне Go
/// (см. netunnel.go::reclaimMemoryPeriodically). phys_footprint
/// отражает это куда точнее. Безопасно дёргать на себе (mach_task_self_)
/// без особых entitlement — ограничения task_for_pid на чужие процессы
/// здесь не применимы, это "self" frame.
func currentRSSBytes() -> UInt64 {
    var info = task_vm_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
    let kerr: kern_return_t = withUnsafeMutablePointer(to: &info) { ptr -> kern_return_t in
        ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
            task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
        }
    }
    return kerr == KERN_SUCCESS ? UInt64(info.phys_footprint) : 0
}

/// CIDR-строка ("192.168.0.0/16") → dotted-decimal маска подсети —
/// `NEIPv4Route` ждёт явную маску, не длину префикса (в отличие от
/// IPv6-варианта, где у Apple есть networkPrefixLength). Источник
/// строк — config_gen.rs::generate_excluded_routes, формат гарантирован
/// этой же функцией на Rust-стороне, поэтому парсинг здесь минимальный.
private func ipv4SubnetMask(prefixLength: Int) -> String {
    guard prefixLength >= 0, prefixLength <= 32 else { return "255.255.255.255" }
    let mask: UInt32 = prefixLength == 0 ? 0 : (0xFFFF_FFFF << (32 - prefixLength))
    return "\((mask >> 24) & 0xFF).\((mask >> 16) & 0xFF).\((mask >> 8) & 0xFF).\(mask & 0xFF)"
}

private func parseIPv4ExcludedRoutes(_ cidrs: [String]) -> [NEIPv4Route] {
    cidrs.compactMap { cidr in
        let parts = cidr.split(separator: "/")
        guard parts.count == 2, let prefixLength = Int(parts[1]) else { return nil }
        return NEIPv4Route(destinationAddress: String(parts[0]), subnetMask: ipv4SubnetMask(prefixLength: prefixLength))
    }
}

private func parseIPv6ExcludedRoutes(_ cidrs: [String]) -> [NEIPv6Route] {
    cidrs.compactMap { cidr in
        let parts = cidr.split(separator: "/")
        guard parts.count == 2, let prefixLength = Int(parts[1]) else { return nil }
        return NEIPv6Route(destinationAddress: String(parts[0]), networkPrefixLength: NSNumber(value: prefixLength))
    }
}

/// Хост для netunnel (см. packaging/hysteria2-patch/netunnel/) —
/// gVisor-стек + hysteria2-клиент без настоящего TUN-устройства, собран
/// через `gomobile bind` в GoNetunnel.xcframework (см. ../build-go-
/// framework.sh). Здесь — только relay: пакеты из packetFlow в Go,
/// пакеты из Go в packetFlow. Сам протокол/TLS/QUIC полностью внутри Go.
///
/// Вызовы в Go-биндинг используют `try`, а не явный `NSErrorPointer` —
/// Swift-импортер Objective-C автоматически мостит методы вида
/// `- (T)foo:(NSError**)error` (NSError** последним параметром,
/// nullable-результат как индикатор неудачи) в `func foo() throws -> T`
/// (см. сгенерированный Netunnel.objc.h).
class PacketTunnelProvider: NEPacketTunnelProvider {
    /// hysteria2 или WireGuard/AmneziaWG — Go выбирает по полю "protocol"
    /// конфига (netunnel/tunnel.go::Start), методы у обоих одинаковые.
    private var tunnelHandle: (any NetunnelTunnelProtocol)?
    private let log = OSLog(subsystem: "com.vroxory.vpn.tunnel", category: "PacketTunnelProvider")

    /// Работаем ли под iOS jetsam (~50МБ) — только на настоящем
    /// iPhone/iPad. iOS-сборка из TestFlight ставится и на Apple Silicon
    /// Mac (`isiOSAppOnMac`): код там компилируется как iOS, но потолка
    /// памяти нет. Решать это при компиляции (build-тег в Go,
    /// `target_os` в Rust) было ошибкой — на Mac работали iOS-механизмы
    /// экономии памяти и рвали соединения (Claude бесконечно
    /// переподключался). Решаем здесь, во время работы, и передаём в Go
    /// (`netunnel.Config.MemoryConstrained`).
    private static var isMemoryConstrained: Bool {
        !ProcessInfo.processInfo.isiOSAppOnMac
    }

    /// App Group, общая с приложением: сюда Go пишет историю трафика по
    /// дням (netunnel/history.go), приложение читает её же
    /// (traffic_history.rs). Должна совпадать с entitlements обоих
    /// таргетов и с `APP_GROUP_ID` в Rust.
    private static let appGroupID = "group.com.vroxory.vpn"

    private static var historyPath: String? {
        FileManager.default
            .containerURL(forSecurityApplicationGroupIdentifier: appGroupID)?
            .appendingPathComponent("traffic_history.json")
            .path
    }

    /// Маска подсети IPv4 из длины префикса: 24 → "255.255.255.0".
    private static func subnetMask(prefix: Int) -> String {
        let bits: UInt32 = prefix <= 0 ? 0 : UInt32.max << UInt32(32 - min(prefix, 32))
        return [24, 16, 8, 0].map { String((bits >> UInt32($0)) & 0xFF) }.joined(separator: ".")
    }

    /// DNS тоннеля — DNS-over-HTTPS (Cloudflare) средствами самой iOS.
    /// Раньше был обычный UDP-DNS на 1.1.1.1/8.8.8.8: каждый запрос —
    /// отдельный UDP-relay в netunnel (живёт до idle timeout), а на iPhone
    /// их не больше 32 (handler.go) — при активном сёрфинге DNS забивал
    /// лимит, и новые запросы отбрасывались. DoH идёт одним переиспользуемым
    /// TCP-соединением и заодно шифрует участок «VPN-сервер → резолвер».
    /// `servers` — IP для доступа к самому DoH-серверу (без них его имя
    /// пришлось бы резолвить обычным DNS). Оба адреса маршрутизируются в
    /// тоннель, как и раньше 1.1.1.1.
    /// С тумблером «Texstor network» Rust кладёт в конфиг `dnsServers`/
    /// `dnsURL` (config_gen/ne/corp.rs) — тот же DoH, но на корпоративный
    /// CoreDNS, который знает внутренние имена Texstor.
    private static func makeDNSSettings(configJSON: String) -> NEDNSSettings {
        let config = (try? JSONSerialization.jsonObject(with: Data(configJSON.utf8))) as? [String: Any]
        let servers = (config?["dnsServers"] as? [String]) ?? ["1.1.1.1", "1.0.0.1"]
        let url = config?["dnsURL"] as? String
        if let url, let serverURL = URL(string: url), !url.isEmpty {
            let doh = NEDNSOverHTTPSSettings(servers: servers)
            doh.serverURL = serverURL
            return doh
        }
        return NEDNSSettings(servers: servers)
    }

    /// IPv6 в тоннель — только если в конфиге есть `inet6Addr` (hysteria2,
    /// config_gen/ne/mod.rs; у WireGuard его нет — как и на Android).
    /// Раньше ipv6Settings не задавались вовсе, хотя Rust присылал и
    /// inet6Addr, и ipv6Exclude, а gVisor-стек в Go IPv6 поднимал: в сети с
    /// IPv6 (сотовая у части операторов, домашний Wi-Fi) весь IPv6-трафик
    /// шёл МИМО VPN с российского адреса — сайты (Google и т.п.) по нему
    /// видели Россию при «подключённом» VPN. Найдено при разборе «Gemini
    /// не поддерживается в вашей стране».
    private static func makeIPv6Settings(configJSON: String, excluded: [String]) -> NEIPv6Settings? {
        let config = (try? JSONSerialization.jsonObject(with: Data(configJSON.utf8))) as? [String: Any]
        guard let cidr = config?["inet6Addr"] as? String else { return nil }
        let parts = cidr.split(separator: "/")
        guard parts.count == 2, let prefix = Int(parts[1]) else { return nil }
        let ipv6 = NEIPv6Settings(addresses: [String(parts[0])], networkPrefixLengths: [NSNumber(value: prefix)])
        ipv6.includedRoutes = [NEIPv6Route.default()]
        ipv6.excludedRoutes = parseIPv6ExcludedRoutes(excluded)
        return ipv6
    }

    /// Добавляет в JSON-конфиг от Rust то, что знает только расширение:
    /// `memoryConstrained` и `historyPath`. Если JSON не разобрался —
    /// отдаём как есть: Go без полей считает режим ограниченным
    /// (безопасно для iPhone) и просто не пишет историю.
    private static func withEnvironment(_ configJSON: String) -> String {
        guard var config = (try? JSONSerialization.jsonObject(with: Data(configJSON.utf8))) as? [String: Any] else {
            return configJSON
        }
        config["memoryConstrained"] = isMemoryConstrained
        config["historyPath"] = historyPath
        guard let data = try? JSONSerialization.data(withJSONObject: config) else { return configJSON }
        return String(decoding: data, as: UTF8.self)
    }

    override func startTunnel(
        options: [String: NSObject]?,
        completionHandler: @escaping (Error?) -> Void
    ) {
        guard let protocolConfig = self.protocolConfiguration as? NETunnelProviderProtocol,
              let providerConfig = protocolConfig.providerConfiguration,
              let configJSON = providerConfig["configJSON"] as? String
        else {
            completionHandler(NSError(
                domain: "com.vroxory.vpn.tunnel",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "providerConfiguration.configJSON отсутствует"]
            ))
            return
        }

        // NetunnelStart — свободная C-функция (FOUNDATION_EXPORT), а
        // не Objective-C метод: автомост NSError** → throws у Swift-
        // импортёра действует только для ObjC-методов класса (writePacket/
        // readPacket/stop ниже — методы, поэтому там `try` работает),
        // для свободных функций нужен явный NSErrorPointer.
        var startErr: NSError?
        let tunnelConfigJSON = Self.withEnvironment(configJSON)
        guard let handle = NetunnelStart(tunnelConfigJSON, &startErr) else {
            let error = startErr ?? NSError(
                domain: "com.vroxory.vpn.tunnel",
                code: 2,
                userInfo: [NSLocalizedDescriptionKey: "StartTunnel вернул nil без ошибки"]
            )
            os_log("netunnel.StartTunnel завершился ошибкой: %{public}@", log: log, type: .error, error.localizedDescription)
            completionHandler(error)
            return
        }
        self.tunnelHandle = handle
        NetunnelLog("INFO", "NE: packet tunnel started")

        // Сетевые настройки тоннеля. killswitch под NE (см.
        // docs/ARCHITECTURE.md, Фаза 4) — это includedRoutes=[default]
        // ниже, не includeAllNetworks (тот специально убран — подтверждено
        // вживую, что он блокирует и собственный трафик тоннеля до того,
        // как тоннель поднялся, см. ARCHITECTURE.md). Весь трафик идёт
        // через тоннель по умолчанию, без отдельного pf-ruleset, который
        // был нужен в удалённом sidecar-пути.
        // inet4Addr приходит как CIDR ("100.100.100.101/30", формат
        // config_gen.rs::generate_provider_config_json) — NEIPv4Settings/
        // tunnelRemoteAddress ждут чистый адрес без префикса, без этого
        // падает с "Invalid IPv4 address"/"Invalid NETunnelNetworkSettings
        // tunnelRemoteAddress" (проверено вживую).
        let inet4CIDR = (providerConfig["inet4Addr"] as? String) ?? "100.100.100.101/30"
        let inet4 = inet4CIDR.split(separator: "/").first.map(String.init) ?? inet4CIDR
        // tunnelRemoteAddress — адрес самого VPN-сервера (для идентификации
        // тоннеля системой), не наш виртуальный локальный IP; берём host
        // из providerConfig["server"] ("host:port"), с фоллбеком на inet4,
        // если поля нет.
        let remoteAddress = (providerConfig["server"] as? String)
            .flatMap { $0.split(separator: ":").first.map(String.init) } ?? inet4
        let settings = NEPacketTunnelNetworkSettings(tunnelRemoteAddress: remoteAddress)
        // маска из префикса CIDR: у hysteria2 /30, у WireGuard — из Address
        // конфига (wg-easy выдаёт /24)
        let prefix = inet4CIDR.split(separator: "/").last.flatMap { Int($0) } ?? 30
        settings.ipv4Settings = NEIPv4Settings(addresses: [inet4], subnetMasks: [Self.subnetMask(prefix: prefix)])
        settings.ipv4Settings?.includedRoutes = [NEIPv4Route.default()]
        // ipv4Exclude/ipv6Exclude — Rust считает их заранее
        // (config_gen::generate_excluded_routes: приватные диапазоны +
        // IP самого VPN-сервера + RU-geoip, если включён bypass) и
        // присылает сюда в providerConfiguration (manager.rs::
        // build_provider_configuration) — раньше эти поля долетали, но
        // Swift их не читал вообще (TODO годами висел нерешённым).
        // Без exclude для server-IP был риск routing loop (правда, NE
        // обычно сам не заворачивает трафик СВОЕГО же процесса в
        // собственный тоннель — но явная исключённость надёжнее, чем
        // рассчитывать на это поведение неявно).
        let ipv4Exclude = (providerConfig["ipv4Exclude"] as? [String]) ?? []
        settings.ipv4Settings?.excludedRoutes = parseIPv4ExcludedRoutes(ipv4Exclude)
        settings.ipv6Settings = Self.makeIPv6Settings(
            configJSON: configJSON,
            excluded: (providerConfig["ipv6Exclude"] as? [String]) ?? []
        )
        settings.mtu = (providerConfig["mtu"] as? NSNumber) ?? 1500
        // excludeLocalNetworks/excludeAPNs/excludeCellularServices —
        // НЕ здесь: это свойства NEVPNProtocol (родителя
        // NETunnelProviderProtocol), настраиваются один раз при
        // создании профиля на Rust-стороне (engine/macos/connect/
        // mod.rs), а не на NEPacketTunnelNetworkSettings при каждом
        // старте тоннеля — проверено вживую (компилятор: "has no
        // member", не "недоступно до версии X" — это были не gating
        // по версии, а просто неправильный объект).
        // Без dnsSettings DNS-запросы продолжают идти на оригинальный
        // (обычно приватный, типа 192.168.x.x) резолвер системы — он
        // недостижим через тоннель, и резолвинг по имени просто не
        // работает (проверено вживую: curl по IP — успех, curl по имени
        // — "Could not resolve host", при реально поднятом и рабочем
        // тоннеле). Публичные DNS реально резолвятся через тот же
        // udpForwarderHandler (netunnel/handler.go) — для стека порт 53
        // ничем не отличается от любого другого UDP-трафика.
        settings.dnsSettings = Self.makeDNSSettings(configJSON: configJSON)

        self.setTunnelNetworkSettings(settings) { [weak self] error in
            guard let self else { return }
            if let error {
                os_log("setTunnelNetworkSettings ошибка: %{public}@", log: self.log, type: .error, error.localizedDescription)
                completionHandler(error)
                return
            }
            self.startPacketPump()
            completionHandler(nil)
        }
    }

    /// Два независимых цикла: пакеты ОТ ОС (через packetFlow) — в Go, и
    /// пакеты ОТ Go (gVisor-стек) — обратно в ОС. packetFlow.readPackets
    /// устроен как self-re-armed callback (не цикл while), поэтому для
    /// входящих пакетов используем именно этот API.
    private func startPacketPump() {
        pumpInbound()
        pumpOutbound()
    }

    private func pumpInbound() {
        // У pumpOutbound есть естественное условие выхода (`while let
        // handle = tunnelHandle`, плюс readPacket() сам бросает после
        // Stop()) — у этого цикла такого не было: он перевооружал себя
        // безусловно, даже после stopTunnel()/tunnelHandle=nil. Если
        // packetFlow продолжит вызывать callback (расширение ещё не
        // деаллоцировано) — цикл крутился бы вечно вхолостую.
        guard tunnelHandle != nil else { return }
        packetFlow.readPackets { [weak self] packets, _ in
            guard let self, self.tunnelHandle != nil else { return }
            // autoreleasepool вокруг пачки — при высоком upload один
            // callback может нести сотни пакетов, каждый writePacket
            // через gomobile-границу плодит autoreleased-объекты; без
            // пула они дренируются только по выходу из callback, что под
            // нагрузкой даёт пиковый всплеск RSS (см. pumpOutbound про ту
            // же проблему, там она хроническая — здесь разовая на пачку).
            autoreleasepool {
                for packet in packets {
                    do {
                        try self.tunnelHandle?.writePacket(packet)
                    } catch {
                        os_log("WritePacket ошибка: %{public}@", log: self.log, type: .error, error.localizedDescription)
                    }
                }
            }
            self.pumpInbound()
        }
    }

    /// ReadPacket — блокирующий Go-вызов, поэтому крутим его в отдельном
    /// фоновом потоке (а не на потоке packetFlow.readPackets'а выше),
    /// иначе один цикл заблокировал бы другой.
    ///
    /// ⚠ autoreleasepool на КАЖДОЙ итерации — критично. Это бесконечный
    /// `while` на dispatch-потоке, который НИКОГДА не возвращается в свой
    /// run loop, пока жив тоннель. Без явного пула autoreleased-объекты,
    /// порождаемые каждой итерацией (Data от gomobile readPacket(),
    /// NSNumber/NSArray для writePackets), копятся в thread-local
    /// autorelease pool и не освобождаются НИКОГДА до выхода из цикла.
    /// Под высоким download-трафиком (видео/Reels — это именно outbound,
    /// "из тоннеля к ОС") это тысячи объектов/сек — поймано вживую через
    /// диагностику памяти (Go-куча 1.8МБ, relay 0, но RSS рос до 50МБ в
    /// "не-Go" части до OOM-kill). Пул вокруг тела цикла дренируется на
    /// каждой итерации — RSS перестаёт накапливать Swift-объекты.
    private func pumpOutbound() {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let self else { return }
            while let handle = self.tunnelHandle {
                let shouldContinue = autoreleasepool { () -> Bool in
                    do {
                        let pkt = try handle.readPacket()
                        // Версия IP — верхний нибл первого байта (4 или 6),
                        // стандартный способ отличить v4/v6 без парсинга
                        // всего заголовка. packetFlow.writePackets требует
                        // явный протокол на КАЖДЫЙ пакет — нельзя просто
                        // считать, что весь трафик IPv4 (gVisor-стек у нас
                        // настроен на оба address family, см. netunnel.go
                        // StartTunnel: inet6Prefixes).
                        let proto: Int32 = (pkt.first.map { $0 >> 4 } == 6) ? AF_INET6 : AF_INET
                        self.packetFlow.writePackets([pkt], withProtocols: [proto as NSNumber])
                        return true
                    } catch {
                        os_log("ReadPacket завершился: %{public}@", log: self.log, type: .info, error.localizedDescription)
                        return false // Stop() закрыл vtun (EOF) — выходим из цикла
                    }
                }
                if !shouldContinue { return }
            }
        }
    }

    override func stopTunnel(with reason: NEProviderStopReason, completionHandler: @escaping () -> Void) {
        NetunnelLog("INFO", "NE: stopTunnel called")
        try? tunnelHandle?.stop()
        tunnelHandle = nil
        completionHandler()
    }

    /// iOS будит расширение после сна устройства (разблокировка экрана и
    /// т.п.). За время заморозки процесса QUIC-тоннель почти наверняка
    /// умер: NAT-маппинг UDP на стороне оператора/роутера истекает за
    /// 30–120с, keepalive всё это время не слался (процесс был заморожен).
    /// Без этого пользователь видел "интернет пропал после блокировки" —
    /// приложения (Telegram и пр.) бились в мёртвый тоннель, пока не
    /// сработает периодический реконнект (до 3 мин) или ручное
    /// переподключение. forceReconnect пересоздаёт QUIC немедленно.
    /// Дополнительно тот же реконнект триггерит сам netunnel при серии
    /// неудачных дозвонов (handler.go::noteDialResult) — на случай, если
    /// iOS wake() не вызвала (она не гарантирована для always-on VPN).
    override func wake() {
        NetunnelLog("INFO", "NE: device wake, forcing reconnect")
        tunnelHandle?.forceReconnect()
    }

    /// Перед засыпанием устройства дописать накопленный трафик в историю:
    /// замороженный процесс могут выгрузить, не вызвав stopTunnel, и
    /// хвост до следующего 5-секундного сброса потерялся бы.
    override func sleep(completionHandler: @escaping () -> Void) {
        tunnelHandle?.flushHistory()
        completionHandler()
    }

    /// Единственная поддерживаемая команда — "getStats" (см. engine/macos/stats.rs::
    /// get_traffic_totals_blocking, который шлёт её через sendProviderMessage
    /// по запросу фронтенда). Ответ — JSON от tunnelHandle.getStats() (любой протокол, netunnel/tunnel.go)
    /// (txBytes/rxBytes, см. netunnel.go) + rssBytes — память ВСЕГО этого
    /// процесса (.appex), не только Go-кучи: NE-лимит Apple считает по
    /// процессу целиком (Swift runtime, NetworkExtension.framework,
    /// gVisor/QUIC внутри Go — всё вместе), поэтому считать нужно тоже
    /// здесь, а не в Go (там видна только своя куча, не сторонние
    /// фреймворки). Дописываем поле строковой склейкой, а не повторным
    /// JSON-энкодингом — формат от Go::GetStats фиксированный и
    /// контролируется нами же (см. netunnel.go), править через encoder
    /// было бы избыточно для одной строки.
    override func handleAppMessage(_ messageData: Data, completionHandler: ((Data?) -> Void)?) {
        let command = String(data: messageData, encoding: .utf8)
        os_log(
            "handleAppMessage: command=%{public}@ tunnelHandle=%{public}@",
            log: log, type: .default,
            command ?? "<not utf8>", tunnelHandle == nil ? "nil" : "set"
        )
        guard let command else {
            completionHandler?(nil)
            return
        }
        if command == "getStats", let handle = tunnelHandle {
            let trafficJSON = handle.getStats()
            let rss = currentRSSBytes()
            let merged = trafficJSON.trimmingCharacters(in: .whitespacesAndNewlines).dropLast() + ",\"rssBytes\":\(rss)}"
            completionHandler?(String(merged).data(using: .utf8))
            return
        }
        if command == "getLogs" {
            let logsJSON = tunnelHandle?.getLogs() ?? NetunnelGetLogs()
            completionHandler?(logsJSON.data(using: .utf8))
            return
        }
        if command == "clearLogs" {
            tunnelHandle?.clearLogs()
            NetunnelClearLogs()
            completionHandler?("ok".data(using: .utf8))
            return
        }
        completionHandler?(nil)
    }
}
