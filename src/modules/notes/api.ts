import { call } from "@/lib/ipc";

export type NoteKind = "command" | "text";

export interface Note {
  id: string;
  kind: NoteKind;
  title: string;
  content: string;
  /** Free grouping label; "" = none. */
  folder: string;
  /** null = available on every server. */
  connection_id: string | null;
  pinned: boolean;
  created_at: string;
  updated_at: string;
}

export interface SaveNoteInput {
  kind: NoteKind;
  /** Empty: the first line of the content is used. */
  title: string;
  content: string;
  folder: string;
  connection_id: string | null;
  pinned: boolean;
}

export const notesApi = {
  list: () => call<Note[]>("notes_list"),
  create: (input: SaveNoteInput) => call<Note>("note_create", { input }),
  update: (id: string, input: SaveNoteInput) => call<Note>("note_update", { id, input }),
  setPinned: (id: string, pinned: boolean) => call<Note>("note_set_pinned", { id, pinned }),
  remove: (id: string) => call<void>("note_delete", { id }),
};
