<script setup lang="ts">
import { computed, onMounted, onUnmounted, reactive, ref } from "vue";
import {
  deleteCommands, listenCommandManager, listCommands, reorderCommands, saveCommand, saveCommands, startCommands, stopCommands,
} from "../../system-tools/api";
import type { CommandInput, CommandManagerEvent, CommandView } from "../../system-tools/types";
import { notify } from "../../notify";

const commands = ref<CommandView[]>([]);
const selected = ref(new Set<string>());
const focusedId = ref("");
const editingId = ref<string>();
const logs = reactive<Record<string, string[]>>({});
const allLogs = ref<Array<{ commandId: string; text: string }>>([]);
const form = reactive({ name: "", command: "", cwd: "", killBeforeStart: true });
const bulk = ref<{ ids: string[]; text: string; cwd: string; killBeforeStart: boolean }>();
const page = ref(1);
const pageSize = 10;
let unlisten: (() => void) | undefined;
const selectedIds = computed(() => [...selected.value]);
const totalPages = computed(() => Math.max(1, Math.ceil(commands.value.length / pageSize)));
const pagedCommands = computed(() => commands.value.slice((page.value - 1) * pageSize, page.value * pageSize));
const allSelected = computed(() =>
  pagedCommands.value.length > 0 && pagedCommands.value.every((item) => selected.value.has(item.id)));
const focusedCommand = computed(() => commands.value.find((item) => item.id === focusedId.value));
const logTabs = computed(() => commands.value.filter((item) =>
  item.running || (logs[item.id]?.length ?? 0) > 0 || item.id === focusedId.value));
const visibleLogs = computed(() =>
  focusedId.value
    ? (logs[focusedId.value] || [])
    : allLogs.value.map((entry) => entry.text));

function message(error: unknown) { return error instanceof Error ? error.message : String(error); }
async function load() {
  try {
    commands.value = await listCommands();
    if (page.value > totalPages.value) page.value = totalPages.value;
  }
  catch (error) { notify(message(error), "error", 7000); }
}
function resetForm() {
  editingId.value = undefined;
  Object.assign(form, { name: "", command: "", cwd: "", killBeforeStart: true });
}
function edit(item: CommandView) {
  editingId.value = item.id;
  Object.assign(form, { name: item.name, command: item.command, cwd: item.cwd, killBeforeStart: item.killBeforeStart });
}
function parseBulkLines(text: string): CommandInput[] {
  return text.split(/\r?\n/).map((line) => line.trim()).filter(Boolean).map((line) => {
    const separator = line.indexOf("::");
    const command = (separator >= 0 ? line.slice(separator + 2) : line).trim();
    const explicitName = separator >= 0 ? line.slice(0, separator).trim() : "";
    return {
      name: explicitName || (command.length > 40 ? `${command.slice(0, 40)}…` : command),
      command,
      cwd: bulk.value?.cwd.trim() || "",
      killBeforeStart: bulk.value?.killBeforeStart ?? true,
    };
  });
}
function openBulkAdd() {
  bulk.value = { ids: [], text: "", cwd: "", killBeforeStart: true };
}
function openBulkEdit() {
  const chosen = commands.value.filter((item) => selected.value.has(item.id));
  if (chosen.length < 2) return;
  const oneLine = (value: string) => value.replace(/\r?\n/g, " ").trim();
  bulk.value = {
    ids: chosen.map((item) => item.id),
    text: chosen.map((item) => `${oneLine(item.name)} :: ${oneLine(item.command)}`).join("\n"),
    cwd: chosen.every((item) => item.cwd === chosen[0].cwd) ? chosen[0].cwd : "",
    killBeforeStart: chosen.every((item) => item.killBeforeStart === chosen[0].killBeforeStart)
      ? chosen[0].killBeforeStart
      : true,
  };
}
async function submitBulk() {
  if (!bulk.value) return;
  const inputs = parseBulkLines(bulk.value.text);
  if (!inputs.length || inputs.some((item) => !item.command)) {
    notify("每行必须包含有效命令", "error");
    return;
  }
  try {
    await saveCommands(bulk.value.ids, inputs);
    notify(bulk.value.ids.length ? "批量编辑已保存" : `已新增 ${inputs.length} 条命令`);
    bulk.value = undefined;
    selected.value = new Set();
    await load();
  } catch (error) {
    notify(message(error), "error", 7000);
  }
}
async function submit() {
  try {
    await saveCommand(editingId.value, { ...form });
    notify(editingId.value ? "命令已更新" : "命令已新增");
    resetForm();
    await load();
  } catch (error) { notify(message(error), "error", 7000); }
}
function toggleAll() {
  const next = new Set(selected.value);
  for (const item of pagedCommands.value) {
    if (allSelected.value) next.delete(item.id);
    else next.add(item.id);
  }
  selected.value = next;
}
async function remove() {
  if (!selectedIds.value.length || !window.confirm(`删除选中的 ${selectedIds.value.length} 条命令？`)) return;
  try { await deleteCommands(selectedIds.value); selected.value = new Set(); await load(); }
  catch (error) { notify(message(error), "error", 7000); }
}
async function action(kind: "start" | "restart" | "stop") {
  if (!selectedIds.value.length) return;
  const labels = { start: "启动", restart: "重启", stop: "停止" };
  if (!window.confirm(`确认${labels[kind]}选中的 ${selectedIds.value.length} 条命令？`)) return;
  try {
    if (kind === "stop") await stopCommands(selectedIds.value);
    else await startCommands(selectedIds.value, kind === "restart");
    await load();
  } catch (error) {
    notify(message(error), "error", 8000);
    await load();
  }
}
async function move(index: number, offset: number) {
  const target = index + offset;
  if (target < 0 || target >= commands.value.length) return;
  const reordered = commands.value.slice();
  const [item] = reordered.splice(index, 1);
  reordered.splice(target, 0, item);
  try {
    await reorderCommands(reordered.map((value) => value.id));
    commands.value = reordered;
  } catch (error) { notify(message(error), "error", 7000); }
}
function onEvent(event: CommandManagerEvent) {
  const lines = logs[event.commandId] ||= [];
  const prefix = new Date(event.timestamp).toLocaleTimeString("zh-CN", { hour12: false });
  const text = event.type === "exit" ? `进程退出，代码 ${event.exitCode ?? "-"}` : event.data;
  const line = `[${prefix}] [${event.type}] ${text}`;
  lines.push(line);
  const name = commands.value.find((item) => item.id === event.commandId)?.name || event.commandId;
  allLogs.value.push({ commandId: event.commandId, text: `[${name}] ${line}` });
  const command = commands.value.find((item) => item.id === event.commandId);
  if (command) {
    if (event.type === "start") { command.running = true; command.pid = event.pid; command.runId = event.runId; }
    if (event.type === "exit") { command.running = false; command.pid = null; }
  }
}
function statusText(item: CommandView) {
  if (item.running) return `运行中 (${item.pid ?? "-"})`;
  if (item.lastExitCode !== null) return `已退出 (${item.lastExitCode})`;
  if (item.lastExitedAt !== null) return "已停止";
  return "未运行";
}
function clearLogs() {
  if (focusedId.value) {
    logs[focusedId.value] = [];
    allLogs.value = allLogs.value.filter((entry) => entry.commandId !== focusedId.value);
  } else {
    for (const id of Object.keys(logs)) logs[id] = [];
    allLogs.value = [];
  }
}
onMounted(async () => { await load(); unlisten = await listenCommandManager(onEvent); });
onUnmounted(() => unlisten?.());
</script>

<template>
  <div class="tool-view commands">
    <div class="tool-toolbar">
      <button class="primary-btn" :disabled="!selected.size" @click="action('start')">并行启动</button>
      <button class="secondary-btn" :disabled="!selected.size" @click="action('restart')">并行重启</button>
      <button class="secondary-btn" :disabled="!selected.size" @click="action('stop')">并行停止</button>
      <button class="secondary-btn" @click="openBulkAdd">批量新增</button>
      <button class="secondary-btn" :disabled="selected.size < 2" @click="openBulkEdit">批量编辑</button>
      <button class="secondary-btn danger" :disabled="!selected.size" @click="remove">删除</button>
      <button class="secondary-btn" @click="load">刷新</button>
    </div>
    <form class="command-form" @submit.prevent="submit">
      <input v-model="form.name" class="tool-input name" placeholder="名称" />
      <input v-model="form.command" class="tool-input command" required placeholder="command" />
      <input v-model="form.cwd" class="tool-input cwd" placeholder="cwd（可选）" />
      <label><input v-model="form.killBeforeStart" type="checkbox" /> 启动前结束旧进程</label>
      <button class="primary-btn" type="submit">{{ editingId ? "保存" : "新增" }}</button>
      <button v-if="editingId" class="secondary-btn" type="button" @click="resetForm">取消</button>
    </form>
    <div v-if="bulk" class="bulk-editor">
      <div class="bulk-heading">
        <strong>{{ bulk.ids.length ? `批量编辑 ${bulk.ids.length} 条命令` : "批量新增命令" }}</strong>
        <span>每行一条，格式：名称 :: 命令；不写名称时将自动截取命令作为名称</span>
      </div>
      <textarea v-model="bulk.text" autofocus placeholder="启动权限中心 :: cd /d E:\work\authority && mvn spring-boot:run&#10;启动前端 :: cd /d E:\work\front && npm run dev" />
      <div class="bulk-options">
        <input v-model="bulk.cwd" class="tool-input" placeholder="统一 cwd（可选）" />
        <label><input v-model="bulk.killBeforeStart" type="checkbox" /> 启动前结束旧进程</label>
        <span>{{ parseBulkLines(bulk.text).length }} 行</span>
        <button class="primary-btn" @click="submitBulk">保存</button>
        <button class="secondary-btn" @click="bulk = undefined">取消</button>
      </div>
    </div>
    <div class="command-content">
      <div class="command-list">
        <div class="tool-table-wrap">
          <table class="tool-table">
            <thead>
              <tr>
                <th class="check"><input type="checkbox" :checked="allSelected" @change="toggleAll" /></th>
                <th>名称</th>
                <th>命令行</th>
                <th>cwd</th>
                <th>状态</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr
                v-for="item in pagedCommands"
                :key="item.id"
                :class="{ focused: focusedId === item.id }"
                title="双击查看此命令的全部日志"
                @dblclick="focusedId = item.id"
              >
                <td class="check" @click.stop><input type="checkbox" :checked="selected.has(item.id)" @change="selected.has(item.id) ? selected.delete(item.id) : selected.add(item.id)" /></td>
                <td>{{ item.name || "-" }}</td>
                <td class="command-cell" :title="item.command">{{ item.command }}</td>
                <td class="cwd-cell" :title="item.cwd">{{ item.cwd || "-" }}</td>
                <td :class="{ running: item.running }" @dblclick.stop="focusedId = item.id">{{ statusText(item) }}</td>
                <td class="row-actions" @click.stop>
                  <button @click="edit(item)">编辑</button>
                  <button :disabled="commands.indexOf(item) === 0" @click="move(commands.indexOf(item), -1)">上移</button>
                  <button :disabled="commands.indexOf(item) === commands.length - 1" @click="move(commands.indexOf(item), 1)">下移</button>
                </td>
              </tr>
              <tr v-if="!commands.length"><td colspan="6" class="empty-hint">尚未配置命令</td></tr>
            </tbody>
          </table>
        </div>
        <div class="pagination">
          <span>共 {{ commands.length }} 条，每页 {{ pageSize }} 条</span>
          <button class="secondary-btn" :disabled="page <= 1" @click="page -= 1">上一页</button>
          <span>第 {{ page }} / {{ totalPages }} 页</span>
          <button class="secondary-btn" :disabled="page >= totalPages" @click="page += 1">下一页</button>
        </div>
      </div>
      <aside class="logs">
        <header class="log-header">
          <div class="log-tabs">
            <button class="log-tab" :class="{ active: !focusedId }" @click="focusedId = ''">
              全部日志
            </button>
            <button
              v-for="item in logTabs"
              :key="item.id"
              class="log-tab"
              :class="{ active: focusedId === item.id }"
              :title="item.command"
              @click="focusedId = item.id"
            >
              <span class="status-dot" :class="{ running: item.running }" />
              {{ item.name || item.command }}
            </button>
          </div>
          <span class="log-count">{{ focusedCommand ? focusedCommand.name : "全部" }}（{{ visibleLogs.length }}）</span>
          <button class="clear-log" :disabled="!visibleLogs.length" @click="clearLogs">清除</button>
        </header>
        <pre>{{ visibleLogs.join("\n") || "暂无日志；双击运行状态可查看单条命令日志" }}</pre>
      </aside>
    </div>
  </div>
</template>

<style scoped>
.command-form { display: flex; gap: 8px; align-items: center; padding: 10px 16px; border-bottom: 1px solid var(--border); }
.command-form .name { width: 140px; }.command-form .command { flex: 1; }.command-form .cwd { width: 220px; }.command-form label { white-space: nowrap; }
.bulk-editor { padding: 10px 16px; border-bottom: 1px solid var(--border); background: var(--bg-deep); }
.bulk-heading { display: flex; align-items: baseline; gap: 12px; margin-bottom: 8px; }
.bulk-heading span { color: var(--text-muted); }
.bulk-editor textarea { width: 100%; min-height: 112px; resize: vertical; padding: 8px; color: var(--text); background: var(--bg-input); border: 1px solid var(--border-soft); border-radius: 4px; font: 12px/1.5 Consolas, monospace; outline: none; }
.bulk-editor textarea:focus { border-color: var(--accent); }
.bulk-options { display: flex; align-items: center; gap: 10px; margin-top: 8px; }
.bulk-options .tool-input { flex: 1; }
.bulk-options span { margin-left: auto; color: var(--text-muted); }
.command-content { flex: 1; min-height: 0; width: 100%; display: flex; flex-direction: column; }
.command-list { flex: 0 1 430px; min-height: 180px; width: 100%; display: flex; flex-direction: column; border-bottom: 1px solid var(--border-soft); }
.command-list .tool-table-wrap { flex: 1; min-height: 0; width: 100%; }
.command-list .tool-table { table-layout: auto; }
.command-list .tool-table td { overflow: visible; text-overflow: clip; }
.command-list .tool-table th:nth-child(2) { min-width: 150px; }
.command-list .tool-table th:nth-child(3) { min-width: 360px; }
.command-list .tool-table th:nth-child(4) { min-width: 220px; }
.command-list .tool-table th:nth-child(5) { width: 170px; }
.command-list .tool-table th:nth-child(6) { width: 190px; }
.command-cell,
.cwd-cell { font-family: Consolas, monospace; white-space: nowrap; }
.pagination { min-height: 38px; padding: 6px 12px; display: flex; align-items: center; justify-content: flex-end; gap: 10px; color: var(--text-muted); background: var(--bg-deep); border-top: 1px solid var(--border); }
.pagination span:first-child { margin-right: auto; }
.running { color: var(--ok); }.focused td { background: color-mix(in srgb, var(--bg-selected) 35%, transparent); }
.row-actions { white-space: nowrap; }.row-actions button { margin-right: 9px; color: var(--link); }
.logs { flex: 1; min-width: 0; min-height: 160px; width: 100%; display: flex; flex-direction: column; background: var(--bg-deep); }
.log-header { height: 46px; padding: 0 10px; display: flex; align-items: stretch; gap: 8px; flex: none; overflow: hidden; border-bottom: 1px solid var(--border); color: var(--text-muted); }
.log-tabs { min-width: 0; display: flex; align-items: stretch; flex: 1; overflow-x: auto; overflow-y: hidden; scrollbar-gutter: stable; }
.log-tabs::-webkit-scrollbar { height: 6px; }
.log-tab { min-width: 92px; max-width: 220px; padding: 0 12px; display: inline-flex; align-items: center; justify-content: center; gap: 6px; flex: none; overflow: hidden; color: var(--text-muted); border-right: 1px solid var(--border); text-overflow: ellipsis; white-space: nowrap; }
.log-tab:hover { color: var(--text); background: var(--bg-hover); }
.log-tab.active { color: var(--text); background: var(--bg-tab-active); font-weight: 600; box-shadow: inset 0 2px 0 var(--accent); }
.status-dot { width: 7px; height: 7px; flex: none; border-radius: 50%; background: var(--text-dim); }
.status-dot.running { background: var(--ok); }
.log-count { display: flex; align-items: center; flex: none; white-space: nowrap; }
.log-header .clear-log { margin: 8px 0; padding: 2px 8px; flex: none; color: var(--danger); border: 1px solid var(--border-soft); border-radius: 4px; }
.logs pre { flex: 1; min-height: 0; margin: 0; padding: 10px; overflow: auto; scrollbar-gutter: stable; white-space: pre-wrap; word-break: break-all; font: 11px/1.5 Consolas, monospace; color: var(--text-editor); }
</style>
