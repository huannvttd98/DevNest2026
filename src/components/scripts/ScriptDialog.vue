<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Copy, Play, Server, ShieldAlert } from "lucide-vue-next";
import Modal from "@/components/common/Modal.vue";
import { scriptsApi, type Script } from "@/modules/scripts/api";
import { errorMessage } from "@/lib/ipc";
import { useTabsStore } from "@/stores/tabs";
import { useConnectionsStore } from "@/stores/connections";
import { useToastStore } from "@/stores/toasts";

const props = defineProps<{ script: Script }>();
const emit = defineEmits<{ close: []; bulk: [] }>();

const tabs = useTabsStore();
const connections = useConnectionsStore();
const toasts = useToastStore();

const lines = computed(() => props.script.content.replace(/\r\n/g, "\n").replace(/\n$/, "").split("\n"));

/** Terminals with a live shell the script can be typed into. */
const targets = computed(() => tabs.tabs.filter((t) => t.state === "connected" && t.terminalId));
const targetId = ref<string>(targets.value.find((t) => t.id === tabs.activeId)?.id ?? targets.value[0]?.id ?? "");
const target = computed(() => targets.value.find((t) => t.id === targetId.value) ?? null);
const enabled = ref<string[]>([]);
const sudo = ref(false);
const busy = ref(false);

function label(t: (typeof targets.value)[number]) {
  const c = connections.byId.get(t.connectionId);
  return c ? `${t.title} — ${c.username}@${c.host}` : t.title;
}

// Keep a valid selection when terminals open / close while the dialog is shown.
watch(targets, (list) => {
  if (!list.some((t) => t.id === targetId.value)) targetId.value = list[0]?.id ?? "";
});

// Suggest sudo when the script needs root and the target does not log in as root.
watch(
  target,
  (t) => {
    const user = t ? connections.byId.get(t.connectionId)?.username : undefined;
    sudo.value = props.script.needs_root && user !== "root";
  },
  { immediate: true },
);

async function copy() {
  try {
    await navigator.clipboard.writeText(props.script.content);
    toasts.success("Script copied");
  } catch (e) {
    toasts.error("Could not copy the script", errorMessage(e));
  }
}

async function run() {
  const t = target.value;
  if (!t?.terminalId || busy.value) return;
  busy.value = true;
  try {
    await scriptsApi.run(t.terminalId, props.script.id, enabled.value, sudo.value);
    tabs.activate(t.id);
    toasts.success("Script started", `${props.script.name} → ${t.title}`);
    emit("close");
  } catch (e) {
    toasts.error("Could not run the script", errorMessage(e));
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Modal :title="script.name" width="900px" @close="emit('close')">
    <p class="text-fg-muted">{{ script.description }}</p>

    <!-- source -->
    <div class="mt-3 overflow-hidden rounded-lg border border-line">
      <div class="flex h-8 items-center gap-2 border-b border-line bg-surface-2 pr-1 pl-3 text-xs text-fg-muted">
        <span class="font-mono">{{ script.file_name }}</span>
        <span class="text-fg-subtle">· {{ script.language }} · {{ lines.length }} lines</span>
        <button class="btn btn-ghost ml-auto h-6 px-2 text-xs" @click="copy"><Copy :size="12" /> Copy</button>
      </div>
      <div class="selectable max-h-[45vh] overflow-auto bg-surface font-mono text-xs leading-5">
        <table class="w-full border-collapse">
          <tbody>
            <tr v-for="(line, i) in lines" :key="i" class="align-top">
              <td class="w-10 pr-3 text-right text-fg-subtle select-none">{{ i + 1 }}</td>
              <td class="pr-3 whitespace-pre">{{ line }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <!-- run -->
    <div class="mt-4 space-y-3">
      <div>
        <label class="label" for="script-target">Run in terminal</label>
        <select id="script-target" v-model="targetId" class="field" :disabled="!targets.length">
          <option v-if="!targets.length" value="">No connected terminal – open one first</option>
          <option v-for="t in targets" :key="t.id" :value="t.id">{{ label(t) }}</option>
        </select>
        <p class="mt-1 text-[11px] text-fg-subtle">
          The script is uploaded to a private file in /tmp (deleted when it starts) and typed into this terminal. Make
          sure the terminal is at a shell prompt on that server.
        </p>
      </div>

      <label v-for="o in script.options" :key="o.id" class="flex items-start gap-2">
        <input v-model="enabled" type="checkbox" :value="o.id" class="mt-1 accent-[var(--accent)]" />
        <span>
          <span class="font-medium">{{ o.label }}</span>
          <span class="block text-xs text-fg-muted">{{ o.description }}</span>
        </span>
      </label>

      <label class="flex items-start gap-2">
        <input v-model="sudo" type="checkbox" class="mt-1 accent-[var(--accent)]" />
        <span>
          <span class="font-medium">Run with sudo</span>
          <span class="block text-xs text-fg-muted">
            {{ script.needs_root ? "This script needs root to read the server configuration." : "Run as root." }}
            A sudo password prompt, if any, appears in the terminal.
          </span>
        </span>
      </label>

      <p
        v-if="enabled.length"
        class="flex items-center gap-1.5 rounded-md bg-warn-soft px-2.5 py-1.5 text-xs text-warn"
      >
        <ShieldAlert :size="13" class="shrink-0" /> The selected options write temporary files on the server.
      </p>
    </div>

    <template #footer>
      <button class="btn mr-auto" title="Run on several saved servers and merge the results" @click="emit('bulk')">
        <Server :size="14" /> Run on servers…
      </button>
      <button class="btn" @click="emit('close')">Close</button>
      <button class="btn btn-primary" :disabled="!target || busy" @click="run">
        <Play :size="14" /> {{ busy ? "Starting…" : "Run" }}
      </button>
    </template>
  </Modal>
</template>
