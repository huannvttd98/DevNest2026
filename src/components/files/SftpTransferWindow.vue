<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { ArrowUp, BookOpen, Download, File, Folder, HardDrive, LoaderCircle, RefreshCw, Server } from "lucide-vue-next";
import DialogHost from "@/components/dialogs/DialogHost.vue";
import Modal from "@/components/common/Modal.vue";
import Toasts from "@/components/common/Toasts.vue";
import { connectionsApi } from "@/modules/connections/api";
import { filesApi, type LocalDirectory, type LocalFileEntry } from "@/modules/files/api";
import { sshApi, type RemoteDirectory, type RemoteFileEntry } from "@/modules/ssh/api";
import { toAppError } from "@/lib/ipc";
import { useDialogStore } from "@/stores/dialogs";
import { useToastStore } from "@/stores/toasts";
import { useUiStore } from "@/stores/ui";
import type { Connection } from "@/modules/connections/types";

const props = defineProps<{ connectionId: string }>();

const dialogs = useDialogStore();
const toasts = useToastStore();
useUiStore();

const connection = ref<Connection | null>(null);
const remoteDirectory = ref<RemoteDirectory | null>(null);
const remoteLoading = ref(false);
const remoteError = ref("");
const localDirectory = ref<LocalDirectory | null>(null);
const localRoot = ref<string | null>(null);
const localLoading = ref(false);
const localError = ref("");
const dragOver = ref(false);
const transferring = ref<string | null>(null);
const selectedRemotePath = ref<string | null>(null);
const expandedRemotePath = ref<string | null>(null);
const previewFile = ref<RemoteFileEntry | null>(null);
const previewContent = ref("");
const previewLoading = ref(false);
const previewError = ref("");
let previewRequestId = 0;

const remoteParent = computed(() => (remoteDirectory.value ? parentRemotePath(remoteDirectory.value.path) : null));
const isAtLocalRoot = computed(() => localDirectory.value?.path === localRoot.value);
const selectedRemoteFile = computed(
  () =>
    remoteDirectory.value?.entries.find((entry) => entry.path === selectedRemotePath.value && !entry.is_dir) ?? null,
);
const selectedRemoteIsDocument = computed(
  () => !!selectedRemoteFile.value && isDocumentFile(selectedRemoteFile.value.name),
);

function parentRemotePath(path: string): string | null {
  const trimmed = path.replace(/\/+$/, "");
  if (!trimmed || trimmed === "/") return null;
  const separator = trimmed.lastIndexOf("/");
  return separator <= 0 ? "/" : trimmed.slice(0, separator);
}

function formatSize(size: number | null): string {
  if (size === null) return "";
  if (size < 1024) return `${size} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = size / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}

function formatTimestamp(timestamp: string | null): string {
  if (!timestamp) return "Unavailable (SFTP v3)";
  const date = new Date(timestamp);
  return Number.isNaN(date.getTime()) ? timestamp : date.toLocaleString();
}

function formatCompactTimestamp(timestamp: string | null): string {
  if (!timestamp) return "Unavailable";
  const date = new Date(timestamp);
  return Number.isNaN(date.getTime())
    ? timestamp
    : date.toLocaleString(undefined, {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
      });
}

function selectRemoteEntry(entry: RemoteFileEntry) {
  if (entry.is_dir) return;
  selectedRemotePath.value = entry.path;
  expandedRemotePath.value = expandedRemotePath.value === entry.path ? null : entry.path;
}

function isDocumentFile(name: string): boolean {
  return /\.docx?$/i.test(name);
}

async function previewDocument(entry: RemoteFileEntry) {
  const requestId = ++previewRequestId;
  previewFile.value = entry;
  previewContent.value = "";
  previewError.value = "";
  previewLoading.value = true;
  try {
    const bytes = await sshApi.readRemoteDocument(props.connectionId, entry.path);
    const { Ream } = await import("reamkit");
    const markdown = await Ream.parse(bytes).convert("md");
    if (requestId === previewRequestId) previewContent.value = new TextDecoder().decode(markdown);
  } catch (error) {
    if (requestId === previewRequestId) previewError.value = toAppError(error).message;
  } finally {
    if (requestId === previewRequestId) previewLoading.value = false;
  }
}

function openRemoteEntry(entry: RemoteFileEntry) {
  if (entry.is_dir) {
    void loadRemote(entry.path);
  } else if (isDocumentFile(entry.name)) {
    void previewDocument(entry);
  }
}

function closeDocumentPreview() {
  previewRequestId++;
  previewFile.value = null;
  previewLoading.value = false;
}

async function loadRemote(path = remoteDirectory.value?.path ?? ".") {
  if (!connection.value) return;
  remoteLoading.value = true;
  remoteError.value = "";
  selectedRemotePath.value = null;
  expandedRemotePath.value = null;
  try {
    remoteDirectory.value = await sshApi.listRemoteDir(connection.value.id, path);
  } catch (error) {
    remoteError.value = toAppError(error).message;
  } finally {
    remoteLoading.value = false;
  }
}

async function loadLocal(path: string): Promise<LocalDirectory | null> {
  localLoading.value = true;
  localError.value = "";
  try {
    const directory = await filesApi.listLocalDir(path);
    localDirectory.value = directory;
    return directory;
  } catch (error) {
    localError.value = toAppError(error).message;
    return null;
  } finally {
    localLoading.value = false;
  }
}

async function chooseLocalFolder(): Promise<LocalDirectory | null> {
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Choose a local download folder",
    });
    if (typeof selected !== "string") return null;
    localRoot.value = null;
    localDirectory.value = null;
    const directory = await loadLocal(selected);
    if (directory) localRoot.value = directory.path;
    return directory;
  } catch (error) {
    toasts.error("Cannot open local folder", toAppError(error).message);
    return null;
  }
}

function goUpRemote() {
  if (remoteParent.value) void loadRemote(remoteParent.value);
}

function goUpLocal() {
  const parent = localDirectory.value?.parent;
  if (parent && !isAtLocalRoot.value) void loadLocal(parent);
}

function startDrag(event: DragEvent, entry: RemoteFileEntry) {
  if (!event.dataTransfer || entry.is_dir) return;
  event.dataTransfer.effectAllowed = "copy";
  const file = JSON.stringify({ path: entry.path, name: entry.name });
  event.dataTransfer.setData("application/x-devnest-remote-file", file);
  event.dataTransfer.setData("text/plain", file);
}

function allowLocalDrop(event: DragEvent) {
  event.preventDefault();
  if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  dragOver.value = true;
}

function droppedFile(event: DragEvent): { path: string; name: string } | null {
  const transfer = event.dataTransfer;
  if (!transfer) return null;
  const raw = transfer.getData("application/x-devnest-remote-file") || transfer.getData("text/plain");
  if (!raw) return null;
  try {
    const value: unknown = JSON.parse(raw);
    if (
      typeof value === "object" &&
      value !== null &&
      "path" in value &&
      "name" in value &&
      typeof value.path === "string" &&
      typeof value.name === "string"
    ) {
      return { path: value.path, name: value.name };
    }
  } catch {
    const legacyEntry = remoteDirectory.value?.entries.find(
      (entry) => !entry.is_dir && entry.name === transfer.getData("text/plain"),
    );
    if (legacyEntry) return { path: legacyEntry.path, name: legacyEntry.name };
  }
  toasts.error("Download failed", "Could not identify the dragged server file. Select it and click Download.");
  return null;
}

async function downloadFile(file: { path: string; name: string }, target: LocalFileEntry | LocalDirectory) {
  if (!connection.value || transferring.value) return;
  transferring.value = file.path;
  try {
    let savedPath: string;
    try {
      savedPath = await sshApi.download(connection.value.id, file.path, target.path, file.name);
    } catch (error) {
      if (toAppError(error).code !== "FILE_EXISTS") throw error;
      const replace = await dialogs.confirm({
        title: "Replace local file?",
        message: `${file.name} already exists in this folder. Do you want to replace it?`,
        confirmText: "Replace",
        danger: true,
      });
      if (!replace) return;
      savedPath = await sshApi.download(connection.value.id, file.path, target.path, file.name, true);
    }
    toasts.success("File downloaded", savedPath);
    await loadLocal(target.path);
  } catch (error) {
    toasts.error("Download failed", toAppError(error).message);
  } finally {
    transferring.value = null;
  }
}

async function downloadSelectedFile() {
  const file = selectedRemoteFile.value;
  if (!file) return;
  let destination = localDirectory.value;
  if (!destination) destination = await chooseLocalFolder();
  if (destination) await downloadFile(file, destination);
}

async function dropFile(event: DragEvent, target: LocalFileEntry | LocalDirectory) {
  event.preventDefault();
  event.stopPropagation();
  dragOver.value = false;
  const file = droppedFile(event);
  if (file) await downloadFile(file, target);
}

onMounted(async () => {
  if (!props.connectionId) {
    remoteError.value = "No SSH connection was specified.";
    return;
  }
  try {
    const all = await connectionsApi.list();
    connection.value = all.find((item) => item.id === props.connectionId) ?? null;
    if (!connection.value) {
      remoteError.value = "This SSH connection no longer exists.";
      return;
    }
    await loadRemote(".");
  } catch (error) {
    remoteError.value = toAppError(error).message;
  }
});
</script>

<template>
  <main class="flex h-full flex-col bg-app">
    <header class="flex h-12 shrink-0 items-center gap-2 border-b border-line bg-surface px-4">
      <Server :size="16" class="text-accent" />
      <div class="min-w-0 flex-1">
        <h1 class="truncate text-sm font-semibold">Server files</h1>
        <p class="truncate text-[11px] text-fg-muted">
          {{
            connection ? `${connection.username}@${connection.host}:${connection.port}` : "Connecting to file browser…"
          }}
        </p>
      </div>
      <span class="hidden text-xs text-fg-subtle sm:inline">
        Select a server file and click Download, or drag it to a local folder
      </span>
    </header>

    <div class="grid min-h-0 flex-1 grid-cols-2 grid-rows-[minmax(0,1fr)] divide-x divide-line">
      <section class="flex min-h-0 min-w-0 flex-col">
        <div class="flex h-10 shrink-0 items-center gap-2 border-b border-line bg-surface-2 px-3">
          <button
            class="icon-btn"
            :disabled="!remoteParent || remoteLoading"
            title="Go to parent folder"
            aria-label="Go to parent folder"
            @click="goUpRemote"
          >
            <ArrowUp :size="15" />
          </button>
          <div class="min-w-0 flex-1 truncate font-mono text-xs" :title="remoteDirectory?.path">
            {{ remoteDirectory?.path ?? "Server" }}
          </div>
          <button
            class="icon-btn"
            :disabled="remoteLoading || !connection"
            title="Refresh server files"
            @click="loadRemote()"
          >
            <RefreshCw :size="14" :class="remoteLoading ? 'animate-spin' : ''" />
          </button>
        </div>

        <div class="min-h-0 flex-1 overflow-y-auto p-1">
          <div
            v-if="remoteLoading && !remoteDirectory"
            class="flex h-full items-center justify-center gap-2 text-xs text-fg-muted"
          >
            <LoaderCircle :size="15" class="animate-spin" /> Loading server files…
          </div>
          <div v-else-if="remoteError" class="m-3 rounded-md bg-danger-soft p-3 text-xs text-danger" role="alert">
            <p>{{ remoteError }}</p>
            <button class="btn mt-2 h-7 text-xs" @click="loadRemote()">Retry</button>
          </div>
          <div v-else-if="!remoteDirectory?.entries.length" class="p-4 text-center text-xs text-fg-muted">
            This folder is empty.
          </div>
          <button
            v-for="entry in remoteDirectory?.entries"
            :key="entry.path"
            class="flex w-full flex-col items-stretch rounded px-2 py-2 text-left text-xs hover:bg-hover"
            :class="[
              !entry.is_dir ? 'cursor-grab active:cursor-grabbing' : 'cursor-default',
              selectedRemotePath === entry.path ? 'bg-accent-soft text-fg' : '',
            ]"
            :draggable="!entry.is_dir"
            :aria-expanded="entry.is_dir ? undefined : expandedRemotePath === entry.path"
            :title="
              entry.is_dir
                ? 'Double-click to open folder'
                : isDocumentFile(entry.name)
                  ? 'Click to select and view details; double-click to read'
                  : 'Click to select and view file details'
            "
            @click="selectRemoteEntry(entry)"
            @dblclick="openRemoteEntry(entry)"
            @dragstart="startDrag($event, entry)"
          >
            <span class="flex min-w-0 items-center gap-2">
              <Folder v-if="entry.is_dir" :size="15" class="shrink-0 text-accent" />
              <File v-else :size="15" class="shrink-0 text-fg-subtle" />
              <span class="min-w-0 flex-1 truncate">{{ entry.name }}</span>
              <span v-if="!entry.is_dir" class="shrink-0 whitespace-nowrap text-[10px] text-fg-subtle">
                {{ formatSize(entry.size) }}
              </span>
              <span
                v-if="!entry.is_dir"
                class="hidden shrink-0 whitespace-nowrap text-[10px] text-fg-subtle sm:inline"
                :title="`Modified: ${formatTimestamp(entry.modified_at)}`"
              >
                {{ formatCompactTimestamp(entry.modified_at) }}
              </span>
              <LoaderCircle v-if="transferring === entry.path" :size="13" class="animate-spin text-accent" />
            </span>
            <span
              v-if="expandedRemotePath === entry.path"
              class="ml-[23px] mt-1 flex flex-col gap-1 text-[10px] text-fg-subtle"
            >
              <span>
                Created: {{ formatTimestamp(entry.created_at) }} · Modified: {{ formatTimestamp(entry.modified_at) }}
              </span>
              <span>
                Owner: {{ entry.owner ?? "Unknown" }} · Group: {{ entry.group ?? "Unknown" }} · Permissions:
                {{ entry.permissions ?? "Unknown" }}
              </span>
            </span>
          </button>
        </div>
        <div class="flex h-11 shrink-0 items-center gap-2 border-t border-line bg-surface-2 px-3">
          <span class="min-w-0 flex-1 truncate text-xs text-fg-muted">
            {{ selectedRemoteFile?.name ?? "Select a file to download" }}
          </span>
          <button
            v-if="selectedRemoteIsDocument"
            class="btn h-7 shrink-0 text-xs"
            :disabled="previewLoading"
            title="Read the selected Word document"
            @click="selectedRemoteFile && previewDocument(selectedRemoteFile)"
          >
            <BookOpen :size="13" /> Read
          </button>
          <button
            class="btn btn-primary h-7 shrink-0 text-xs"
            :disabled="!selectedRemoteFile || !!transferring"
            title="Download the selected file to the current local folder"
            @click="downloadSelectedFile"
          >
            <Download :size="13" /> Download
          </button>
        </div>
      </section>

      <section
        class="flex min-h-0 min-w-0 flex-col transition-colors"
        :class="dragOver ? 'bg-accent-soft/50' : 'bg-surface'"
        @dragover="allowLocalDrop"
        @dragleave="dragOver = false"
        @drop="localDirectory && dropFile($event, localDirectory)"
      >
        <div class="flex h-10 shrink-0 items-center gap-2 border-b border-line bg-surface-2 px-3">
          <button
            class="icon-btn"
            :disabled="!localDirectory || isAtLocalRoot || localLoading"
            title="Go to parent folder"
            aria-label="Go to parent folder"
            @click="goUpLocal"
          >
            <ArrowUp :size="15" />
          </button>
          <div class="min-w-0 flex-1 truncate font-mono text-xs" :title="localDirectory?.path">
            {{ localDirectory?.path ?? "Choose a local folder" }}
          </div>
          <button
            v-if="localDirectory"
            class="icon-btn"
            :disabled="localLoading"
            title="Refresh local folder"
            @click="loadLocal(localDirectory.path)"
          >
            <RefreshCw :size="14" :class="localLoading ? 'animate-spin' : ''" />
          </button>
          <button
            class="icon-btn"
            title="Choose local folder"
            aria-label="Choose local folder"
            @click="chooseLocalFolder"
          >
            <HardDrive :size="15" />
          </button>
        </div>

        <div class="min-h-0 flex-1 overflow-y-auto p-1">
          <div
            v-if="localLoading && !localDirectory"
            class="flex h-full items-center justify-center gap-2 text-xs text-fg-muted"
          >
            <LoaderCircle :size="15" class="animate-spin" /> Loading local folder…
          </div>
          <div v-else-if="localError" class="m-3 rounded-md bg-danger-soft p-3 text-xs text-danger" role="alert">
            <p>{{ localError }}</p>
            <button v-if="localDirectory" class="btn mt-2 h-7 text-xs" @click="loadLocal(localDirectory.path)">
              Retry
            </button>
            <button v-else class="btn mt-2 h-7 text-xs" @click="chooseLocalFolder">Choose another folder</button>
          </div>
          <div
            v-else-if="!localDirectory"
            class="flex h-full flex-col items-center justify-center gap-2 px-6 text-center text-xs text-fg-muted"
          >
            <HardDrive :size="24" class="text-fg-subtle" />
            <p>Choose a local folder, then drop server files here or onto a folder.</p>
            <button class="btn btn-primary h-7 text-xs" @click="chooseLocalFolder">Choose folder</button>
          </div>
          <div
            v-else-if="!localDirectory.entries.length"
            class="flex h-full items-center justify-center text-xs text-fg-muted"
          >
            Drop files here to download them into this folder.
          </div>
          <button
            v-for="entry in localDirectory?.entries"
            :key="entry.path"
            class="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left text-xs"
            :class="entry.is_dir ? 'hover:bg-hover' : 'text-fg-muted'"
            :title="entry.is_dir ? 'Double-click to open folder or drop a server file here' : entry.name"
            @dblclick="entry.is_dir && loadLocal(entry.path)"
            @dragover="allowLocalDrop"
            @dragleave.stop="dragOver = false"
            @drop="entry.is_dir && dropFile($event, entry)"
          >
            <Folder v-if="entry.is_dir" :size="15" class="shrink-0 text-accent" />
            <File v-else :size="15" class="shrink-0 text-fg-subtle" />
            <span class="min-w-0 flex-1 truncate">{{ entry.name }}</span>
            <span v-if="!entry.is_dir" class="shrink-0 text-[10px] text-fg-subtle">{{ formatSize(entry.size) }}</span>
          </button>
        </div>
      </section>
    </div>

    <Modal v-if="previewFile" :title="previewFile.name" width="900px" @close="closeDocumentPreview">
      <p class="mb-3 text-xs text-fg-muted">
        Word document text preview. Complex formatting may differ from Microsoft Word.
      </p>
      <div v-if="previewLoading" class="flex items-center gap-2 py-8 text-sm text-fg-muted">
        <LoaderCircle :size="16" class="animate-spin" /> Reading document…
      </div>
      <div v-else-if="previewError" class="rounded-md bg-danger-soft p-3 text-sm text-danger" role="alert">
        {{ previewError }}
      </div>
      <pre
        v-else
        class="max-h-[65vh] overflow-auto whitespace-pre-wrap break-words rounded-md bg-surface-2 p-4 font-sans text-sm leading-6 text-fg"
        >{{ previewContent }}</pre>
    </Modal>

    <DialogHost />
    <Toasts />
  </main>
</template>
