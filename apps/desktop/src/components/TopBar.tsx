import { Bell, Minus, Settings, Square, X } from "lucide-react";
import emblem from "@/assets/brand/zeno-emblem.png";
import wordmark from "@/assets/brand/zeno-wordmark.png";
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
    <header
      data-tauri-drag-region
      className="relative z-20 flex h-[60px] shrink-0 items-center border-b border-line bg-bg/90 pl-6 pr-2 backdrop-blur"
    >
      <div data-tauri-drag-region className="flex items-center gap-3 pr-6">
        {/* Supplied ZENO emblem and wordmark (raster crops of the approved concept). */}
        <span className="flex h-9 items-center rounded-md bg-[#0e0e0f] px-1">
          <img src={emblem} alt="" className="brand-raster h-8 w-auto" draggable={false} />
        </span>
        <img src={wordmark} alt="ZENO" className="brand-raster h-[22px] w-auto [.light_&]:invert" draggable={false} />
      </div>
      <div className="h-7 w-px bg-line" aria-hidden />
      <nav role="tablist" aria-label="ZENO sections" className="ml-6 flex h-full items-stretch gap-2">
        {TABS.map((t) => (
          <button
            key={t.id}
            role="tab"
            aria-selected={view === t.id}
            onClick={() => onView(t.id)}
            className={cn(
              "relative px-4 text-[15px] transition-colors",
              view === t.id ? "font-semibold text-text" : "text-muted hover:text-text",
            )}
          >
            {t.label}
            {view === t.id && <span className="absolute inset-x-3 bottom-[6px] h-[3px] rounded-full bg-gold" aria-hidden />}
          </button>
        ))}
      </nav>
      <div data-tauri-drag-region className="flex-1 self-stretch" />
      <button
        aria-label={unread ? `Notifications, ${unread} new` : "Notifications"}
        onClick={onNotifications}
        className="relative grid h-10 w-10 place-items-center rounded-full text-text hover:bg-surface-2"
      >
        <Bell className="h-5 w-5" />
        {unread > 0 && (
          <span className="absolute right-1 top-1 grid h-4 min-w-4 place-items-center rounded-full bg-gold px-1 text-[10px] font-bold text-on-gold" aria-hidden>
            {unread > 9 ? "9+" : unread}
          </span>
        )}
      </button>
      <button aria-label="Settings" onClick={onSettings} className="grid h-10 w-10 place-items-center rounded-full text-text hover:bg-surface-2">
        <Settings className="h-5 w-5" />
      </button>
      <div className="mx-3 h-7 w-px bg-line" aria-hidden />
      <button aria-label="Minimize" onClick={() => windowAction("minimize")} className="grid h-10 w-12 place-items-center text-text hover:bg-surface-2">
        <Minus className="h-4 w-4" />
      </button>
      <button aria-label="Maximize" onClick={() => windowAction("maximize")} className="grid h-10 w-12 place-items-center text-text hover:bg-surface-2">
        <Square className="h-3.5 w-3.5" />
      </button>
      <button
        aria-label="Close to tray"
        title="Close to tray (ZENO keeps the tray Stop available)"
        onClick={() => windowAction("close")}
        className="grid h-10 w-12 place-items-center text-text hover:bg-bad hover:text-white"
      >
        <X className="h-4 w-4" />
      </button>
    </header>
  );
}
