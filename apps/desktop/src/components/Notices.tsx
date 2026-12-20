// Proactive notices (SOP p. 9): what changed, the rule and when; one per
// event. They never take focus. "Why did you tell me?" = the rule line.
import { Bell, X } from "lucide-react";
import type { FileHit } from "@zeno/contracts";
import type { Notice } from "@/lib/store";

export function Notices({ notices, onDismiss }: { notices: Notice[]; onDismiss: (id: number) => void }) {
  if (!notices.length) return null;
  return (
    <div aria-live="polite" className="pointer-events-none absolute bottom-6 right-6 z-40 flex w-[380px] flex-col gap-2">
      {notices.map((n) => (
        <div key={n.id} role="status" className="pointer-events-auto rounded-xl border border-line-strong bg-surface p-3 shadow-xl">
          <div className="flex items-start gap-2">
            <Bell className="mt-0.5 h-4 w-4 shrink-0 text-gold" aria-hidden />
            <div className="min-w-0 flex-1">
              <div className="font-semibold">{n.title}</div>
              <div className="text-sm">{n.body}</div>
              <div className="mt-1 text-xs text-muted">
                Why: {n.rule} · {new Date(n.at).toLocaleTimeString()}
              </div>
            </div>
            <button aria-label="Dismiss" className="rounded p-1 text-muted hover:bg-surface-2" onClick={() => onDismiss(n.id)}>
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>
      ))}
    </div>
  );
}

/** File search results with paths and modified dates (SOP p. 7). */
export function FileResults({ files, onClose }: { files: FileHit[]; onClose: () => void }) {
  if (!files.length) return null;
  return (
    <section aria-label="File results" className="rounded-xl border border-line bg-bg/70 p-3 backdrop-blur">
      <div className="mb-2 flex items-center text-sm">
        <span className="font-semibold">Files</span>
        <span className="ml-2 text-muted">Say “open result two”, “only show …” or “move them to …”.</span>
        <button className="ml-auto rounded p-1 text-muted hover:bg-surface-2" aria-label="Hide file results" onClick={onClose}>
          <X className="h-4 w-4" />
        </button>
      </div>
      <ol className="scroll-thin max-h-48 space-y-1 overflow-y-auto text-sm">
        {files.map((f) => (
          <li key={f.path} className="grid grid-cols-[2rem_1fr_auto] gap-2">
            <span className="tabular-nums text-gold-ink">{f.index}.</span>
            <span className="min-w-0">
              <span className="block truncate">{f.name}</span>
              <span className="block truncate text-xs text-muted" title={f.path}>
                {f.path}
              </span>
            </span>
            <span className="text-xs tabular-nums text-muted">{f.modified}</span>
          </li>
        ))}
      </ol>
    </section>
  );
}
