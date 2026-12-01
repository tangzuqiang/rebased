<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { getMemory, killProcesses, listPorts, listProcesses } from "../../system-tools/api";
import type { PortEntry, ProcessEntry, SystemMemoryInfo } from "../../system-tools/types";
import { notify } from "../../notify";

const ports = ref<PortEntry[]>([]);
const processes = ref<ProcessEntry[]>([]);
const memory = ref<SystemMemoryInfo>();
const selected = ref(new Set<number>());
const search = ref("");
const loading = ref(false);

function matches(values: unknown[], word: string) {
  return !word || values.some((value) => String(value ?? "").toLowerCase().includes(word));
}

const filteredPorts = computed(() => {
  const word = search.value.trim().toLowerCase();
  return ports.value.filter((item) => matches([
    item.protocol,
    item.localAddress,
    item.localPort,
    item.remoteAddress,
    item.remotePort,
    item.state,
    item.pid,
    item.processName,
    item.processPath,
    item.commandLine,
  ], word));
});

const filteredProcesses = computed(() => {
  const word = search.value.trim().toLowerCase();
  return processes.value
    .filter((item) => matches([
      item.pid,
      item.parentPid,
      item.name,
      item.path,
      item.commandLine,
    ], word))
    .sort((a, b) => b.rssBytes - a.rssBytes);
});

const visiblePids = computed(() => new Set([
  ...filteredPorts.value.map((item) => item.pid),
  ...filteredProcesses.value.map((item) => item.pid),
].filter((pid) => pid > 0)));

const allSelected = computed(() =>
  visiblePids.value.size > 0 && [...visiblePids.value].every((pid) => selected.value.has(pid)));

const bytes = (value: number) =>
  value < 1024 ** 2 ? `${(value / 1024).toFixed(0)} KB` : `${(value / 1024 ** 2).toFixed(1)} MB`;

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

async function load() {
  loading.value = true;
  try {
    const [portEntries, processResult, systemMemory] = await Promise.all([
      listPorts(),
      listProcesses(),
      getMemory(),
    ]);
    ports.value = portEntries;
    processes.value = processResult.entries;
    memory.value = systemMemory;
    selected.value = new Set();
    if (processResult.warning) notify(processResult.warning, "error", 6000);
  } catch (error) {
    notify(errorMessage(error), "error", 6000);
  } finally {
    loading.value = false;
  }
}

function toggle(pid: number) {
  if (pid <= 0) return;
  if (selected.value.has(pid)) selected.value.delete(pid);
  else selected.value.add(pid);
}

function toggleAll() {
  selected.value = allSelected.value ? new Set() : new Set(visiblePids.value);
}

async function killSelected() {
  const pids = [...selected.value];
  if (!pids.length || !window.confirm(`确定强制结束选中的 ${pids.length} 个进程？`)) return;
  try {
    const results = await killProcesses(pids, true);
    const failed = results.filter((item) => !item.success);
    if (failed.length) {
      notify(
        failed.map((item) => `PID ${item.pid}: ${item.message || "失败"}`).join("；"),
        "error",
        7000,
      );
    } else {
      notify(`已结束 ${results.length} 个进程`);
    }
    await load();
  } catch (error) {
    notify(errorMessage(error), "error", 6000);
  }
}

onMounted(load);
</script>

<template>
  <div class="tool-view ports-processes">
    <div class="tool-toolbar">
      <input
        v-model="search"
        class="tool-input search"
        placeholder="同时搜索端口、地址、PID、进程名或命令行"
      />
      <span v-if="memory" class="memory">
        内存 {{ bytes(memory.usedBytes) }} / {{ bytes(memory.totalBytes) }}，可用 {{ bytes(memory.availableBytes) }}
      </span>
      <button class="secondary-btn" :disabled="loading" @click="load">
        {{ loading ? "加载中…" : "刷新" }}
      </button>
      <button class="secondary-btn danger" :disabled="!selected.size" @click="killSelected">
        强制结束 ({{ selected.size }})
      </button>
    </div>

    <div class="select-bar">
      <label>
        <input type="checkbox" :checked="allSelected" @change="toggleAll" />
        选择当前搜索结果
      </label>
      <span>端口 {{ filteredPorts.length }} 条</span>
      <span>进程 {{ filteredProcesses.length }} 条</span>
    </div>

    <div class="combined-content">
      <section class="result-section ports-section">
        <header>端口</header>
        <div class="tool-table-wrap">
          <table class="tool-table">
            <thead>
              <tr>
                <th class="check" />
                <th>协议</th>
                <th>本地地址</th>
                <th>端口</th>
                <th>状态</th>
                <th>PID</th>
                <th>进程名</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="item in filteredPorts"
                :key="`${item.protocol}-${item.localAddress}-${item.localPort}-${item.pid}`"
              >
                <td class="check">
                  <input
                    type="checkbox"
                    :disabled="item.pid <= 0"
                    :checked="selected.has(item.pid)"
                    @change="toggle(item.pid)"
                  />
                </td>
                <td>{{ item.protocol }}</td>
                <td>{{ item.localAddress }}</td>
                <td>{{ item.localPort }}</td>
                <td>{{ item.state || "-" }}</td>
                <td>{{ item.pid || "-" }}</td>
                <td :title="item.processPath || item.commandLine || ''">{{ item.processName || "-" }}</td>
              </tr>
              <tr v-if="!filteredPorts.length">
                <td colspan="7" class="empty-hint">没有匹配的端口</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <section class="result-section processes-section">
        <header>进程</header>
        <div class="tool-table-wrap">
          <table class="tool-table">
            <thead>
              <tr>
                <th class="check" />
                <th>PID</th>
                <th>父 PID</th>
                <th>名称</th>
                <th>CPU</th>
                <th>内存 (RSS)</th>
                <th>命令行</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="item in filteredProcesses" :key="item.pid">
                <td class="check">
                  <input
                    type="checkbox"
                    :checked="selected.has(item.pid)"
                    @change="toggle(item.pid)"
                  />
                </td>
                <td>{{ item.pid }}</td>
                <td>{{ item.parentPid ?? "-" }}</td>
                <td :title="item.path || ''">{{ item.name }}</td>
                <td>{{ item.cpuPercent.toFixed(1) }}%</td>
                <td>{{ bytes(item.rssBytes) }}</td>
                <td class="command-line" :title="item.commandLine || ''">{{ item.commandLine || "-" }}</td>
              </tr>
              <tr v-if="!filteredProcesses.length">
                <td colspan="7" class="empty-hint">没有匹配的进程</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.memory {
  margin-right: auto;
  color: var(--text-muted);
  white-space: nowrap;
}

.select-bar {
  min-height: 34px;
  padding: 7px 16px;
  display: flex;
  align-items: center;
  gap: 18px;
  color: var(--text-muted);
  border-bottom: 1px solid var(--border);
}

.select-bar label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--text);
}

.combined-content {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-rows: minmax(180px, 1fr) minmax(220px, 1fr);
}

.result-section {
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.result-section + .result-section {
  border-top: 1px solid var(--border-soft);
}

.result-section > header {
  height: 30px;
  padding: 7px 16px;
  flex: none;
  color: var(--text-muted);
  background: var(--bg-deep);
  font-weight: 600;
}

.result-section .tool-table-wrap {
  flex: 1;
}

.command-line {
  max-width: 460px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: Consolas, monospace;
}
</style>
