import type { Note, NoteKind } from "./api";

export interface NoteSection {
  key: string;
  title: string;
  notes: Note[];
}

export interface SectionOptions {
  query: string;
  kind: NoteKind | "all";
  /** Connection of the active terminal tab, if any. */
  activeConnectionId: string | null;
  connectionName: (id: string) => string | undefined;
}

/** Every word of the query must appear in the title, content or folder (case-insensitive). */
export function matches(note: Note, query: string): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const hay = `${note.title}\n${note.content}\n${note.folder}`.toLowerCase();
  return words.every((w) => hay.includes(w));
}

/**
 * Sections shown in the Notes panel, in order:
 * the active server's notes, pinned, one per folder, unfiled, then notes of other servers.
 * Notes arrive sorted (pinned, folder, title) and keep that order inside a section.
 */
export function buildSections(notes: Note[], o: SectionOptions): NoteSection[] {
  const visible = notes.filter((n) => (o.kind === "all" || n.kind === o.kind) && matches(n, o.query));
  const current: Note[] = [];
  const pinned: Note[] = [];
  const folders = new Map<string, Note[]>();
  const unfiled: Note[] = [];
  const others: Note[] = [];

  for (const n of visible) {
    // A link to a server that no longer exists behaves like a global note.
    const linked = n.connection_id && o.connectionName(n.connection_id) !== undefined ? n.connection_id : null;
    if (linked && linked === o.activeConnectionId) current.push(n);
    else if (linked) others.push(n);
    else if (n.pinned) pinned.push(n);
    else if (n.folder) {
      const key = n.folder.toLowerCase();
      if (!folders.has(key)) folders.set(key, []);
      folders.get(key)!.push(n);
    } else unfiled.push(n);
  }

  const sections: NoteSection[] = [];
  if (current.length) {
    const name = o.connectionName(o.activeConnectionId!) ?? "";
    sections.push({ key: "current", title: `This server · ${name}`, notes: current });
  }
  if (pinned.length) sections.push({ key: "pinned", title: "Pinned", notes: pinned });
  for (const [key, list] of folders) sections.push({ key: `folder:${key}`, title: list[0].folder, notes: list });
  if (unfiled.length) {
    const title = sections.length ? "Other notes" : "All notes";
    sections.push({ key: "unfiled", title, notes: unfiled });
  }
  if (others.length) sections.push({ key: "others", title: "Other servers", notes: others });
  return sections;
}

/** First non-empty line, for the one-line preview of a command. */
export function preview(content: string): { line: string; more: number } {
  const lines = content.split("\n");
  const i = lines.findIndex((l) => l.trim());
  return { line: i < 0 ? "" : lines[i].trim(), more: Math.max(0, lines.filter((l) => l.trim()).length - 1) };
}

export function isMultiline(content: string): boolean {
  return content.trim().includes("\n");
}
