<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import {
  activateHostProfile, createHostProfile, deleteHost, deleteHostProfile, listHostProfiles,
  listHosts, renameHostProfile, saveHost,
} from "../../system-tools/api";
import type { HostEntry, HostMutation, HostProfile } from "../../system-tools/types";
import { notify } from "../../notify";

const profiles = ref<HostProfile[]>([]);
const profileId = ref("");
const entries = ref<HostEntry[]>([]);
const path = ref("");
const editingId = ref<string>();
const form = reactive({ address: "", hostnames: "", comment: "", enabled: true });

function message(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}
async function loadProfiles(preferred?: string) {
  profiles.value = await listHostProfiles();
  profileId.value = preferred || profiles.value.find((item) => item.id === profileId.value)?.id || profiles.value[0]?.id || "";
  await loadEntries();
}
async function loadEntries() {
  if (!profileId.value) return;
  try {
    const result = await listHosts(profileId.value);
    entries.value = result.entries;
    path.value = result.path;
  } catch (error) {
    notify(message(error), "error", 7000);
  }
}
function resetForm() {
  editingId.value = undefined;
  Object.assign(form, { address: "", hostnames: "", comment: "", enabled: true });
}
function edit(item: HostEntry) {
  editingId.value = item.id;
  Object.assign(form, { address: item.address, hostnames: item.hostnames.join(" "), comment: item.comment, enabled: item.enabled });
}
async function submit() {
  const input: HostMutation = {
    address: form.address.trim(),
    hostnames: form.hostnames.trim().split(/\s+/).filter(Boolean),
    comment: form.comment.trim(),
    enabled: form.enabled,
  };
  try {
    await saveHost(profileId.value, editingId.value, input);
    notify(editingId.value ? "条目已更新" : "条目已新增");
    resetForm();
    await loadEntries();
  } catch (error) {
    notify(message(error), "error", 7000);
  }
}
async function removeEntry(item: HostEntry) {
  if (!window.confirm(`删除 hosts 条目 ${item.address}？`)) return;
  try {
    await deleteHost(profileId.value, item.id);
    await loadEntries();
  } catch (error) { notify(message(error), "error", 7000); }
}
async function createProfile() {
  const name = window.prompt("新配置名称");
  if (!name) return;
  try {
    const created = await createHostProfile(name);
    await loadProfiles(created.id);
  } catch (error) { notify(message(error), "error", 7000); }
}
async function renameProfile() {
  const current = profiles.value.find((item) => item.id === profileId.value);
  const name = window.prompt("配置名称", current?.name);
  if (!name || !current) return;
  try { await renameHostProfile(current.id, name); await loadProfiles(current.id); }
  catch (error) { notify(message(error), "error", 7000); }
}
async function removeProfile() {
  const current = profiles.value.find((item) => item.id === profileId.value);
  if (!current || !window.confirm(`删除配置“${current.name}”？`)) return;
  try { await deleteHostProfile(current.id); profileId.value = ""; await loadProfiles(); }
  catch (error) { notify(message(error), "error", 7000); }
}
async function activate() {
  const current = profiles.value.find((item) => item.id === profileId.value);
  if (!current || !window.confirm(`确认将“${current.name}”写入系统 hosts 文件？`)) return;
  try {
    await activateHostProfile(current.id);
    notify("hosts 配置已激活");
    await loadProfiles(current.id);
  } catch (error) {
    notify(message(error), "error", 9000);
  }
}
onMounted(() => loadProfiles().catch((error) => notify(message(error), "error", 7000)));
</script>

<template>
  <div class="tool-view hosts">
    <div class="tool-toolbar">
      <select v-model="profileId" class="tool-input" @change="loadEntries">
        <option v-for="profile in profiles" :key="profile.id" :value="profile.id">{{ profile.isActive ? "● " : "" }}{{ profile.name }}</option>
      </select>
      <button class="secondary-btn" @click="createProfile">新建配置</button>
      <button class="secondary-btn" :disabled="!profileId" @click="renameProfile">重命名</button>
      <button class="secondary-btn danger" :disabled="!profileId" @click="removeProfile">删除配置</button>
      <button class="primary-btn" :disabled="!profileId" @click="activate">激活配置</button>
      <span class="path" :title="path">{{ path }}</span>
    </div>
    <form class="host-form" @submit.prevent="submit">
      <input v-model="form.address" class="tool-input" required placeholder="地址，如 127.0.0.1" />
      <input v-model="form.hostnames" class="tool-input names" required placeholder="主机名（空格分隔）" />
      <input v-model="form.comment" class="tool-input comment" placeholder="注释" />
      <label><input v-model="form.enabled" type="checkbox" /> 启用</label>
      <button class="primary-btn" type="submit">{{ editingId ? "保存" : "新增" }}</button>
      <button v-if="editingId" class="secondary-btn" type="button" @click="resetForm">取消</button>
    </form>
    <div class="tool-table-wrap">
      <table class="tool-table">
        <thead><tr><th>地址</th><th>主机名</th><th>注释</th><th>启用</th><th>操作</th></tr></thead>
        <tbody>
          <tr v-for="item in entries" :key="item.id">
            <td>{{ item.address }}</td><td>{{ item.hostnames.join(" ") }}</td><td>{{ item.comment || "-" }}</td>
            <td>{{ item.enabled ? "是" : "否" }}</td>
            <td class="actions"><button @click="edit(item)">编辑</button><button class="danger-text" @click="removeEntry(item)">删除</button></td>
          </tr>
          <tr v-if="!entries.length"><td colspan="5" class="empty-hint">当前配置没有条目</td></tr>
        </tbody>
      </table>
    </div>
  </div>
</template>

<style scoped>
.path { margin-left: auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; color: var(--text-dim); }
.host-form { display: flex; align-items: center; gap: 8px; padding: 10px 16px; border-bottom: 1px solid var(--border); }
.host-form .names { flex: 1; }.host-form .comment { flex: 1; }.host-form label { white-space: nowrap; }
.actions { display: flex; gap: 12px; }.actions button { color: var(--link); }.actions .danger-text { color: var(--danger); }
</style>
