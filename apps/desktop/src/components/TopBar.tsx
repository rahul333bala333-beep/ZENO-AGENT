import { Bell, Minus, Settings, Square, X } from "lucide-react";
import emblem from "@/assets/brand/zeno-emblem.svg";
import wordmark from "@/assets/brand/zeno-wordmark.svg";
import "@/components/assistant.css";
import { cn } from "@/lib/utils";
import { windowAction } from "@/lib/zeno";

export type View = "assistant" | "history" | "automations" | "system" | "permissions";

const TABS: { id: View; label: string }[] = [
  { id: "assistant", label: "Assistant" },
  { id: "history", label: "Task history" },
  { id: "automations", label: "Automations" },
  { id: "system", label: "System" },
  { id: "permissions", label: "Permissions" },
];

export function TopBar({ view, onView, onSettings, unread = 0, onNotifications }: { view: View; onView: (v: View) => void; onSettings: () => void; unread?: number; onNotifications?: () => void }) {
  return (
    <header data-tauri-drag-region className={cn("zeno-header", view === "assistant" ? "ivory" : "ivory-in-dark")}>
      <span className="zeno-header__logo" data-tauri-drag-region>
        <img src={emblem} alt="" className="zeno-header__emblem" draggable={false} />
        <img src={wordmark} alt="ZENO" className="zeno-header__wordmark" draggable={false} />
      </span>
      <div className="zeno-header__rule" style={{ marginLeft: "calc(49 * var(--u))" }} aria-hidden />
      <nav role="tablist" aria-label="ZENO sections" className="zeno-header__tabs">
        {TABS.map((t) => (
          <button key={t.id} role="tab" aria-selected={view === t.id} onClick={() => onView(t.id)} className="zeno-header__tab">
            {t.label}
          </button>
        ))}
      </nav>
      <div data-tauri-drag-region className="flex-1 self-stretch" />
      <button aria-label={unread ? `Notifications, ${unread} new` : "Notifications"} onClick={onNotifications} className="zeno-header__icon">
        <Bell />
        {unread > 0 && (
          <span className="absolute right-0.5 top-0.5 grid h-4 min-w-4 place-items-center rounded-full bg-gold px-1 text-[10px] font-bold text-on-gold" aria-hidden>
            {unread > 9 ? "9+" : unread}
          </span>
        )}
      </button>
      <button aria-label="Settings" onClick={onSettings} className="zeno-header__icon">
        <Settings />
      </button>
      <div className="zeno-header__rule" style={{ margin: "0 calc(16 * var(--u)) 0 calc(20 * var(--u))" }} aria-hidden />
      <button aria-label="Minimize" onClick={() => windowAction("minimize")} className="zeno-header__icon zeno-header__window">
        <Minus />
      </button>
      <button aria-label="Maximize" onClick={() => windowAction("maximize")} className="zeno-header__icon zeno-header__window">
        <Square />
      </button>
      <button
        aria-label="Close to tray"
        title="Close to tray (ZENO keeps the tray Stop available)"
        onClick={() => windowAction("close")}
        className="zeno-header__icon zeno-header__window zeno-header__close"
      >
        <X />
      </button>
    </header>
  );
}
