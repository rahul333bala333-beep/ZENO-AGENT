// Trusted local review (SOP p. 11): the exact scope, paths, command and
// effects of one consequential step. Only a click here (main window) can
// approve; voice, model output and screen content can't. Approve is never
// the default button, Esc denies, and the review expires after 60 s.
import { ShieldAlert } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/primitives";
import type { Review } from "@/lib/store";

export function ReviewPanel({ review, onAnswer }: { review: Review; onAnswer: (approve: boolean) => void }) {
  const [left, setLeft] = useState(Math.max(0, review.expiresAt - Date.now()));
  const [armed, setArmed] = useState(false);
  const denyRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const t = setInterval(() => setLeft(Math.max(0, review.expiresAt - Date.now())), 250);
    // Approve becomes clickable after a short delay so a stray click or
    // key press meant for something else can't approve.
    const a = setTimeout(() => setArmed(true), 700);
    denyRef.current?.focus();
    return () => {
      clearInterval(t);
      clearTimeout(a);
    };
  }, [review.id, review.expiresAt]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        onAnswer(false);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [onAnswer]);

  const secs = Math.ceil(left / 1000);
  return (
    <div role="alertdialog" aria-modal="true" aria-labelledby="review-title" aria-describedby="review-body" className="absolute inset-0 z-50 grid place-items-center bg-black/55">
      <div className="w-[min(640px,92%)] rounded-2xl border border-gold/60 bg-surface p-6 shadow-2xl">
        <div className="mb-3 flex items-center gap-3">
          <ShieldAlert className="h-6 w-6 text-gold" aria-hidden />
          <h2 id="review-title" className="font-display text-xl font-semibold">
            {review.title}
          </h2>
          <span className="ml-auto text-sm tabular-nums text-muted" aria-label={`${secs} seconds left`}>
            {secs} s
          </span>
        </div>
        <div id="review-body" className="mb-4 max-h-64 overflow-auto rounded-xl bg-bg p-3 font-mono text-[13px] leading-relaxed">
          {review.details.map((d, i) => (
            <div key={i} className="whitespace-pre-wrap break-all">
              {d}
            </div>
          ))}
        </div>
        <p className="mb-4 text-sm text-muted">
          Check the exact paths and command. Voice can't approve this. Stopping, editing or waiting 60 seconds cancels it, and nothing
          runs.
        </p>
        <div className="flex justify-end gap-3">
          <Button ref={denyRef} onClick={() => onAnswer(false)}>
            Don't do it
          </Button>
          <Button variant="gold" disabled={!armed || left <= 0} onClick={() => onAnswer(true)}>
            Approve once
          </Button>
        </div>
      </div>
    </div>
  );
}
