<script setup lang="ts">
import { onMounted, ref, shallowRef } from "vue";
import { FileCode2, RefreshCw } from "lucide-vue-next";
import ScriptDialog from "./ScriptDialog.vue";
import RunOnServersDialog from "./RunOnServersDialog.vue";
import { scriptsApi, type Script } from "@/modules/scripts/api";
import { errorMessage } from "@/lib/ipc";

const scripts = ref<Script[]>([]);
const loading = ref(false);
const error = ref<string | null>(null);
const open = shallowRef<Script | null>(null);
const bulk = shallowRef<Script | null>(null);

function openBulk(s: Script) {
  open.value = null;
  bulk.value = s;
}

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

onMounted(load);
</script>

<template>
  <div class="flex h-full flex-col">
    <header class="flex h-10 shrink-0 items-center justify-between pr-1.5 pl-3">
      <h2 class="text-[11px] font-semibold tracking-wider text-fg-muted uppercase">Scripts</h2>
      <button class="icon-btn" title="Reload" aria-label="Reload scripts" @click="load">
        <RefreshCw :size="14" :class="loading ? 'animate-spin' : ''" />
      </button>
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

      <p v-else-if="!scripts.length" class="px-3 pt-6 text-center text-xs text-fg-muted">No scripts available.</p>

      <template v-else>
        <button
          v-for="s in scripts"
          :key="s.id"
          class="flex w-full items-start gap-2 rounded-md px-2 py-1.5 text-left hover:bg-hover"
          :title="s.description"
          @click="open = s"
        >
          <FileCode2 :size="15" class="mt-0.5 shrink-0 text-fg-subtle" />
          <span class="min-w-0 flex-1 leading-tight">
            <span class="block truncate text-[13px]">{{ s.name }}</span>
            <span class="line-clamp-2 text-[11px] text-fg-subtle">{{ s.description }}</span>
          </span>
        </button>
      </template>
    </div>

    <ScriptDialog v-if="open" :script="open" @close="open = null" @bulk="openBulk(open)" />
    <RunOnServersDialog v-if="bulk" :script="bulk" @close="bulk = null" />
  </div>
</template>
