<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import {
  CircleAlert,
  CircleCheck,
  CircleDashed,
  CircleSlash,
  Copy,
  KeyRound,
  LoaderCircle,
  Play,
  Search,
  ShieldAlert,
  Square,
} from "lucide-vue-next";
import Modal from "@/components/common/Modal.vue";
import { scriptsApi, type Script } from "@/modules/scripts/api";
import { parseOutput, rowTone, cellTone, toTsv, type ServerReport, type Tone } from "@/modules/scripts/report";
import { CancelledError, runWithPrompts } from "@/modules/ssh/prompts";
import { splitArgs } from "@/modules/scripts/args";
import { errorMessage, toAppError, type AppError } from "@/lib/ipc";
import { useConnectionsStore } from "@/stores/connections";
import { useToastStore } from "@/stores/toasts";
import type { Connection } from "@/modules/connections/types";

const props = defineProps<{ script: Script }>();
const emit = defineEmits<{ close: [] }>();

const store = useConnectionsStore();
const toasts = useToastStore();

/** Servers handled at the same time. */
const CONCURRENCY = 4;
/** Errors that need user input (host key, password, passphrase): handled one at a time. */
const PROMPT_CODES = new Set([
  "HOST_KEY_UNKNOWN",
  "HOST_KEY_CHANGED",
  "AUTH_PASSWORD_REQUIRED",
  "KEY_PASSPHRASE_REQUIRED",
]);

type Phase = "select" | "running" | "done";
type RunStatus = "queued" | "running" | "waiting" | "ok" | "failed" | "skipped";
interface Result {
  connection: Connection;
  status: RunStatus;
  report?: ServerReport;
  error?: string;
  stderr?: string;
  /** Backend run id of the exec in flight (for Stop). */
  runId?: string;
}

const phase = ref<Phase>("select");
const filter = ref("");
const selected = ref<Set<string>>(new Set());
const enabled = ref<string[]>([]);
const sudo = ref(props.script.needs_root);
const argsText = ref("");
/** Arguments parsed when the run starts (user scripts only). */
let runArgs: string[] = [];
const results = reactive(new Map<string, Result>());
const order = ref<string[]>([]);
const stopping = ref(false);
const problemsOnly = ref(false);
const expanded = ref<string | null>(null);

// ---------------------------------------------------------------- selection
const groups = computed(() => {
  const q = filter.value.trim().toLowerCase();
  const match = (c: Connection) => !q || [c.name, c.host, c.username].some((v) => v.toLowerCase().includes(q));
  const list = store.groups.map((g) => ({
    id: g.id,
    name: g.name,
    connections: store.connections.filter((c) => c.group_id === g.id && match(c)),
  }));
  list.push({ id: "", name: "Ungrouped", connections: store.connections.filter((c) => !c.group_id && match(c)) });
  return list.filter((g) => g.connections.length);
});
const visible = computed(() => groups.value.flatMap((g) => g.connections));

function toggle(id: string, on?: boolean) {
  const next = new Set(selected.value);
  if (on ?? !next.has(id)) next.add(id);
  else next.delete(id);
  selected.value = next;
}
function setMany(list: Connection[], on: boolean) {
  const next = new Set(selected.value);
  for (const c of list) {
    if (on) next.add(c.id);
    else next.delete(c.id);
  }
  selected.value = next;
}
const allOn = (list: Connection[]) => list.length > 0 && list.every((c) => selected.value.has(c.id));

// ---------------------------------------------------------------- run
const list = computed(() => order.value.map((id) => results.get(id)!).filter(Boolean));
const finished = computed(() => list.value.filter((r) => ["ok", "failed", "skipped"].includes(r.status)).length);
const count = (s: RunStatus) => list.value.filter((r) => r.status === s).length;

function useSudo(c: Connection) {
  return sudo.value && c.username !== "root";
}

/** Same shape as the backend's error, so it passes through `runWithPrompts` unchanged. */
const STOPPED: AppError = { code: "CANCELLED", message: "Stopped" };
/** Settles (rejects) when the user clicks Stop, so no run waits on a stuck server. */
let stopped: Promise<never> = new Promise(() => {});
let signalStop = () => {};

function exec(r: Result, overrides?: { password?: string; passphrase?: string }, save?: boolean) {
  const c = r.connection;
  const runId = crypto.randomUUID();
  r.runId = runId;
  const call = scriptsApi.exec(
    c.id,
    props.script.id,
    { options: enabled.value, args: runArgs, sudo: useSudo(c) },
    overrides,
    save,
    runId,
  );
  return Promise.race([call, stopped]).finally(() => {
    if (r.runId === runId) r.runId = undefined;
  });
}

function stop() {
  stopping.value = true;
  signalStop();
  for (const r of results.values()) {
    if (r.runId) void scriptsApi.cancelExec(r.runId).catch(() => {});
  }
}

function finish(r: Result, out: Awaited<ReturnType<typeof exec>>) {
  r.report = parseOutput(out, props.script.columns.length > 0);
  r.stderr = out.stderr.trim() || undefined;
  r.status = r.report.ok ? "ok" : "failed";
  r.error = r.report.error;
}

function fail(r: Result, e: unknown) {
  const err = toAppError(e);
  if (err.code === "CANCELLED" && err.details?.prompt === true) {
    // The user cancelled the server's verification question.
    r.status = "skipped";
    r.error = "Cancelled";
  } else if (err.code === "CANCELLED") {
    r.status = "skipped";
    r.error = "Stopped";
  } else if (e instanceof CancelledError) {
    r.status = "skipped";
    r.error = "Cancelled";
  } else {
    r.status = "failed";
    r.error = errorMessage(e);
  }
}

let prompts: Promise<void> = Promise.resolve();
/** Bumped on every start, so a previous (stopped) run never touches the new one. */
let generation = 0;

async function runOne(r: Result) {
  r.status = "running";
  try {
    finish(r, await exec(r));
    return;
  } catch (e) {
    if (!PROMPT_CODES.has(toAppError(e).code)) return fail(r, e);
  }
  // Needs a password / passphrase / host key decision: queue behind other prompts.
  r.status = "waiting";
  const turn = prompts.then(async () => {
    if (stopping.value) {
      r.status = "skipped";
      r.error = "Stopped";
      return;
    }
    r.status = "running";
    const c = r.connection;
    try {
      const out = await runWithPrompts(
        { connectionName: c.name, username: c.username, host: c.host, allowSave: true },
        (overrides, save) => exec(r, overrides, save),
      );
      finish(r, out);
    } catch (e) {
      fail(r, e);
    }
  });
  prompts = turn;
  await turn;
}

async function start() {
  const targets = store.connections.filter((c) => selected.value.has(c.id));
  try {
    runArgs = props.script.builtin ? [] : splitArgs(argsText.value);
  } catch (e) {
    toasts.error("Invalid arguments", errorMessage(e));
    return;
  }
  if (!targets.length) return;
  const gen = ++generation;
  prompts = Promise.resolve();
  results.clear();
  order.value = targets.map((c) => c.id);
  for (const c of targets) results.set(c.id, { connection: c, status: "queued" });
  stopping.value = false;
  stopped = new Promise<never>((_, reject) => {
    signalStop = () => reject(STOPPED);
  });
  stopped.catch(() => {}); // only observed through Promise.race
  expanded.value = null;
  phase.value = "running";

  const queue = targets.map((c) => results.get(c.id)!);
  await Promise.all(
    Array.from({ length: Math.min(CONCURRENCY, queue.length) }, async () => {
      for (let r = queue.shift(); r; r = queue.shift()) {
        if (stopping.value) {
          r.status = "skipped";
          r.error = "Stopped";
          continue;
        }
        await runOne(r);
      }
    }),
  );
  if (gen !== generation) return;
  phase.value = "done";
  toasts.success("Run finished", `${count("ok")} ok · ${count("failed")} failed · ${count("skipped")} skipped`);
}

// ---------------------------------------------------------------- report
const header = computed(() =>
  props.script.columns.length ? ["Server", ...props.script.columns] : ["Server", "Output"],
);
const tableRows = computed(() =>
  list.value.flatMap((r) =>
    (r.report?.rows ?? []).map((row) => ({ server: r.connection.name, id: r.connection.id, row })),
  ),
);
const shownRows = computed(() =>
  problemsOnly.value
    ? tableRows.value.filter((t) => rowTone(t.row) !== "ok" && rowTone(t.row) !== null)
    : tableRows.value,
);
const toneCount = (t: Tone) => tableRows.value.filter((r) => rowTone(r.row) === t).length;

async function copyReport() {
  const rows = shownRows.value.map((t) => [t.server, ...t.row]);
  for (const r of list.value) {
    if (r.status !== "ok") rows.push([r.connection.name, `ERROR: ${r.error ?? r.status}`]);
    else if (!r.report?.rows.length && r.report?.notes.length)
      rows.push([r.connection.name, r.report.notes.join(" · ")]);
  }
  try {
    await navigator.clipboard.writeText(toTsv(header.value, rows));
    toasts.success("Report copied", "Paste it into Excel or Google Sheets.");
  } catch (e) {
    toasts.error("Could not copy the report", errorMessage(e));
  }
}

const toneClass: Record<Tone, string> = {
  danger: "text-danger font-medium",
  warn: "text-warn font-medium",
  ok: "text-ok",
};
const statusIcon = {
  queued: CircleDashed,
  running: LoaderCircle,
  waiting: KeyRound,
  ok: CircleCheck,
  failed: CircleAlert,
  skipped: CircleSlash,
};
const statusClass: Record<RunStatus, string> = {
  queued: "text-fg-subtle",
  running: "text-accent animate-spin",
  waiting: "text-warn",
  ok: "text-ok",
  failed: "text-danger",
  skipped: "text-fg-subtle",
};

/** Script output (non-row lines) plus stderr. */
function outputText(r: Result) {
  return [...(r.report?.notes ?? []), r.stderr ? `stderr:\n${r.stderr}` : ""].filter(Boolean).join("\n");
}

function summary(r: Result) {
  if (r.status === "waiting") return "Waiting for your input…";
  if (r.status === "running") return "Running…";
  if (r.status === "queued") return "Queued";
  if (r.status !== "ok") return r.error ?? r.status;
  const rows = r.report?.rows ?? [];
  if (!rows.length) return r.report?.notes[0] ?? "No output";
  const bad = rows.filter((row) => rowTone(row) === "danger").length;
  return bad ? `${rows.length} rows · ${bad} problem(s)` : `${rows.length} rows · no problems`;
}
</script>

<template>
  <Modal
    :title="`Run on servers — ${script.name}`"
    width="1150px"
    :dismissable="phase !== 'running'"
    @close="emit('close')"
  >
    <!-- ======================= select -->
    <template v-if="phase === 'select'">
      <div class="grid gap-4 md:grid-cols-[minmax(0,1fr)_300px]">
        <div class="min-w-0">
          <div class="mb-2 flex items-center gap-2">
            <div class="relative flex-1">
              <Search
                :size="13"
                class="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-fg-subtle"
              />
              <input
                v-model="filter"
                class="field h-8 pl-7 text-xs"
                placeholder="Filter servers"
                aria-label="Filter servers"
              />
            </div>
            <button class="btn h-8 text-xs" @click="setMany(visible, !allOn(visible))">
              {{ allOn(visible) ? "Select none" : "Select all" }}
            </button>
          </div>
          <div class="max-h-[50vh] overflow-y-auto rounded-lg border border-line">
            <p v-if="!groups.length" class="p-4 text-center text-xs text-fg-muted">No servers match.</p>
            <div v-for="g in groups" :key="g.id" class="border-b border-line last:border-b-0">
              <label class="flex h-8 items-center gap-2 bg-surface-2 px-3 text-xs font-medium text-fg-muted">
                <input
                  type="checkbox"
                  class="accent-[var(--accent)]"
                  :checked="allOn(g.connections)"
                  @change="setMany(g.connections, ($event.target as HTMLInputElement).checked)"
                />
                {{ g.name }} <span class="text-fg-subtle">{{ g.connections.length }}</span>
              </label>
              <label
                v-for="c in g.connections"
                :key="c.id"
                class="flex h-8 items-center gap-2 px-3 pl-7 hover:bg-hover"
              >
                <input
                  type="checkbox"
                  class="accent-[var(--accent)]"
                  :checked="selected.has(c.id)"
                  @change="toggle(c.id)"
                />
                <span class="truncate text-[13px]">{{ c.name }}</span>
                <span class="ml-auto truncate text-[11px] text-fg-subtle">{{ c.username }}@{{ c.host }}</span>
              </label>
            </div>
          </div>
        </div>

        <div class="space-y-3">
          <p class="text-xs text-fg-muted">
            The script runs in the background over SSH ({{ CONCURRENCY }} servers at a time). Servers that are not
            connected are connected first and disconnected afterwards; saved passwords are used, missing ones are asked
            for one by one.
          </p>
          <div v-if="!script.builtin">
            <label class="label" for="bulk-args"
              >Arguments <span class="font-normal text-fg-subtle">(optional)</span></label
            >
            <input
              id="bulk-args"
              v-model="argsText"
              class="field font-mono text-xs"
              placeholder="e.g. /var/www 'my folder'"
            />
            <p class="mt-1 text-[11px] text-fg-subtle">Passed as $1, $2, … to the script on every server.</p>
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
              <span class="font-medium">Use sudo for non-root users</span>
              <span class="block text-xs text-fg-muted">
                Runs <code>sudo -n</code>: works only with passwordless sudo. Root logins never use sudo.
              </span>
            </span>
          </label>
          <p
            v-if="enabled.length"
            class="flex items-center gap-1.5 rounded-md bg-warn-soft px-2.5 py-1.5 text-xs text-warn"
          >
            <ShieldAlert :size="13" class="shrink-0" /> The selected options change files on every selected server.
          </p>
        </div>
      </div>
    </template>

    <!-- ======================= running / done -->
    <template v-else>
      <div class="mb-3 flex flex-wrap items-center gap-x-4 gap-y-1 text-xs">
        <span class="font-medium">{{ finished }} / {{ list.length }} servers</span>
        <span class="text-ok">{{ count("ok") }} ok</span>
        <span class="text-danger">{{ count("failed") }} failed</span>
        <span v-if="count('skipped')" class="text-fg-muted">{{ count("skipped") }} skipped</span>
        <span v-if="tableRows.length" class="text-fg-muted">
          · rows: <span class="text-danger">{{ toneCount("danger") }} problem</span> ·
          <span class="text-warn">{{ toneCount("warn") }} check</span> ·
          <span class="text-ok">{{ toneCount("ok") }} ok</span>
        </span>
      </div>

      <!-- per server -->
      <div class="max-h-[28vh] overflow-y-auto rounded-lg border border-line">
        <div v-for="r in list" :key="r.connection.id" class="border-b border-line last:border-b-0">
          <button
            class="flex h-8 w-full items-center gap-2 px-3 text-left hover:bg-hover"
            :disabled="!r.stderr && !r.report?.notes.length"
            @click="expanded = expanded === r.connection.id ? null : r.connection.id"
          >
            <component :is="statusIcon[r.status]" :size="14" class="shrink-0" :class="statusClass[r.status]" />
            <span class="w-48 shrink-0 truncate text-[13px]">{{ r.connection.name }}</span>
            <span class="w-56 shrink-0 truncate text-[11px] text-fg-subtle"
              >{{ r.connection.username }}@{{ r.connection.host }}</span
            >
            <span
              class="min-w-0 flex-1 truncate text-xs"
              :class="r.status === 'failed' ? 'text-danger' : 'text-fg-muted'"
            >
              {{ summary(r) }}
            </span>
          </button>
          <pre
            v-if="expanded === r.connection.id"
            class="selectable max-h-48 overflow-auto bg-surface-2 px-3 py-2 font-mono text-[11px] whitespace-pre-wrap"
            >{{ outputText(r) }}</pre>
        </div>
      </div>

      <!-- raw output (scripts without result columns) -->
      <template v-if="!script.columns.length">
        <h3 class="mt-3 mb-2 text-xs font-semibold tracking-wider text-fg-muted uppercase">Output</h3>
        <div class="selectable max-h-[40vh] space-y-2 overflow-auto">
          <p v-if="!list.some((r) => r.report)" class="py-4 text-center text-xs text-fg-muted">Waiting for results…</p>
          <div v-for="r in list.filter((x) => x.report)" :key="r.connection.id" class="rounded-lg border border-line">
            <div class="flex items-center gap-2 border-b border-line bg-surface-2 px-3 py-1 text-xs">
              <span class="font-medium">{{ r.connection.name }}</span>
              <span class="text-fg-subtle">{{ r.connection.username }}@{{ r.connection.host }}</span>
              <span v-if="r.status === 'failed'" class="ml-auto text-danger">{{ r.error }}</span>
            </div>
            <pre class="max-h-60 overflow-auto px-3 py-2 font-mono text-[11px] whitespace-pre-wrap">{{
              outputText(r) || "(no output)"
            }}</pre>
          </div>
        </div>
      </template>

      <!-- merged table -->
      <template v-if="script.columns.length">
        <div class="mt-3 mb-2 flex items-center gap-3">
          <h3 class="text-xs font-semibold tracking-wider text-fg-muted uppercase">Results</h3>
          <label class="flex items-center gap-1.5 text-xs">
            <input v-model="problemsOnly" type="checkbox" class="accent-[var(--accent)]" /> Problems only
          </label>
        </div>
        <div class="selectable max-h-[40vh] overflow-auto rounded-lg border border-line">
          <table class="w-full border-collapse text-xs">
            <thead class="sticky top-0 bg-surface-2 text-left text-fg-muted">
              <tr>
                <th v-for="h in header" :key="h" class="px-2.5 py-1.5 font-medium whitespace-nowrap">{{ h }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="!shownRows.length">
                <td :colspan="header.length" class="px-2.5 py-4 text-center text-fg-muted">
                  {{ phase === "running" ? "Waiting for results…" : "No rows." }}
                </td>
              </tr>
              <tr
                v-for="(t, i) in shownRows"
                :key="`${t.id}-${i}`"
                class="border-t border-line align-top hover:bg-hover"
              >
                <td class="px-2.5 py-1 whitespace-nowrap">{{ t.server }}</td>
                <td
                  v-for="(cell, j) in t.row"
                  :key="j"
                  class="px-2.5 py-1"
                  :class="[
                    cellTone(cell) ? toneClass[cellTone(cell)!] : '',
                    j === 3 ? 'font-mono break-all' : 'whitespace-nowrap',
                  ]"
                >
                  {{ cell }}
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>
    </template>

    <template #footer>
      <template v-if="phase === 'select'">
        <span class="mr-auto text-xs text-fg-muted">{{ selected.size }} selected</span>
        <button class="btn" @click="emit('close')">Cancel</button>
        <button class="btn btn-primary" :disabled="!selected.size" @click="start">
          <Play :size="14" /> Run on {{ selected.size }} server{{ selected.size === 1 ? "" : "s" }}
        </button>
      </template>
      <template v-else>
        <button v-if="phase === 'running'" class="btn" :disabled="stopping" @click="stop">
          <Square :size="13" /> {{ stopping ? "Stopping…" : "Stop" }}
        </button>
        <button class="btn mr-auto" :disabled="phase === 'running'" @click="phase = 'select'">Back</button>
        <button class="btn" :disabled="!list.length" @click="copyReport"><Copy :size="13" /> Copy report</button>
        <button class="btn btn-primary" :disabled="phase === 'running'" @click="emit('close')">Close</button>
      </template>
    </template>
  </Modal>
</template>
