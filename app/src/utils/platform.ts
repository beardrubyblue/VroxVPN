declare global {
  interface Window {
    __VROX_APPLE_RUNTIME__?: "ios" | "macos";
  }
}

// В iOS-сборке Tauri устанавливает платформу до запуска JS. User-Agent
// остаётся запасным вариантом для превью в браузере и других сборок.
const appleRuntime = typeof window !== "undefined" ? window.__VROX_APPLE_RUNTIME__ : undefined;
const userAgent = typeof navigator !== "undefined" ? navigator.userAgent : "";

export const isIOS =
  appleRuntime === "ios" ||
  (appleRuntime === undefined &&
    (/iPhone|iPad|iPod/.test(userAgent) ||
      (/Macintosh/.test(userAgent) && typeof document !== "undefined" && "ontouchend" in document)));

// Android-сборка: как iOS — мобильная, без выхода из приложения
// (тоннель держит VpnService, а не открытое окно).
export const isAndroid = appleRuntime === undefined && /Android/.test(userAgent);
export const isLinux = appleRuntime === undefined && /Linux/.test(userAgent) && !isAndroid;
export const isMobile = isIOS || isAndroid;
export const isDesktop = typeof window !== "undefined" && !isMobile;
export const hasSystemTray = isDesktop && appleRuntime === undefined;
export const supportsSecurityAudit = !isIOS;
