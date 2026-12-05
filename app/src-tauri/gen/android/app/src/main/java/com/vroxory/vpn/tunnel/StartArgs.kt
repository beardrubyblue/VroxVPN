package com.vroxory.vpn.tunnel

import app.tauri.annotation.InvokeArg

// Аргументы команды start — поля 1:1 с engine/android/plugin.rs::StartArgs.
@InvokeArg
class StartArgs {
  // JSON для netunnel.StartFD (тот же формат, что у iOS-расширения)
  lateinit var configJson: String
  // CIDR интерфейса
  lateinit var inet4Addr: String
  // только hysteria2: с ним весь IPv6 тоже в тоннеле (иначе утечка мимо VPN)
  var inet6Addr: String? = null
  var mtu: Int = 1500
  var ipv4Routes: List<String>? = null
  var ipv6Routes: List<String>? = null
  // Исключения для полных туннельных профилей
  var ipv4Exclude: List<String> = emptyList()
  var ipv6Exclude: List<String> = emptyList()
  // DNS тоннеля; пустой — DNS_SERVERS из VroxVpnService (свой — только у
  // корпоративного узла Texstor, config_gen/corp.rs)
  var dnsServers: List<String> = emptyList()
  // имя узла — в постоянное уведомление
  var sessionName: String = ""
}
