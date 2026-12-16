import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { notesApi, type Note, type SaveNoteInput } from "@/modules/notes/api";
import { errorMessage } from "@/lib/ipc";

export const useNotesStore = defineStore("notes", () => {
  const notes = ref<Note[]>([]);
  const loaded = ref(false);
  const loading = ref(false);
  const error = ref<string | null>(null);

  /** Existing folder names (for suggestions), sorted, one spelling each. */
  const folders = computed(() => {
    const seen = new Map<string, string>();
    for (const n of notes.value) if (n.folder && !seen.has(n.folder.toLowerCase())) seen.set(n.folder.toLowerCase(), n.folder);
    return [...seen.values()].sort((a, b) => a.localeCompare(b));
  });

  async function load() {
    loading.value = true;
    error.value = null;
    try {
      notes.value = await notesApi.list();
      loaded.value = true;
    } catch (e) {
      error.value = errorMessage(e);
    } finally {
      loading.value = false;
    }
  }

  async function save(id: string | null, input: SaveNoteInput): Promise<Note> {
    const note = id ? await notesApi.update(id, input) : await notesApi.create(input);
    await load();
    return note;
  }

  async function setPinned(note: Note, pinned: boolean) {
    await notesApi.setPinned(note.id, pinned);
    await load();
  }

  async function remove(note: Note) {
    await notesApi.remove(note.id);
    notes.value = notes.value.filter((n) => n.id !== note.id);
  }

  return { notes, loaded, loading, error, folders, load, save, setPinned, remove };
});
