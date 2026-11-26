<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from "vue";
import { Copy, FileCode2, MoreHorizontal, Pencil, Play, Plus, RefreshCw, Server, Trash2 } from "lucide-vue-next";
import ScriptDialog from "./ScriptDialog.vue";
import ScriptEditorDialog from "./ScriptEditorDialog.vue";
import RunOnServersDialog from "./RunOnServersDialog.vue";
import ContextMenu, { type MenuItem } from "@/components/common/ContextMenu.vue";
import { scriptsApi, type SaveScriptInput, type Script } from "@/modules/scripts/api";
import { errorMessage } from "@/lib/ipc";
import { useDialogStore } from "@/stores/dialogs";
import { useToastStore } from "@/stores/toasts";

const dialogs = useDialogStore();
const toasts = useToastStore();

const scripts = ref<Script[]>([]);
const loading = ref(false);
const error = ref<string | null>(null);
const open = shallowRef<Script | null>(null);
const bulk = shallowRef<Script | null>(null);
/** `undefined` = closed; otherwise the script to edit (or null + optional prefill for a new one). */
const editor = shallowRef<{ script: Script | null; initial?: Partial<SaveScriptInput> } | undefined>(undefined);
const menu = ref<{ x: number; y: number; items: MenuItem[] } | null>(null);

const sections = computed(() => [
  { title: "My scripts", items: scripts.value.filter((s) => !s.builtin), showEmpty: true },
  { title: "Built-in", items: scripts.value.filter((s) => s.builtin), showEmpty: false },
]);

async function load() {
  loading.value = true;
  error.value = null;
  try {
    scripts.value = await scriptsApi.list();
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    loading.value = false;
  }
}

function openBulk(s: Script) {
  open.value = null;
  bulk.value = s;
}

function newScript() {
  editor.value = { script: null };
}

function edit(s: Script) {
  open.value = null;
  editor.value = { script: s };
}

function duplicate(s: Script) {
  open.value = null;
  editor.value = {
    script: null,
    initial: {
      name: `${s.name} (copy)`,
      description: s.description,
      content: s.content,
      needs_root: s.needs_root,
      columns: s.columns,
    },
  };
}

async function remove(s: Script) {
  const ok = await dialogs.confirm({
    title: "Delete script",
    message: `Delete "${s.name}"? This cannot be undone.`,
    confirmText: "Delete",
    danger: true,
  });
  if (!ok) return;
  try {
    await scriptsApi.remove(s.id);
    if (open.value?.id === s.id) open.value = null;
    toasts.success("Script deleted", s.name);
    await load();
  } catch (e) {
    toasts.error("Could not delete the script", errorMessage(e));
  }
}

async function onSaved(s: Script) {
  editor.value = undefined;
  await load();
  open.value = scripts.value.find((x) => x.id === s.id) ?? null;
}

function scriptMenu(e: MouseEvent, s: Script) {
  const items: MenuItem[] = [
    { label: "Open / run in terminal", icon: Play, action: () => (open.value = s) },
    { label: "Run on servers…", icon: Server, action: () => openBulk(s) },
    { separator: true },
  ];
  if (!s.builtin) items.push({ label: "Edit…", icon: Pencil, action: () => edit(s) });
  items.push({ label: s.builtin ? "Copy to my scripts…" : "Duplicate…", icon: Copy, action: () => duplicate(s) });
  if (!s.builtin) {
    items.push({ separator: true }, { label: "Delete…", icon: Trash2, danger: true, action: () => void remove(s) });
  }
  menu.value = { x: e.clientX, y: e.clientY, items };
}

onMounted(load);
</script>

<template>
  <div class="flex h-full flex-col">
    <header class="flex h-10 shrink-0 items-center justify-between pr-1.5 pl-3">
      <h2 class="text-[11px] font-semibold tracking-wider text-fg-muted uppercase">Scripts</h2>
      <div class="flex">
        <button class="icon-btn" title="New script" aria-label="New script" @click="newScript">
          <Plus :size="16" />
        </button>
        <button class="icon-btn" title="Reload" aria-label="Reload scripts" @click="load">
          <RefreshCw :size="14" :class="loading ? 'animate-spin' : ''" />
        </button>
      </div>
    </header>

    <div class="min-h-0 flex-1 overflow-y-auto px-1.5 pb-3">
      <div v-if="loading && !scripts.length" class="space-y-2 px-2 pt-1">
        <div v-for="i in 2" :key="i" class="h-10 animate-pulse rounded bg-hover" />
      </div>

      <div v-else-if="error" class="mx-1 rounded-md bg-danger-soft p-3 text-xs text-danger">
        <p class="font-medium">Could not load scripts</p>
        <p class="selectable mt-1 break-words">{{ error }}</p>
        <button class="btn mt-2 h-7 text-xs" @click="load">Retry</button>
      </div>

      <template v-else>
        <template v-for="section in sections" :key="section.title">
          <p class="mt-2 mb-1 px-2 text-[11px] font-medium text-fg-muted">{{ section.title }}</p>
          <div
            v-if="section.showEmpty && !section.items.length"
            class="mx-1 mb-2 rounded-md border border-dashed border-line px-3 py-3 text-center text-xs text-fg-muted"
          >
            No scripts yet.
            <button class="btn btn-primary mt-2 h-7 w-full text-xs" @click="newScript">
              <Plus :size="13" /> New script
            </button>
          </div>
          <div
            v-for="s in section.items"
            :key="s.id"
            role="button"
            tabindex="0"
            class="group flex w-full cursor-pointer items-start gap-2 rounded-md px-2 py-1.5 text-left hover:bg-hover"
            :title="s.description"
            @click="open = s"
            @keydown.enter="open = s"
            @contextmenu.prevent="scriptMenu($event, s)"
          >
            <FileCode2 :size="15" class="mt-0.5 shrink-0 text-fg-subtle" />
            <span class="min-w-0 flex-1 leading-tight">
              <span class="block truncate text-[13px]">{{ s.name }}</span>
              <span class="line-clamp-2 text-[11px] text-fg-subtle">{{ s.description || s.file_name }}</span>
            </span>
            <button
              class="icon-btn size-6 shrink-0 opacity-0 group-hover:opacity-100 focus:opacity-100"
              aria-label="Script actions"
              @click.stop="scriptMenu($event, s)"
            >
              <MoreHorizontal :size="14" />
            </button>
          </div>
        </template>
      </template>
    </div>

    <ScriptDialog
      v-if="open"
      :script="open"
      @close="open = null"
      @bulk="openBulk(open)"
      @edit="edit(open)"
      @duplicate="duplicate(open)"
    />
    <RunOnServersDialog v-if="bulk" :script="bulk" @close="bulk = null" />
    <ScriptEditorDialog
      v-if="editor"
      :script="editor.script"
      :initial="editor.initial"
      @close="editor = undefined"
      @saved="onSaved"
    />
    <ContextMenu v-if="menu" :x="menu.x" :y="menu.y" :items="menu.items" @close="menu = null" />
  </div>
</template>
