<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from "vue";
import {
  ClipboardCopy,
  ClipboardPaste,
  CopyPlus,
  MoreHorizontal,
  Pencil,
  Pin,
  PinOff,
  Play,
  Plus,
  RefreshCw,
  Search,
  SquareTerminal,
  StickyNote,
  Trash2,
  X,
} from "lucide-vue-next";
import NoteEditorDialog from "./NoteEditorDialog.vue";
import ContextMenu, { type MenuItem } from "@/components/common/ContextMenu.vue";
import type { Note, NoteKind, SaveNoteInput } from "@/modules/notes/api";
import { buildSections, preview } from "@/modules/notes/filter";
import { useNoteActions } from "@/modules/notes/actions";
import { errorMessage } from "@/lib/ipc";
import { useConnectionsStore } from "@/stores/connections";
import { useDialogStore } from "@/stores/dialogs";
import { useNotesStore } from "@/stores/notes";
import { useTabsStore } from "@/stores/tabs";
import { useToastStore } from "@/stores/toasts";

const store = useNotesStore();
const connections = useConnectionsStore();
const tabs = useTabsStore();
const dialogs = useDialogStore();
const toasts = useToastStore();
const actions = useNoteActions();

const query = ref("");
const kind = ref<NoteKind | "all">("all");
/** `undefined` = closed. */
const editor = shallowRef<{ note: Note | null; initial?: Partial<SaveNoteInput> } | undefined>(undefined);
const menu = ref<{ x: number; y: number; items: MenuItem[] } | null>(null);

const activeConnectionId = computed(() => tabs.active?.connectionId ?? null);
const canPaste = computed(() => tabs.active?.kind === "terminal" && tabs.active.state === "connected");
const sections = computed(() =>
  buildSections(store.notes, {
    query: query.value,
    kind: kind.value,
    activeConnectionId: activeConnectionId.value,
    connectionName: (id) => connections.byId.get(id)?.name,
  }),
);

function create(k: NoteKind, initial: Partial<SaveNoteInput> = {}) {
  editor.value = { note: null, initial: { kind: k, ...initial } };
}

function newMenu(e: MouseEvent) {
  const linkTo = activeConnectionId.value;
  const name = linkTo ? connections.byId.get(linkTo)?.name : undefined;
  const items: MenuItem[] = [
    { label: "New command", icon: SquareTerminal, action: () => create("command") },
    { label: "New note", icon: StickyNote, action: () => create("text") },
  ];
  if (linkTo && name) {
    items.push(
      { separator: true },
      { label: `New command for ${name}`, icon: SquareTerminal, action: () => create("command", { connection_id: linkTo }) },
    );
  }
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  menu.value = { x: r.left, y: r.bottom + 2, items };
}

function open(n: Note) {
  if (n.kind === "command") void actions.insert(n);
  else editor.value = { note: n };
}

function duplicate(n: Note) {
  editor.value = {
    note: null,
    initial: { kind: n.kind, title: n.title ? `${n.title} (copy)` : "", content: n.content, folder: n.folder, connection_id: n.connection_id },
  };
}

async function togglePin(n: Note) {
  try {
    await store.setPinned(n, !n.pinned);
  } catch (e) {
    toasts.error("Could not update the note", errorMessage(e));
  }
}

async function remove(n: Note) {
  const ok = await dialogs.confirm({
    title: n.kind === "command" ? "Delete command" : "Delete note",
    message: `Delete "${n.title}"? This cannot be undone.`,
    confirmText: "Delete",
    danger: true,
  });
  if (!ok) return;
  try {
    await store.remove(n);
    toasts.success("Deleted", n.title);
  } catch (e) {
    toasts.error("Could not delete the note", errorMessage(e));
  }
}

function noteMenu(e: MouseEvent, n: Note) {
  const items: MenuItem[] = [];
  const paste = canPaste.value ? "Paste into terminal" : "Paste (no connected terminal)";
  items.push(
    { label: paste, icon: ClipboardPaste, disabled: !canPaste.value, action: () => void actions.insert(n) },
    { label: "Run in terminal", icon: Play, disabled: !canPaste.value, action: () => void actions.insert(n, true) },
    { label: "Copy", icon: ClipboardCopy, action: () => void actions.copy(n) },
    { separator: true },
    { label: "Edit…", icon: Pencil, action: () => (editor.value = { note: n }) },
    { label: "Duplicate…", icon: CopyPlus, action: () => duplicate(n) },
    { label: n.pinned ? "Unpin" : "Pin to the top", icon: n.pinned ? PinOff : Pin, action: () => void togglePin(n) },
    { separator: true },
    { label: "Delete…", icon: Trash2, danger: true, action: () => void remove(n) },
  );
  menu.value = { x: e.clientX, y: e.clientY, items };
}

function rowTitle(n: Note) {
  if (n.kind === "text") return "Click to open";
  return canPaste.value ? "Click to paste into the terminal (Enter is not pressed)" : "No connected terminal – click copies the command";
}

onMounted(() => {
  if (!store.loaded) void store.load();
});
</script>

<template>
  <div class="flex h-full flex-col">
    <header class="flex h-10 shrink-0 items-center justify-between pr-1.5 pl-3">
      <h2 class="text-[11px] font-semibold tracking-wider text-fg-muted uppercase">Notes</h2>
      <div class="flex">
        <button class="icon-btn" title="New command or note" aria-label="New command or note" @click="newMenu">
          <Plus :size="16" />
        </button>
        <button class="icon-btn" title="Reload" aria-label="Reload notes" @click="store.load()">
          <RefreshCw :size="14" :class="store.loading ? 'animate-spin' : ''" />
        </button>
      </div>
    </header>

    <div class="space-y-1.5 px-2 pb-2">
      <div class="relative">
        <Search :size="13" class="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-fg-subtle" />
        <input
          v-model="query"
          class="field h-7 pr-7 pl-7 text-xs"
          placeholder="Search commands and notes"
          aria-label="Search notes"
          spellcheck="false"
          @keydown.esc="query = ''"
        />
        <button
          v-if="query"
          class="absolute top-1/2 right-1 flex size-5 -translate-y-1/2 items-center justify-center rounded text-fg-subtle hover:text-fg"
          aria-label="Clear search"
          @click="query = ''"
        >
          <X :size="12" />
        </button>
      </div>
      <div class="flex rounded-md border border-line p-0.5 text-[11px]">
        <button
          v-for="opt in [
            { v: 'all', l: 'All' },
            { v: 'command', l: 'Commands' },
            { v: 'text', l: 'Notes' },
          ] as const"
          :key="opt.v"
          class="flex-1 rounded px-2 py-0.5 font-medium"
          :class="kind === opt.v ? 'bg-accent-soft text-accent' : 'text-fg-muted hover:text-fg'"
          :aria-pressed="kind === opt.v"
          @click="kind = opt.v"
        >
          {{ opt.l }}
        </button>
      </div>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto px-1.5 pb-3">
      <div v-if="store.loading && !store.loaded" class="space-y-2 px-2 pt-1">
        <div v-for="i in 3" :key="i" class="h-9 animate-pulse rounded bg-hover" />
      </div>

      <div v-else-if="store.error" class="mx-1 rounded-md bg-danger-soft p-3 text-xs text-danger">
        <p class="font-medium">Could not load notes</p>
        <p class="selectable mt-1 break-words">{{ store.error }}</p>
        <button class="btn mt-2 h-7 text-xs" @click="store.load()">Retry</button>
      </div>

      <div
        v-else-if="!store.notes.length"
        class="mx-1 mt-1 rounded-md border border-dashed border-line px-3 py-4 text-center text-xs text-fg-muted"
      >
        <p>Save commands you use often and notes you want to keep.</p>
        <p class="mt-1 text-fg-subtle">Click a saved command to paste it into the open terminal.</p>
        <div class="mt-3 flex gap-2">
          <button class="btn btn-primary h-7 flex-1 text-xs" @click="create('command')"><SquareTerminal :size="13" /> Command</button>
          <button class="btn h-7 flex-1 text-xs" @click="create('text')"><StickyNote :size="13" /> Note</button>
        </div>
      </div>

      <p v-else-if="!sections.length" class="px-3 pt-3 text-center text-xs text-fg-muted">
        Nothing matches.
        <button class="ml-1 text-accent hover:underline" @click="(query = ''), (kind = 'all')">Clear filters</button>
      </p>

      <template v-else>
        <section v-for="s in sections" :key="s.key">
          <p class="mt-2 mb-0.5 truncate px-2 text-[11px] font-medium text-fg-muted" :title="s.title">{{ s.title }}</p>
          <div
            v-for="n in s.notes"
            :key="n.id"
            role="button"
            tabindex="0"
            class="group flex w-full cursor-pointer items-start gap-2 rounded-md px-2 py-1.5 text-left hover:bg-hover"
            :title="rowTitle(n)"
            @click="open(n)"
            @keydown.enter="open(n)"
            @contextmenu.prevent="noteMenu($event, n)"
          >
            <component
              :is="n.kind === 'command' ? SquareTerminal : StickyNote"
              :size="15"
              class="mt-0.5 shrink-0"
              :class="n.kind === 'command' ? 'text-accent' : 'text-fg-subtle'"
            />
            <span class="min-w-0 flex-1 leading-tight">
              <span class="flex items-center gap-1">
                <span class="truncate text-[13px]">{{ n.title }}</span>
                <Pin v-if="n.pinned" :size="11" class="shrink-0 text-fg-subtle" aria-label="Pinned" />
              </span>
              <span v-if="n.kind === 'command'" class="flex items-baseline gap-1 text-[11px] text-fg-subtle">
                <code class="truncate font-mono">{{ preview(n.content).line }}</code>
                <span v-if="preview(n.content).more" class="shrink-0">+{{ preview(n.content).more }} lines</span>
              </span>
              <span v-else class="line-clamp-2 text-[11px] whitespace-pre-line text-fg-subtle">{{ n.content.trim() }}</span>
              <span v-if="s.key === 'others' && n.connection_id" class="text-[10px] text-fg-subtle">
                {{ connections.byId.get(n.connection_id)?.name }}
              </span>
            </span>
            <span class="flex shrink-0 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100">
              <button
                v-if="n.kind === 'command' && canPaste"
                class="icon-btn size-6"
                title="Run (paste + Enter)"
                aria-label="Run in terminal"
                @click.stop="actions.insert(n, true)"
              >
                <Play :size="13" />
              </button>
              <button class="icon-btn size-6" title="Copy" aria-label="Copy" @click.stop="actions.copy(n)">
                <ClipboardCopy :size="13" />
              </button>
              <button class="icon-btn size-6" aria-label="Note actions" @click.stop="noteMenu($event, n)">
                <MoreHorizontal :size="14" />
              </button>
            </span>
          </div>
        </section>
      </template>
    </div>

    <NoteEditorDialog
      v-if="editor"
      :note="editor.note"
      :initial="editor.initial"
      @close="editor = undefined"
      @saved="editor = undefined"
    />
    <ContextMenu v-if="menu" :x="menu.x" :y="menu.y" :items="menu.items" @close="menu = null" />
  </div>
</template>
