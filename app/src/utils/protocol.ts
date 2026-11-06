import type { Server } from "@/types";

// Название протокола узла для строки под именем на экране Nodes
export function protocolLabel(server: Server): string {
  const p = (server.protocol ?? "").toLowerCase();
  if (p === "amneziawg") return "AmneziaWG";
  if (p === "wireguard") return "WireGuard";
  if (p === "vless") return "VLESS (Reality)";
  if (p === "tuic") return "TUIC (v5)";
  if (p === "masque") return "MASQUE";
  if (p === "hysteria2" || p === "hysteria") return "Hysteria2";

  // Fallback если protocol не был явно сохранён
  if (server.wireguard) {
    const hasObfuscation = Object.keys(server.wireguard.obfuscation ?? {}).length > 0;
    return hasObfuscation ? "AmneziaWG" : "WireGuard";
  }
  return "Hysteria2";
}

// Короткий бейдж для компактного отображения
export function protocolBadge(server: Server): string {
  const p = (server.protocol ?? "").toLowerCase();
  if (p === "amneziawg") return "AWG";
  if (p === "wireguard") return "WG";
  if (p === "vless") return "VLESS";
  if (p === "tuic") return "TUIC";
  if (p === "masque") return "MASQUE";
  if (p === "hysteria2" || p === "hysteria") return "HY2";

  if (server.wireguard) {
    const hasObfuscation = Object.keys(server.wireguard.obfuscation ?? {}).length > 0;
    return hasObfuscation ? "AWG" : "WG";
  }
  return "HY2";
}

// Нормализованный ключ протокола для фильтрации
export function canonicalProtocol(server: Server): string {
  const p = (server.protocol ?? "").toLowerCase();
  if (p === "amneziawg") return "amneziawg";
  if (p === "wireguard") return "wireguard";
  if (p === "vless") return "vless";
  if (p === "tuic") return "tuic";
  if (p === "masque") return "masque";
  if (p === "hysteria2" || p === "hysteria") return "hysteria2";

  if (server.wireguard) {
    const hasObfuscation = Object.keys(server.wireguard.obfuscation ?? {}).length > 0;
    return hasObfuscation ? "amneziawg" : "wireguard";
  }
  return "hysteria2";
}
