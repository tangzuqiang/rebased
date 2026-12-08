<script setup lang="ts">
import { computed, ref } from "vue";
import { sameRepo } from "../path";
import type { BranchInfo, RecentProject, RepoInfo } from "../types";
import BranchFilterList, { type BranchMenuAction } from "./BranchFilterList.vue";
import Icons from "./Icons.vue";
import PopupMenu from "./PopupMenu.vue";

const props = defineProps<{
  repo: RepoInfo;
  branches: BranchInfo[];
  busy: boolean;
  dirty: boolean;
  merging?: boolean;
  recent?: RecentProject[];
  filesOpen?: boolean;
  terminalOpen?: boolean;
  busyText?: string;
  recentBranches?: string[];
}>();

const emit = defineEmits<{
  open: [];
  openPath: [path: string];
  removeRecent: [path: string];
  fetch: [];
  pull: [];
  commit: [];
  push: [];
  merge: [];
  rollback: [];
  conflicts: [];
  settings: [];
  files: [];
  terminal: [];
  search: [];
  goToLine: [];
  goToLastEdit: [];
  remotes: [];
  patch: [];
  worktrees: [];
  newBranch: [];
  branchAction: [payload: { action: BranchMenuAction; branch: BranchInfo }];
}>();

const repoOpen = ref(false);
const branchOpen = ref(false);
const repoAnchor = ref<HTMLElement | null>(null);
const branchAnchor = ref<HTMLElement | null>(null);

const branchFilter = ref<InstanceType<typeof BranchFilterList> | null>(null);
const otherRecent = computed(
  () => props.recent?.filter((item) => !sameRepo(item.path, props.repo.path)) ?? [],
);

function toggleRepo() {
  branchOpen.value = false;
  repoOpen.value = !repoOpen.value;
}

function toggleBranch() {
  repoOpen.value = false;
  branchOpen.value = !branchOpen.value;
  if (!branchOpen.value) {
    branchFilter.value?.reset();
  }
}

function run(action: "commit" | "push" | "merge" | "fetch" | "pull" | "new-branch" | "rollback") {
  branchOpen.value = false;
  if (action === "commit") emit("commit");
  else if (action === "push") emit("push");
  else if (action === "merge") emit("merge");
  else if (action === "fetch") emit("fetch");
  else if (action === "new-branch") emit("newBranch");
  else if (action === "rollback") emit("rollback");
  else emit("pull");
}
</script>

<template>
  <header class="toolbar">
    <div class="left">
      <button
        type="button"
        class="icon-btn"
        :class="{ active: filesOpen }"
        title="项目"
        @click="emit('files')"
      >
        <Icons name="folder" />
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ active: terminalOpen }"
        title="终端 (Alt+F12)"
        @click="emit('terminal')"
      >
        <Icons name="terminal" />
      </button>
      <button ref="repoAnchor" type="button" class="combo" @click="toggleRepo">
        <span>{{ repo.name }}</span>
        <Icons name="chevron" :size="12" />
      </button>
      <PopupMenu :open="repoOpen" :anchor="repoAnchor" @close="repoOpen = false">
        <button type="button" @click="repoOpen = false; emit('open')">打开仓库…</button>
        <button type="button" @click="repoOpen = false; emit('settings')">设置…</button>
        <div class="item dim" :title="repo.path">{{ repo.path }}</div>
        <template v-if="otherRecent.length">
          <div class="divider" />
          <div class="item dim">最近项目</div>
          <div v-for="item in otherRecent" :key="item.path" class="recent-row">
            <button
              type="button"
              class="recent-name"
              :title="`${item.name}\n${item.path}`"
              @click="repoOpen = false; emit('openPath', item.path)"
            >
              {{ item.name }}
            </button>
            <button
              type="button"
              class="recent-remove"
              title="从最近项目中移除"
              @click.stop="emit('removeRecent', item.path)"
            >
              <Icons name="trash" :size="13" />
            </button>
          </div>
        </template>
      </PopupMenu>

      <span class="sep" />
      <span v-if="repo.isGit && dirty" class="dirty" title="工作区有未提交变更">*</span>

      <button
        v-if="repo.isGit"
        ref="branchAnchor"
        type="button"
        class="combo"
        :class="{ busy }"
        @click="toggleBranch"
      >
        <span v-if="busy" class="btn-spinner" />
        <Icons v-else name="branch" :size="12" />
        <span>{{ busy ? (busyText || "Git 操作中…") : repo.branch }}</span>
        <Icons name="chevron" :size="12" />
      </button>
      <PopupMenu :open="branchOpen" :anchor="branchAnchor" @close="branchOpen = false">
        <div class="item dim">Git 操作</div>
        <button type="button" :disabled="busy || !dirty" @click="run('rollback')">回滚…</button>
        <button type="button" :disabled="busy" @click="run('new-branch')">新建分支…</button>
        <button v-if="merging" type="button" @click="branchOpen = false; emit('conflicts')">解决冲突…</button>
        <div class="divider" />
        <button type="button" @click="branchOpen = false; emit('remotes')">管理远程仓库…</button>
        <button type="button" :disabled="busy" @click="branchOpen = false; emit('patch')">应用补丁…</button>
        <button type="button" @click="branchOpen = false; emit('worktrees')">管理工作树…</button>
        <div class="divider" />
        <BranchFilterList
          ref="branchFilter"
          :branches="branches"
          :selected="repo.branch"
          :recent="recentBranches"
          @action="branchOpen = false; emit('branchAction', $event)"
        />
      </PopupMenu>

      <div v-if="repo.isGit" class="git-actions">
        <button type="button" class="action" :disabled="busy" title="提交" @click="run('commit')">
          <Icons name="check" :size="13" />
          <span>提交</span>
        </button>
        <button type="button" class="action" :disabled="busy" title="推送" @click="run('push')">
          <Icons name="push" :size="13" />
          <span>推送</span>
        </button>
        <button type="button" class="action" :disabled="busy" title="拉取" @click="run('pull')">
          <span v-if="busy && busyText?.includes('拉取')" class="btn-spinner" />
          <Icons v-else name="pull" :size="13" />
          <span>拉取</span>
        </button>
        <button type="button" class="action" :disabled="busy" title="获取" @click="run('fetch')">
          <span v-if="busy && busyText?.includes('获取')" class="btn-spinner" />
          <Icons v-else name="fetch" :size="13" />
          <span>获取</span>
        </button>
        <button type="button" class="action" :disabled="busy" title="合并" @click="run('merge')">
          <Icons name="branch" :size="13" />
          <span>合并</span>
        </button>
      </div>

      <button
        v-if="repo.isGit && merging"
        type="button"
        class="conflict-btn"
        title="当前合并存在未解决冲突"
        @click="emit('conflicts')"
      >
        冲突…
      </button>

      <span v-if="repo.isGit && (repo.ahead || repo.behind)" class="sync muted">
        <template v-if="repo.ahead">↑{{ repo.ahead }}</template>
        <template v-if="repo.behind"> ↓{{ repo.behind }}</template>
      </span>
    </div>

    <div class="right">
      <button class="icon-btn text-btn" title="跳到行 (Ctrl+G)" @click="emit('goToLine')">
        行
      </button>
      <button class="icon-btn text-btn" title="跳到上次编辑位置 (Ctrl+Shift+Backspace)" @click="emit('goToLastEdit')">
        改
      </button>
      <button class="icon-btn" title="搜索" @click="emit('search')">
        <Icons name="search" />
      </button>
      <button class="icon-btn" title="设置" @click="emit('settings')">
        <Icons name="gear" />
      </button>
    </div>
  </header>
</template>

<style scoped>
.toolbar {
  height: 36px;
  padding: 0 10px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  border-bottom: 1px solid var(--border);
  background: var(--bg);
  overflow: visible;
}

.left,
.right {
  display: flex;
  align-items: center;
  gap: 6px;
}

.text-btn {
  font-size: 12px;
  font-weight: 600;
}

.combo {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 24px;
  padding: 0 6px;
  border-radius: 4px;
  color: var(--text);
}

.combo:hover {
  background: var(--bg-hover);
}

.combo.busy {
  color: var(--link);
  cursor: wait;
}

.sep {
  width: 1px;
  height: 16px;
  background: var(--border-soft);
  margin: 0 2px;
}

.dirty {
  color: var(--renamed);
  font-weight: 700;
}

.conflict-btn {
  height: 22px;
  padding: 0 8px;
  border-radius: 4px;
  color: #ffd6d6;
  background: #5a2a2a;
}

.sync {
  font-size: 11px;
}

.current {
  color: var(--link);
}

.git-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  margin-left: 4px;
}

.action {
  height: 24px;
  padding: 0 7px;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  border-radius: 4px;
  color: var(--text);
  white-space: nowrap;
}

.action:hover:not(:disabled) {
  background: var(--bg-hover);
}

.action:disabled {
  opacity: 0.45;
  cursor: default;
}

.recent-row {
  display: flex;
  align-items: center;
}

.recent-row:hover {
  background: var(--bg-selected);
}

.popup-menu .recent-row .recent-name {
  flex: 1;
  width: auto;
  min-width: 0;
  background: transparent;
}

.popup-menu .recent-row .recent-remove {
  flex: none;
  width: 28px;
  min-height: 28px;
  padding: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text-dim);
  background: transparent;
}

.popup-menu .recent-row .recent-remove:hover {
  color: var(--danger);
  background: transparent;
}
</style>
