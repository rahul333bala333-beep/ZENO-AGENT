import { cn } from "@/lib/utils";

/** Secondary navigation inside a page (keyboard: arrow keys move between tabs). */
export function SubTabs<T extends string>({ tabs, value, onChange, label }: { tabs: { id: T; label: string; badge?: number }[]; value: T; onChange: (v: T) => void; label: string }) {
  return (
    <div
      role="tablist"
      aria-label={label}
      className="mb-5 inline-flex rounded-full border border-line bg-surface/70 p-1"
      onKeyDown={(e) => {
        const i = tabs.findIndex((t) => t.id === value);
        if (e.key === "ArrowRight") onChange(tabs[(i + 1) % tabs.length].id);
        if (e.key === "ArrowLeft") onChange(tabs[(i - 1 + tabs.length) % tabs.length].id);
      }}
    >
      {tabs.map((t) => (
        <button
          key={t.id}
          role="tab"
          aria-selected={value === t.id}
          tabIndex={value === t.id ? 0 : -1}
          onClick={() => onChange(t.id)}
          className={cn(
            "rounded-full px-4 py-1.5 text-sm transition-colors",
            value === t.id ? "bg-gold font-semibold text-on-gold" : "text-muted hover:text-text",
          )}
        >
          {t.label}
          {t.badge ? <span className="ml-1.5 rounded-full bg-bad px-1.5 text-[11px] font-semibold text-white">{t.badge}</span> : null}
        </button>
      ))}
    </div>
  );
}
