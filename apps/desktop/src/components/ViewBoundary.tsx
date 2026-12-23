import { Component, type ReactNode } from "react";
import { Button } from "@/components/ui/primitives";

/** One failing page must never take the window (and its Stop button) with it. */
export class ViewBoundary extends Component<{ name: string; children: ReactNode; onClose?: () => void }, { error: string | null }> {
  state = { error: null as string | null };

  static getDerivedStateFromError(e: unknown) {
    return { error: e instanceof Error ? e.message : String(e) };
  }

  render() {
    if (this.state.error === null) return this.props.children;
    return (
      <div role="alert" className="m-10 max-w-xl rounded-xl border border-line bg-surface p-6">
        <h2 className="mb-1 font-semibold">{this.props.name} couldn't be shown</h2>
        <p className="mb-4 text-sm text-muted">
          Nothing was changed. The rest of ZENO still works, including Stop. Details: {this.state.error}
        </p>
        <div className="flex gap-2">
          <Button onClick={() => this.setState({ error: null })}>Try again</Button>
          {this.props.onClose && (
            <Button variant="ghost" onClick={this.props.onClose}>
              Close
            </Button>
          )}
        </div>
      </div>
    );
  }
}
