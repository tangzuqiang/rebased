<script setup lang="ts">
import { ref } from "vue";
import Icons from "../Icons.vue";
import CommandManagerView from "./CommandManagerView.vue";
import HostsView from "./HostsView.vue";
import PortsProcessesView from "./PortsProcessesView.vue";

defineEmits<{ close: [] }>();
type Tab = "system" | "hosts" | "commands";
const tab = ref<Tab>("system");
const tabs: Array<{ id: Tab; label: string }> = [
  { id: "system", label: "端口 / 进程" },
  { id: "hosts", label: "Hosts" },
  { id: "commands", label: "命令管理" },
];
</script>

<template>
  <section class="system-tools-center">
    <nav class="system-tools-tabs">
      <button v-for="item in tabs" :key="item.id" :class="{ active: tab === item.id }" @click="tab = item.id">{{ item.label }}</button>
      <span class="tabs-spacer" />
      <button class="icon-btn close-tools" title="关闭系统工具" @click="$emit('close')">
        <Icons name="close" :size="15" />
      </button>
    </nav>
    <PortsProcessesView v-if="tab === 'system'" />
    <HostsView v-else-if="tab === 'hosts'" />
    <CommandManagerView v-else />
  </section>
</template>

<style>
.system-tools-center { position: fixed; inset: 32px 0 0; z-index: 85; display: flex; flex-direction: column; min-width: 760px; background: var(--bg); }
.system-tools-tabs { height: 40px; padding: 0 16px; display: flex; gap: 4px; background: var(--bg-deep); border-bottom: 1px solid var(--border); }
.system-tools-tabs button { position: relative; min-width: 88px; padding: 0 15px; color: var(--text-muted); }
.system-tools-tabs button:hover { color: var(--text); background: var(--bg-hover); }
.system-tools-tabs button.active { color: var(--text); font-weight: 600; }
.system-tools-tabs button.active::after { content: ""; position: absolute; left: 10px; right: 10px; bottom: 0; height: 2px; background: var(--accent); }
.system-tools-tabs .tabs-spacer { flex: 1; }
.system-tools-tabs .close-tools { min-width: 40px; width: 40px; height: 32px; margin: 4px 0; padding: 0; }
.tool-view { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.tool-toolbar { min-height: 48px; padding: 10px 16px; display: flex; align-items: center; gap: 8px; border-bottom: 1px solid var(--border); }
.tool-input { height: 28px; min-width: 160px; padding: 0 8px; color: var(--text); background: var(--bg-input); border: 1px solid var(--border-soft); border-radius: 4px; outline: none; }
.tool-input:focus { border-color: var(--accent); }
.tool-input.search { width: min(420px, 42vw); margin-right: auto; }
.tool-table-wrap { flex: 1; min-height: 0; overflow: auto; }
.tool-table { width: 100%; border-collapse: collapse; table-layout: fixed; }
.tool-table th { position: sticky; z-index: 2; top: 0; height: 34px; padding: 0 10px; text-align: left; color: var(--text-muted); background: var(--bg-elevated); border-bottom: 1px solid var(--border-soft); font-weight: 500; }
.tool-table td { height: 36px; padding: 6px 10px; border-bottom: 1px solid var(--border); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tool-table tbody tr:hover td { background: var(--bg-hover); }
.tool-table .check { width: 42px; text-align: center; }
.secondary-btn.danger { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 55%, var(--border)); }
</style>
