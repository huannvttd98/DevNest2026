import type { Note } from "./api";
import { isMultiline } from "./filter";
import { terminalFor } from "@/modules/terminal/bridge";
import { useDialogStore } from "@/stores/dialogs";
import { useTabsStore } from "@/stores/tabs";
import { useToastStore } from "@/stores/toasts";

/** Paste / run / copy a note's content. */
export function useNoteActions() {
  const tabs = useTabsStore();
  const dialogs = useDialogStore();
  const toasts = useToastStore();

  async function copy(note: Note, quiet = false) {
    try {
      await navigator.clipboard.writeText(note.content);
      if (!quiet) toasts.success("Copied to the clipboard", note.title);
      return true;
    } catch {
      toasts.error("Could not copy", "The clipboard is not available.");
      return false;
    }
  }

  /** The active tab's terminal, when its shell is connected. */
  function target() {
    const term = terminalFor(tabs.activeId);
    return term?.connected() ? term : undefined;
  }

  /**
   * Paste into the active terminal without pressing Enter (`run`: press Enter too).
   * Without a connected terminal the content is copied instead.
   */
  async function insert(note: Note, run = false) {
    const term = target();
    if (!term) {
      if (await copy(note, true)) toasts.info("No connected terminal – copied to the clipboard", note.title);
      return;
    }
    if (!run && isMultiline(note.content) && !term.bracketedPaste()) {
      const ok = await dialogs.confirm({
        title: "Paste several lines?",
        message:
          "This shell does not use bracketed paste, so every line runs as soon as it is pasted – not only after you press Enter.",
        confirmText: "Paste and run lines",
        danger: true,
      });
      if (!ok) return;
    }
    term.paste(note.content);
    if (run) term.enter();
    term.focus();
  }

  return { copy, insert };
}
