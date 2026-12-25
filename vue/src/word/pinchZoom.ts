/**
 * Zoom gestures of the Word page view: ⌘/Ctrl + wheel and a trackpad pinch
 * (Chromium sends it as a ctrl wheel) zoom at the pointer — a mouse notch steps through the
 * presets, a trackpad zooms smoothly; WebKit (the macOS webview) reports a pinch as gesture
 * events instead.
 */
export interface PinchZoomOptions {
  /** The zoom now, percent. */
  percent: () => number;
  setZoom: (percent: number, at: { x: number; y: number }) => void;
  zoomStep: (dir: 1 | -1, at: { x: number; y: number }) => void;
  /** View position (CSS px from the body's top-left) of a pointer event. */
  viewPoint: (e: { clientX: number; clientY: number }) => { x: number; y: number };
}

interface GestureLike extends UIEvent {
  scale: number;
  clientX: number;
  clientY: number;
}

export function pinchZoom(o: PinchZoomOptions) {
  function onWheel(e: WheelEvent) {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    const at = o.viewPoint(e);
    if (e.deltaMode !== 0 || Math.abs(e.deltaY) >= 50) {
      if (e.deltaY) o.zoomStep(e.deltaY < 0 ? 1 : -1, at);
      return;
    }
    o.setZoom(o.percent() * Math.exp(-e.deltaY / 100), at);
  }

  let gestureStart = 0;
  function onGestureStart(e: Event) {
    e.preventDefault();
    gestureStart = o.percent();
  }
  function onGestureChange(e: Event) {
    e.preventDefault();
    const g = e as GestureLike;
    if (gestureStart && g.scale > 0) o.setZoom(gestureStart * g.scale, o.viewPoint(g));
  }

  return {
    attach(el: HTMLElement) {
      el.addEventListener("wheel", onWheel, { passive: false });
      el.addEventListener("gesturestart", onGestureStart);
      el.addEventListener("gesturechange", onGestureChange);
    },
    detach(el: HTMLElement) {
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("gesturestart", onGestureStart);
      el.removeEventListener("gesturechange", onGestureChange);
    },
  };
}
