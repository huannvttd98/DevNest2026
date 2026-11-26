<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { FileUp, Save } from "lucide-vue-next";
import Modal from "@/components/common/Modal.vue";
import { scriptsApi, type SaveScriptInput, type Script } from "@/modules/scripts/api";
import { errorMessage } from "@/lib/ipc";
import { useToastStore } from "@/stores/toasts";

/**
 * `script`: edit this user script. `initial`: prefill a new script (e.g. a copy of a
 * built-in one). Neither: new script from the template.
 */
const props = defineProps<{ script?: Script | null; initial?: Partial<SaveScriptInput> | null }>();
const emit = defineEmits<{ close: []; saved: [script: Script] }>();
const toasts = useToastStore();

const TEMPLATE = `#!/usr/bin/env bash
# Mô tả ngắn: script này làm gì.
# Đối số: $1, $2, ... (nhập ở ô "Arguments" khi chạy).
# Khi chạy bằng "Run on servers", biến DEVNEST_OUTPUT=rows được đặt:
#   in mỗi dòng kết quả dạng  cột1|cột2|...  để gộp thành một bảng
#   (khai báo tên cột ở ô "Result columns").
set -u

if [ "\${DEVNEST_OUTPUT:-}" = rows ]; then
  echo "$(hostname)|$(uptime -p 2>/dev/null || uptime)"
else
  echo "Host: $(hostname)"
  uptime
fi
`;

const src = props.script ?? props.initial ?? null;
const form = reactive({
  name: src?.name ?? "",
  description: src?.description ?? "",
  content: src?.content ?? TEMPLATE,
  needsRoot: src?.needs_root ?? false,
  columns: (src?.columns ?? (src ? [] : ["Hostname", "Uptime"])).join(", "),
});
const busy = ref(false);
const error = ref<string | null>(null);
const fileInput = ref<HTMLInputElement | null>(null);
const editor = ref<HTMLTextAreaElement | null>(null);

const lineCount = computed(() => form.content.split("\n").length);
const title = computed(() => (props.script ? `Edit script — ${props.script.name}` : "New script"));

function columns(): string[] {
  return form.columns
    .split(",")
    .map((c) => c.trim())
    .filter(Boolean);
}

async function save() {
  if (busy.value) return;
  error.value = null;
  if (!form.name.trim()) return void (error.value = "Name is required.");
  if (!form.content.trim()) return void (error.value = "Script content is required.");
  const input: SaveScriptInput = {
    name: form.name,
    description: form.description,
    content: form.content,
    needs_root: form.needsRoot,
    columns: columns(),
  };
  busy.value = true;
  try {
    const saved = props.script ? await scriptsApi.update(props.script.id, input) : await scriptsApi.create(input);
    toasts.success(props.script ? "Script saved" : "Script created", saved.name);
    emit("saved", saved);
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

/** Tab inserts two spaces; Ctrl+S saves. */
function onKey(e: KeyboardEvent) {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    void save();
  } else if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey && !e.altKey) {
    e.preventDefault();
    const el = e.target as HTMLTextAreaElement;
    el.setRangeText("  ", el.selectionStart, el.selectionEnd, "end");
    form.content = el.value;
  }
}

async function importFile(e: Event) {
  const file = (e.target as HTMLInputElement).files?.[0];
  (e.target as HTMLInputElement).value = "";
  if (!file) return;
  if (file.size > 256 * 1024) return void (error.value = "The file is larger than 256 KB.");
  try {
    form.content = (await file.text()).replace(/\r\n/g, "\n");
    if (!form.name.trim()) form.name = file.name.replace(/\.(sh|bash)$/i, "");
    editor.value?.focus();
  } catch (err) {
    error.value = errorMessage(err);
  }
}
</script>

<template>
  <Modal :title="title" width="900px" :dismissable="!busy" @close="emit('close')">
    <div class="grid gap-3 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
      <div>
        <label class="label" for="se-name">Name</label>
        <input id="se-name" v-model="form.name" class="field" maxlength="100" placeholder="e.g. Disk usage" autofocus />
      </div>
      <div>
        <label class="label" for="se-cols"
          >Result columns <span class="font-normal text-fg-subtle">(optional)</span></label
        >
        <input id="se-cols" v-model="form.columns" class="field" placeholder="Hostname, Mount, Used %" />
      </div>
      <div class="md:col-span-2">
        <label class="label" for="se-desc">Description</label>
        <input
          id="se-desc"
          v-model="form.description"
          class="field"
          maxlength="500"
          placeholder="What does it check or change?"
        />
      </div>
    </div>

    <div class="mt-3">
      <div class="mb-1 flex items-center gap-2">
        <label class="label mb-0" for="se-content">Script (bash)</label>
        <span class="text-[11px] text-fg-subtle">{{ lineCount }} lines · Tab = 2 spaces · Ctrl+S saves</span>
        <button class="btn btn-ghost ml-auto h-6 px-2 text-xs" type="button" @click="fileInput?.click()">
          <FileUp :size="12" /> Import file…
        </button>
        <input
          ref="fileInput"
          type="file"
          accept=".sh,.bash,text/plain,text/x-sh"
          class="hidden"
          @change="importFile"
        />
      </div>
      <textarea
        id="se-content"
        ref="editor"
        v-model="form.content"
        class="field selectable h-[46vh] resize-y py-2 font-mono text-xs leading-5 whitespace-pre"
        spellcheck="false"
        autocapitalize="off"
        autocomplete="off"
        wrap="off"
        @keydown="onKey"
      />
    </div>

    <label class="mt-3 flex items-start gap-2">
      <input v-model="form.needsRoot" type="checkbox" class="mt-1 accent-[var(--accent)]" />
      <span>
        <span class="font-medium">Needs root</span>
        <span class="block text-xs text-fg-muted">"Run with sudo" is pre-selected for non-root logins.</span>
      </span>
    </label>

    <p class="mt-3 text-xs text-fg-muted">
      Result columns: when set, lines printed as <code>value1|value2|…</code> in <code>DEVNEST_OUTPUT=rows</code> mode
      are merged into one table by "Run on servers". Leave empty to just collect the raw output.
    </p>
    <p v-if="error" class="selectable mt-3 rounded-md bg-danger-soft px-3 py-2 text-xs text-danger">{{ error }}</p>

    <template #footer>
      <button class="btn" :disabled="busy" @click="emit('close')">Cancel</button>
      <button class="btn btn-primary" :disabled="busy" @click="save">
        <Save :size="14" /> {{ busy ? "Saving…" : script ? "Save" : "Create" }}
      </button>
    </template>
  </Modal>
</template>
