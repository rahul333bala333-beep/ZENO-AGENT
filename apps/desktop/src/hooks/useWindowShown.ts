// Whether this window can be seen at all. WebView2 keeps reporting the page as
// visible while the window is minimized or in the tray, so ask the window.
import { useEffect, useState } from "react";
import { inTauri } from "@/lib/zeno";

export function useWindowShown(): boolean {
  const [shown, setShown] = useState(true);
  useEffect(() => {
    if (!inTauri) return;
    let live = true;
    const off: Array<() => void> = [];
    void import("@tauri-apps/api/window").then(async ({ getCurrentWindow }) => {
      const w = getCurrentWindow();
      const check = async () => {
        const [min, vis] = await Promise.all([w.isMinimized(), w.isVisible()]).catch(() => [false, true]);
        if (live) setShown(!(min === true || vis === false));
      };
      for (const un of await Promise.all([w.onResized(check), w.onFocusChanged(check)])) (live ? off.push(un) : un());
    }).catch(() => {});
    return () => {
      live = false;
      off.forEach((f) => f());
    };
  }, []);
  return shown;
}
