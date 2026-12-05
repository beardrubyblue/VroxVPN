import { useRef, useState, type TouchEvent } from "react";
import type { Page } from "@/components/ViewSwitcher";

export function usePageNavigation() {
  const [history, setHistory] = useState<Page[]>(["shield"]);
  const page = history[history.length - 1];
  const start = useRef<{ x: number; y: number; id: number } | null>(null);

  function openPage(next: Page) {
    setHistory((previous) => {
      if (previous[previous.length - 1] === next) return previous;
      if (next === "shield") return [next];
      return [...previous.filter((entry) => entry !== next), next];
    });
  }

  function goBack() {
    setHistory((previous) => previous.length > 1 ? previous.slice(0, -1) : previous);
  }

  function onTouchStart(event: TouchEvent) {
    start.current = null;
    if (history.length < 2 || event.touches.length !== 1) return;
    const touch = event.touches[0];
    if (touch.clientX > 28 || (event.target instanceof Element &&
      event.target.closest("input, textarea, select, [role='dialog'], .sheet-backdrop, [data-no-swipe-back]"))) return;
    start.current = { x: touch.clientX, y: touch.clientY, id: touch.identifier };
  }

  function onTouchEnd(event: TouchEvent) {
    const origin = start.current;
    start.current = null;
    if (!origin || event.touches.length !== 0) return;
    const touch = Array.from(event.changedTouches).find(({ identifier }) => identifier === origin.id);
    if (!touch) return;
    const dx = touch.clientX - origin.x;
    const dy = touch.clientY - origin.y;
    if (dx >= 64 && dx >= 1.5 * Math.abs(dy)) goBack();
  }

  function onTouchCancel() {
    start.current = null;
  }

  return { page, openPage, goBack, swipeBack: { onTouchStart, onTouchEnd, onTouchCancel } };
}
