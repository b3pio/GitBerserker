import { Component, type ReactNode } from "react";

/** Keeps one broken view from blanking the whole window. */
export class ErrorBoundary extends Component<{ children: ReactNode; label: string; onReset?: () => void }, { error: Error | null }> {
  state = { error: null as Error | null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="flex flex-1 flex-col items-start gap-2 p-6">
        <p className="font-semibold text-del">The {this.props.label} hit an error.</p>
        <pre className="selectable max-h-60 max-w-full overflow-auto rounded bg-panel p-3 font-mono text-[11.5px] whitespace-pre-wrap">{String(this.state.error.stack ?? this.state.error.message)}</pre>
        <button
          className="rounded-md border px-3 py-1 hover:bg-row-hover"
          onClick={() => {
            this.props.onReset?.();
            this.setState({ error: null });
          }}
        >
          Try again
        </button>
      </div>
    );
  }
}
