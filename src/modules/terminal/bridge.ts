/**
 * Lets other parts of the UI (the Notes panel) type into a terminal tab without knowing
 * about xterm. Each mounted TerminalView registers a handle for its tab.
 */
export interface TerminalHandle {
  /** True when a shell is connected and accepts input. */
  connected(): boolean;
  /** The shell enabled bracketed paste: a multi-line paste is not run line by line. */
  bracketedPaste(): boolean;
  /** Paste like Ctrl+V (bracketed when enabled, newlines as Enter otherwise). */
  paste(text: string): void;
  /** Press Enter. */
  enter(): void;
  focus(): void;
}

const handles = new Map<string, TerminalHandle>();

export function registerTerminal(tabId: string, handle: TerminalHandle): () => void {
  handles.set(tabId, handle);
  return () => {
    if (handles.get(tabId) === handle) handles.delete(tabId);
  };
}

export function terminalFor(tabId: string | null | undefined): TerminalHandle | undefined {
  return tabId ? handles.get(tabId) : undefined;
}
