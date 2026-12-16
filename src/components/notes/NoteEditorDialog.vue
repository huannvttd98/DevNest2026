<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { Save, SquareTerminal, StickyNote } from "lucide-vue-next";
import Modal from "@/components/common/Modal.vue";
import type { Note, NoteKind, SaveNoteInput } from "@/modules/notes/api";
import { errorMessage } from "@/lib/ipc";
import { useConnectionsStore } from "@/stores/connections";
import { useNotesStore } from "@/stores/notes";
import { useToastStore } from "@/stores/toasts";

/** `note`: edit it. Otherwise a new note, prefilled with `initial`. */
const props = defineProps<{ note?: Note | null; initial?: Partial<SaveNoteInput> | null }>();
const emit = defineEmits<{ close: []; saved: [note: Note] }>();
const store = useNotesStore();
const connections = useConnectionsStore();
const toasts = useToastStore();

const src = props.note ?? props.initial ?? null;
const form = reactive({
  kind: (src?.kind ?? "command") as NoteKind,
  title: src?.title ?? "",
  content: src?.content ?? "",
  folder: src?.folder ?? "",
  connectionId: src?.connection_id ?? "",
  pinned: src?.pinned ?? false,
});
const busy = ref(false);
const error = ref<string | null>(null);

const isCommand = computed(() => form.kind === "command");
const title = computed(() => {
  if (props.note) return isCommand.value ? "Edit command" : "Edit note";
  return isCommand.value ? "New command" : "New note";
});
const servers = computed(() => [...connections.connections].sort((a, b) => a.name.localeCompare(b.name)));
/** Keep a link to a server that was deleted meanwhile visible instead of silently dropping it. */
const linkMissing = computed(() => !!form.connectionId && !connections.byId.has(form.connectionId));

async function save() {
  if (busy.value) return;
  error.value = null;
  if (!form.content.trim()) return void (error.value = isCommand.value ? "Enter the command." : "Enter the note text.");
  const input: SaveNoteInput = {
    kind: form.kind,
    title: form.title,
    content: form.content,
    folder: form.folder,
    connection_id: form.connectionId && !linkMissing.value ? form.connectionId : null,
    pinned: form.pinned,
  };
  busy.value = true;
  try {
    const saved = await store.save(props.note?.id ?? null, input);
    toasts.success(props.note ? "Saved" : isCommand.value ? "Command saved" : "Note saved", saved.title);
    emit("saved", saved);
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

/** Ctrl+S / Ctrl+Enter save; Tab in the text inserts two spaces. */
function onKey(e: KeyboardEvent) {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && (e.key.toLowerCase() === "s" || e.key === "Enter")) {
    e.preventDefault();
    void save();
  } else if (e.key === "Tab" && !e.shiftKey && !mod && !e.altKey && e.target instanceof HTMLTextAreaElement) {
    e.preventDefault();
    const el = e.target;
    el.setRangeText("  ", el.selectionStart, el.selectionEnd, "end");
    form.content = el.value;
  }
}
</script>

<template>
  <Modal :title="title" width="640px" :dismissable="!busy" @close="emit('close')">
    <form class="space-y-3" @submit.prevent="save" @keydown="onKey">
      <div class="inline-flex rounded-md border border-line p-0.5">
        <button
          v-for="opt in [
            { v: 'command', l: 'Command', icon: SquareTerminal },
            { v: 'text', l: 'Note', icon: StickyNote },
          ] as const"
          :key="opt.v"
          type="button"
          class="flex items-center gap-1.5 rounded px-3 py-1 text-xs font-medium"
          :class="form.kind === opt.v ? 'bg-accent text-accent-fg' : 'text-fg-muted hover:text-fg'"
          :aria-pressed="form.kind === opt.v"
          @click="form.kind = opt.v"
        >
          <component :is="opt.icon" :size="13" /> {{ opt.l }}
        </button>
      </div>

      <div>
        <label class="label" for="ne-content">{{ isCommand ? "Command" : "Text" }}</label>
        <textarea
          id="ne-content"
          v-model="form.content"
          class="field selectable h-auto resize-y py-2 leading-5"
          :class="isCommand ? 'font-mono text-xs whitespace-pre' : 'text-[13px]'"
          :rows="isCommand ? 5 : 12"
          :wrap="isCommand ? 'off' : 'soft'"
          spellcheck="false"
          autocapitalize="off"
          autocomplete="off"
          :placeholder="isCommand ? 'docker compose logs -f --tail=200' : 'Anything worth remembering…'"
          autofocus
        />
        <p v-if="isCommand" class="mt-1 text-xs text-fg-subtle">
          Clicking the command pastes it into the active terminal without pressing Enter. Several lines are fine.
        </p>
      </div>

      <div class="grid gap-3 sm:grid-cols-2">
        <div>
          <label class="label" for="ne-title">Title <span class="font-normal text-fg-subtle">(optional)</span></label>
          <input id="ne-title" v-model="form.title" class="field" maxlength="120" placeholder="First line is used if empty" />
        </div>
        <div>
          <label class="label" for="ne-folder">Folder <span class="font-normal text-fg-subtle">(optional)</span></label>
          <input id="ne-folder" v-model="form.folder" class="field" maxlength="60" list="ne-folders" placeholder="e.g. Docker" />
          <datalist id="ne-folders">
            <option v-for="f in store.folders" :key="f" :value="f" />
          </datalist>
        </div>
      </div>

      <div>
        <label class="label" for="ne-server">Show for</label>
        <select id="ne-server" v-model="form.connectionId" class="field">
          <option value="">All servers</option>
          <option v-for="c in servers" :key="c.id" :value="c.id">{{ c.name }} — {{ c.username }}@{{ c.host }}</option>
          <option v-if="linkMissing" :value="form.connectionId">(deleted server – becomes “All servers”)</option>
        </select>
        <p class="mt-1 text-xs text-fg-subtle">A note linked to a server is listed first while a terminal of that server is active.</p>
      </div>

      <label class="flex items-center gap-2 text-xs">
        <input v-model="form.pinned" type="checkbox" class="accent-[var(--accent)]" /> Pin to the top
      </label>

      <p v-if="error" class="selectable rounded-md bg-danger-soft px-3 py-2 text-xs text-danger">{{ error }}</p>
      <button type="submit" class="hidden" aria-hidden="true" tabindex="-1" />
    </form>

    <template #footer>
      <span class="mr-auto text-[11px] text-fg-subtle">Ctrl+S to save</span>
      <button class="btn" :disabled="busy" @click="emit('close')">Cancel</button>
      <button class="btn btn-primary" :disabled="busy || !form.content.trim()" @click="save">
        <Save :size="14" /> {{ busy ? "Saving…" : note ? "Save" : "Create" }}
      </button>
    </template>
  </Modal>
</template>
