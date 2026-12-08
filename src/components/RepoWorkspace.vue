<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import {
  addRemote,
  addWorktree,
  applyPatch,
  checkoutBranch,
  commitChanges,
  discardWorktreeChanges,
  createBranchAt,
  deleteBranch,
  deleteTag,
  fetchRemote,
  getBranches,
  getCommitFiles,
  getCommitMessage,
  getLog,
  getRecentBranches,
  getMergeState,
  getRepo,
  getStatus,
  listWorktree,
  mergeAbort,
  mergeBranch,
  mergeContinue,
  openRepo,
  pushTag,
  syncPull,
  syncPush,
  remoteDetails,
  removeRemote,
  removeWorktree,
  renameBranch,
  resolveConflicts,
  setRemoteUrl,
  setUpstream,
  unwatchRepo,
  updateBranch,
  watchRepo,
  writeResolved,
} from "../api";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { buildGraph } from "../graph";
import { notify } from "../notify";
import { sameRepo } from "../path";
import BranchFilterList, { type BranchMenuAction } from "./BranchFilterList.vue";
import type {
  BranchInfo,
  GitCommit,
  GitFile,
  MergeState,
  RecentProject,
  RemoteDetail,
  RepoInfo,
  SyncOutcome,
} from "../types";
import CommitDialog from "./CommitDialog.vue";
import ConflictsDialog from "./ConflictsDialog.vue";
import ErrorDialog from "./ErrorDialog.vue";
import FilesPanel from "./FilesPanel.vue";
import IdeWorkspace from "./IdeWorkspace.vue";
import LogPanel from "./LogPanel.vue";
import MergeDialog from "./MergeDialog.vue";
import MergeEditorPage from "./MergeEditorPage.vue";
import PushDialog from "./PushDialog.vue";
import RevDiffDialog from "./RevDiffDialog.vue";
import RollbackDialog from "./RollbackDialog.vue";
import Modal from "./Modal.vue";
import StatusBar from "./StatusBar.vue";
import TerminalPanel from "./TerminalPanel.vue";
import Toolbar from "./Toolbar.vue";

const props = defineProps<{
  path: string;
  active: boolean;
  recent: RecentProject[];
}>();

interface LastEditLocation {
  path: string;
  line: number;
  column: number;
  offset: number;
}

const emit = defineEmits<{
  open: [];
  openPath: [path: string];
  removeRecent: [path: string];
  settings: [];
  failed: [path: string];
  meta: [payload: { path: string; name: string; branch: string; dirty: boolean; merging: boolean }];
}>();

const repo = ref<RepoInfo | null>(null);
const branches = ref<BranchInfo[]>([]);
const recentBranches = ref<string[]>([]);
const changes = ref<GitFile[]>([]);
const unversioned = ref<GitFile[]>([]);
const commits = ref<GitCommit[]>([]);
const commitFiles = ref<GitFile[]>([]);
const commitMessage = ref("");
const selectedHash = ref("");
const busy = ref(false);
const statusText = ref("就绪");
const errorText = ref("");
const showFiles = ref(false);
const showTerminal = ref(false);
const terminalReady = ref(false);
const termStartCwd = ref("");
const termSpawnSeq = ref(0);
const showCommit = ref(false);
const showRollback = ref(false);
const showPush = ref(false);
const showMerge = ref(false);
const mergeInitialTheirs = ref("");
const mergeFromPull = ref(false);
const showConflicts = ref(false);
const mergeEditPath = ref("");
const conflictState = ref<MergeState | null>(null);
const loaded = ref(false);
const logRefs = ref<string[]>([]);
const startAmend = ref(false);
const pushBranch = ref("");
const branchDialog = ref<"" | "new" | "rename" | "diff" | "pick-compare">("");
const actionBranch = ref<BranchInfo | null>(null);
const branchCompare = ref<{ from: string; to: string } | null>(null);
const commitDiff = ref<{ commit: GitCommit; path: string } | null>(null);
const EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

const detailCommit = ref<GitCommit | null>(null);

function openCommitDiff(path = "", hash = detailCommit.value?.hash ?? selectedHash.value) {
  const commit =
    commits.value.find((item) => item.hash === hash) ?? (detailCommit.value?.hash === hash ? detailCommit.value : null);
  if (commit) commitDiff.value = { commit, path };
}
const actionName = ref("");
const checkoutNewBranch = ref(true);
const branchError = ref("");
const logLoading = ref(false);
const actionError = ref("");
const actionErrorTitle = ref("操作失败");
const ideWorkspace = ref<InstanceType<typeof IdeWorkspace> | null>(null);
const lastEditLocation = ref<LastEditLocation | null>(null);
const showRemoteDialog = ref(false);
const remoteList = ref<RemoteDetail[]>([]);
const remoteFormName = ref("");
const remoteFormUrl = ref("");
const remoteEditing = ref("");
const showWorktreeDialog = ref(false);
const worktreeList = ref<string[]>([]);
const worktreePath = ref("");
const worktreeBranch = ref("");
const worktreeCreateNew = ref(false);

const graph = computed(() => buildGraph(commits.value));
const repoPath = computed(() => repo.value?.path ?? props.path);
const selectedCommit = computed(() => commits.value.find((item) => item.hash === selectedHash.value) ?? null);
const fsDirty = ref(false);
const watchingPath = ref("");
const isGit = computed(() => Boolean(repo.value?.isGit));
const isDirty = computed(() => isGit.value && (fsDirty.value || changes.value.length + unversioned.value.length > 0));

function emitMeta() {
  if (!repo.value) return;
  emit("meta", {
    path: repo.value.path,
    name: repo.value.name,
    branch: repo.value.branch,
    dirty: isDirty.value,
    merging: Boolean(conflictState.value?.inProgress),
  });
}

function markFsDirty() {
  if (fsDirty.value) return;
  fsDirty.value = true;
  emitMeta();
}

let watchTimer = 0;
let pendingWatch: "worktree" | "git" | "" = "";

function scheduleGitRefresh(kind: "worktree" | "git") {
  if (kind === "git") pendingWatch = "git";
  else if (!pendingWatch) pendingWatch = "worktree";
  window.clearTimeout(watchTimer);
  watchTimer = window.setTimeout(() => {
    void applyGitRefresh();
  }, 400);
}

async function applyGitRefresh() {
  const kind = pendingWatch;
  pendingWatch = "";
  if (!kind || !repo.value || !repo.value.isGit) return;
  if (busy.value) {
    pendingWatch = kind;
    return;
  }
  if (kind === "worktree") {
    await refreshStatus();
    return;
  }
  await refreshAll();
}

function onWindowResume() {
  if (document.visibilityState === "hidden") return;
  if (!loaded.value || busy.value) return;
  scheduleGitRefresh("git");
}

async function withBusy<T>(
  label: string,
  task: () => Promise<T>,
  options?: { errorPopup?: boolean; errorTitle?: string },
): Promise<T | undefined> {
  busy.value = true;
  statusText.value = label;
  errorText.value = "";
  await nextTick();
  await new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
  try {
    const result = await task();
    statusText.value = "就绪";
    return result;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    errorText.value = message;
    statusText.value = "失败";
    if (options?.errorPopup) {
      actionErrorTitle.value = options.errorTitle || "操作失败";
      actionError.value = message;
    } else {
      notify(message, "error");
    }
    return undefined;
  } finally {
    busy.value = false;
  }
}

async function refreshCore() {
  if (!repo.value) return;
  if (!repo.value.isGit) {
    changes.value = [];
    unversioned.value = [];
    recentBranches.value = [];
    branches.value = [];
    commits.value = [];
    commitFiles.value = [];
    commitMessage.value = "";
    selectedHash.value = "";
    conflictState.value = null;
    emitMeta();
    return;
  }
  const current = repoPath.value;
  const errors: string[] = [];
  const [statusResult, recentResult, repoResult] = await Promise.allSettled([
    getStatus(current),
    getRecentBranches(current, 4),
    getRepo(current),
  ]);

  if (statusResult.status === "fulfilled") {
    changes.value = statusResult.value.changes;
    unversioned.value = statusResult.value.unversioned;
    fsDirty.value = false;
  } else {
    errors.push(String(statusResult.reason));
  }

  if (recentResult.status === "fulfilled") {
    recentBranches.value = recentResult.value.slice(0, 4);
  }

  if (repoResult.status === "fulfilled" && current === repoPath.value) {
    repo.value = repoResult.value;
  }

  await syncMergeState(false);
  emitMeta();
  if (errors.length) {
    throw new Error(errors.join("；"));
  }
}

async function refreshLog() {
  if (!repo.value?.isGit) {
    commits.value = [];
    commitFiles.value = [];
    commitMessage.value = "";
    selectedHash.value = "";
    logLoading.value = false;
    return;
  }
  const current = repoPath.value;
  logLoading.value = true;
  try {
    const logResult = await getLog(current, 200, logRefs.value);
    if (current !== repoPath.value) return;
    commits.value = logResult;
    if (!selectedHash.value && logResult[0]) {
      selectedHash.value = logResult[0].hash;
    }
    if (selectedHash.value) {
      await loadCommitDetails(selectedHash.value);
    } else {
      commitFiles.value = [];
      commitMessage.value = "";
    }
  } catch (error) {
    if (!commits.value.length) {
      errorText.value = error instanceof Error ? error.message : String(error);
    }
  } finally {
    if (current === repoPath.value) {
      logLoading.value = false;
    }
  }
}

async function refreshBranches() {
  if (!repo.value?.isGit) {
    branches.value = [];
    return;
  }
  const current = repoPath.value;
  const list = await getBranches(current).catch(() => null);
  if (list && current === repoPath.value) {
    branches.value = list;
  }
}

function refreshBackground() {
  void refreshLog();
  void refreshBranches();
}

async function refreshAll() {
  await refreshCore();
  refreshBackground();
}

async function syncMergeState(openIfNeeded: boolean) {
  const merge = await getMergeState(repoPath.value).catch(() => null);
  if (merge?.inProgress) {
    conflictState.value = merge;
    if (openIfNeeded) {
      mergePrompted = true;
      showConflicts.value = true;
    } else if (loaded.value && props.active) {
      revealMerge();
    }
    emitMeta();
    return;
  }
  conflictState.value = null;
  showConflicts.value = false;
  mergeEditPath.value = "";
  mergePrompted = false;
  emitMeta();
}

let bootstrapTask: Promise<void> | null = null;
let mergePrompted = false;

function revealMerge() {
  if (mergePrompted || !conflictState.value?.inProgress) return;
  mergePrompted = true;
  showConflicts.value = true;
}

function ensureLoaded(openConflicts = false) {
  if (loaded.value) {
    if (openConflicts) revealMerge();
    return;
  }
  if (bootstrapTask) {
    if (openConflicts) void bootstrapTask.then(() => revealMerge());
    return;
  }
  const pendingOpen = openRepo(props.path);
  bootstrapTask = runBootstrap(pendingOpen, openConflicts).finally(() => {
    bootstrapTask = null;
  });
}

async function runBootstrap(pendingOpen: ReturnType<typeof openRepo>, openConflicts: boolean) {
  const info = await withBusy("正在打开仓库…", async () => {
    const opened = await pendingOpen;
    repo.value = opened;
    if (!opened.isGit) {
      showFiles.value = true;
    }
    await refreshAll();
    loaded.value = true;
    watchingPath.value = opened.path;
    void watchRepo(opened.path).catch(() => undefined);
    emitMeta();
    return opened;
  });
  if (!info) {
    emit("failed", props.path);
    return;
  }
  if (openConflicts || props.active) revealMerge();
}

async function refreshStatus() {
  if (!repo.value?.isGit) return;
  const status = await getStatus(repoPath.value).catch(() => null);
  if (!status) return;
  changes.value = status.changes;
  unversioned.value = status.unversioned;
  fsDirty.value = false;
  emitMeta();
}

async function openCommit(amend = false) {
  startAmend.value = amend;
  await refreshStatus();
  showCommit.value = true;
}

async function openRollback() {
  await refreshStatus();
  if (!changes.value.length && !unversioned.value.length) {
    notify("工作区没有可回滚的变更", "error");
    return;
  }
  showRollback.value = true;
}

async function handleRefsChange(refs: string[]) {
  logRefs.value = refs;
  if (!repo.value) return;
  commits.value = await getLog(repoPath.value, 200, refs).catch(() => commits.value);
}

async function handleLogChanged(message?: string) {
  await withBusy(message || "正在刷新…", async () => {
    repo.value = await openRepo(repoPath.value);
    selectedHash.value = "";
    await refreshAll();
    return true;
  });
}

function openAmend() {
  void openCommit(true);
}

async function loadCommitDetails(hash: string) {
  const current = repoPath.value;
  const [files, message] = await Promise.all([
    getCommitFiles(current, hash).catch(() => [] as GitFile[]),
    getCommitMessage(current, hash).catch(() => ""),
  ]);
  if (current !== repoPath.value || selectedHash.value !== hash) return;
  commitFiles.value = files;
  commitMessage.value = message;
}

async function handleSelect(hash: string) {
  selectedHash.value = hash;
  await loadCommitDetails(hash);
}

watch(selectedCommit, (commit) => {
  if (commit) detailCommit.value = commit;
});

watch(selectedHash, (hash) => {
  if (!hash) detailCommit.value = null;
});

async function handleDiscard(paths: { path: string; untracked: boolean }[]) {
  const message = await withBusy(
    "正在回滚…",
    async () => {
      const result = await discardWorktreeChanges(repoPath.value, paths);
      await refreshStatus();
      return result;
    },
    { errorPopup: true, errorTitle: "回滚失败" },
  );
  if (message) {
    notify(message);
    showRollback.value = false;
  }
}

async function handleDeleteUntracked(paths: string[]) {
  const done = await withBusy(
    "正在删除未跟踪文件…",
    async () => {
      await discardWorktreeChanges(
        repoPath.value,
        paths.map((path) => ({ path, untracked: true })),
      );
      await refreshStatus();
      return true;
    },
    { errorPopup: true, errorTitle: "删除失败" },
  );
  if (done) notify(`已删除 ${paths.length} 个未跟踪文件`);
}

async function handleCommit(payload: {
  message: string;
  amend: boolean;
  paths: string[];
  push: boolean;
}) {
  const ok = await withBusy(
    payload.push ? "正在提交并推送…" : "正在提交…",
    async () => {
      await commitChanges(repoPath.value, payload.message, payload.amend, payload.paths);
      const outcome = payload.push ? await syncPush(repoPath.value, "", repo.value!.branch) : null;
      repo.value = await openRepo(repoPath.value);
      await refreshAll();
      showCommit.value = false;
      return outcome ?? true;
    },
    { errorPopup: true, errorTitle: payload.push ? "提交并推送失败" : "提交失败" },
  );
  if (!ok) return;
  if (ok === true) {
    notify("提交成功");
    return;
  }
  await finishSync(ok, `已提交并推送到 ${repo.value?.branch || "远程"}`);
}

/** 自动合并后的收尾：无冲突只轻提示，有冲突直接打开冲突处理。 */
async function finishSync(outcome: SyncOutcome, okMessage: string) {
  if (outcome.status === "conflicts") {
    await syncMergeState(true);
    notify(`自动合并 ${outcome.upstream} 有 ${outcome.conflicts.length} 个冲突，请处理`);
    return;
  }
  notify(outcome.status === "merged" ? `${okMessage}（已自动合并 ${outcome.upstream}）` : okMessage);
}

async function handleCheckout(name: string) {
  const ok = await withBusy(
    `正在切换到 ${name}…`,
    async () => {
      await checkoutBranch(repoPath.value, name);
      repo.value = await openRepo(repoPath.value);
      selectedHash.value = "";
      await refreshAll();
      return true;
    },
    { errorPopup: true, errorTitle: "签出失败" },
  );
  if (ok) notify(`已切换到 ${repo.value?.branch || name}`);
}

async function handleFetch() {
  const ok = await withBusy("正在获取…", async () => {
    await fetchRemote(repoPath.value);
    repo.value = await openRepo(repoPath.value);
    await refreshAll();
    return true;
  });
  if (ok) notify("获取完成");
}

async function handlePull() {
  const outcome = await withBusy("正在拉取…", async () => {
    const result = await syncPull(repoPath.value);
    repo.value = await openRepo(repoPath.value);
    await refreshAll();
    return result;
  });
  if (outcome) await finishSync(outcome, "拉取完成");
}

function openMergeDialog() {
  mergeInitialTheirs.value = "";
  mergeFromPull.value = false;
  showMerge.value = true;
}

function closeMergeDialog() {
  showMerge.value = false;
  mergeInitialTheirs.value = "";
  mergeFromPull.value = false;
  statusText.value = "就绪";
}

function openNewBranchFromCurrent() {
  const name = repo.value?.branch || branches.value.find((item) => item.current)?.name || "";
  if (!name) return;
  actionBranch.value = branches.value.find((item) => item.name === name) ?? {
    name,
    current: true,
    remote: false,
    kind: "local",
  };
  actionName.value = "";
  checkoutNewBranch.value = true;
  branchDialog.value = "new";
}

function suggestedTrack(branch: BranchInfo) {
  if (branch.upstream) return branch.upstream;
  if (branch.remote) return branch.name;
  const short = branch.name;
  return branches.value.find((item) => item.remote && (item.name === `origin/${short}` || item.name.endsWith(`/${short}`)))?.name
    ?? `origin/${short}`;
}

function localNameFromRemote(name: string) {
  return name.includes("/") ? name.slice(name.lastIndexOf("/") + 1) : name;
}

function openBranchCompare(base: string, other: string) {
  const current = repo.value?.branch;
  if (current && (base === current || other === current)) {
    const target = base === current ? other : base;
    actionBranch.value = branches.value.find((item) => item.name === target) ?? { ...actionBranch.value!, name: target };
    branchDialog.value = "diff";
    return;
  }
  branchCompare.value = { from: base, to: other };
  branchDialog.value = "";
}

async function handleBranchAction(payload: { action: BranchMenuAction; branch: BranchInfo }) {
  actionBranch.value = payload.branch;
  branchError.value = "";
  if (payload.action === "checkout") {
    await handleCheckout(payload.branch.name);
    return;
  }
  if (payload.action === "new-branch") {
    actionName.value = "";
    checkoutNewBranch.value = true;
    branchDialog.value = "new";
    return;
  }
  if (payload.action === "rename") {
    actionName.value = payload.branch.name;
    branchDialog.value = "rename";
    return;
  }
  if (payload.action === "diff") {
    branchDialog.value = "diff";
    return;
  }
  if (payload.action === "compare-current") {
    branchDialog.value = "diff";
    return;
  }
  if (payload.action === "compare-branch") {
    branchDialog.value = "pick-compare";
    return;
  }
  if (payload.action === "push") {
    pushBranch.value = payload.branch.remote ? localNameFromRemote(payload.branch.name) : payload.branch.name;
    showPush.value = true;
    return;
  }
  if (payload.action === "update") {
    const isCurrent =
      payload.branch.current || payload.branch.name === repo.value?.branch;
    if (isCurrent) {
      await handlePull();
      return;
    }
    const message = await withBusy(`正在更新 ${payload.branch.name}…`, async () => {
      const result = await updateBranch(repoPath.value, payload.branch.name);
      repo.value = await openRepo(repoPath.value);
      await refreshAll();
      return result || "已更新";
    });
    if (message) {
      statusText.value = message;
      notify(message);
    }
    return;
  }
  if (payload.action === "track") {
    const message = await withBusy("正在设置跟踪分支…", async () => {
      let result = "";
      if (payload.branch.remote) {
        const local = localNameFromRemote(payload.branch.name);
        try {
          await createBranchAt(repoPath.value, local, payload.branch.name, true);
        } catch {
          await checkoutBranch(repoPath.value, local);
        }
        result = await setUpstream(repoPath.value, local, payload.branch.name);
      } else {
        result = await setUpstream(repoPath.value, payload.branch.name, suggestedTrack(payload.branch));
      }
      repo.value = await openRepo(repoPath.value);
      selectedHash.value = "";
      await refreshAll();
      return result;
    });
    if (message) {
      statusText.value = message;
      notify(message);
    }
  }
  if (payload.action === "delete") {
    const message = await withBusy(`正在删除分支 ${payload.branch.name}…`, async () => {
      const result = await deleteBranch(repoPath.value, payload.branch.name, false).catch(() =>
        deleteBranch(repoPath.value, payload.branch.name, true),
      );
      repo.value = await openRepo(repoPath.value);
      selectedHash.value = "";
      await refreshAll();
      return result;
    }, { errorPopup: true, errorTitle: "删除分支失败" });
    if (message) notify(message);
    return;
  }
  if (payload.action === "delete-tag") {
    const message = await withBusy(`正在删除标签 ${payload.branch.name}…`, async () => {
      const result = await deleteTag(repoPath.value, payload.branch.name);
      repo.value = await openRepo(repoPath.value);
      selectedHash.value = "";
      await refreshAll();
      return result;
    }, { errorPopup: true, errorTitle: "删除标签失败" });
    if (message) notify(message);
    return;
  }
  if (payload.action === "push-tag") {
    const message = await withBusy(`正在推送标签 ${payload.branch.name}…`, async () => {
      const result = await pushTag(repoPath.value, "origin", payload.branch.name);
      return result;
    }, { errorPopup: true, errorTitle: "推送标签失败" });
    if (message) notify(message);
  }
}

async function confirmNewBranch() {
  const source = actionBranch.value?.name;
  const name = actionName.value.trim();
  if (!source || !name) return;
  const ok = await withBusy("正在创建分支…", async () => {
    await createBranchAt(repoPath.value, name, source, checkoutNewBranch.value);
    branchDialog.value = "";
    repo.value = await openRepo(repoPath.value);
    selectedHash.value = "";
    await refreshAll();
    return true;
  });
  if (ok) notify(`已创建分支 ${name}`);
}

async function confirmRenameBranch() {
  const old = actionBranch.value?.name;
  const name = actionName.value.trim();
  if (!old || !name) return;
  const ok = await withBusy("正在重命名分支…", async () => {
    await renameBranch(repoPath.value, old, name);
    branchDialog.value = "";
    repo.value = await openRepo(repoPath.value);
    selectedHash.value = "";
    await refreshAll();
    return true;
  });
  if (ok) notify(`已重命名为 ${name}`);
}

async function handlePush(payload?: { remote: string; branch: string }) {
  const remote = payload?.remote || "";
  const branch = payload?.branch || repo.value?.branch || "";
  const outcome = await withBusy(
    "正在推送…",
    async () => {
      const result = payload
        ? await syncPush(repoPath.value, payload.remote, payload.branch)
        : await syncPush(repoPath.value, "", repo.value!.branch);
      repo.value = await openRepo(repoPath.value);
      await refreshAll();
      showPush.value = false;
      return result;
    },
    { errorPopup: true, errorTitle: "推送失败" },
  );
  if (outcome) await finishSync(outcome, remote && branch ? `已推送到 ${remote}/${branch}` : "推送成功");
}

async function handleMerge(theirs: string) {
  const outcome = await withBusy(`正在合并 ${theirs}…`, async () => {
    const result = await mergeBranch(repoPath.value, theirs);
    repo.value = await openRepo(repoPath.value);
    selectedHash.value = "";
    await refreshAll();
    closeMergeDialog();
    if (result.status === "conflicts") {
      conflictState.value = result.state;
      mergePrompted = true;
      showConflicts.value = true;
      emitMeta();
    }
    return result;
  }, { errorPopup: true, errorTitle: "合并失败" });
  if (outcome?.status === "conflicts") {
    showConflicts.value = true;
  } else if (outcome) {
    notify(`已合并 ${theirs}`);
  }
}

async function handleAcceptConflict(payload: { path?: string; paths?: string[]; side: "ours" | "theirs" }) {
  const paths = payload.paths ?? (payload.path ? [payload.path] : []);
  if (!paths.length) return;
  await withBusy(payload.side === "ours" ? "正在接受本地版本…" : "正在接受传入版本…", async () => {
    try {
      conflictState.value = await resolveConflicts(repoPath.value, paths, payload.side);
    } finally {
      await refreshAll();
    }
  });
}

async function handleSaveResolved(payload: { path: string; content: string }) {
  if (!payload.path) return;
  await withBusy("正在保存冲突解决结果…", async () => {
    try {
      conflictState.value = await writeResolved(repoPath.value, payload.path, payload.content);
      mergeEditPath.value = "";
    } finally {
      await refreshAll();
    }
  });
}

async function handleContinueMerge() {
  const ok = await withBusy("正在完成合并…", async () => {
    await mergeContinue(repoPath.value);
    showConflicts.value = false;
    conflictState.value = null;
    mergeEditPath.value = "";
    repo.value = await openRepo(repoPath.value);
    selectedHash.value = "";
    await refreshAll();
    return true;
  }, { errorPopup: true, errorTitle: "完成合并失败" });
  if (ok) notify("合并已完成");
}

async function handleAbortMerge() {
  const ok = await withBusy("正在取消合并…", async () => {
    await mergeAbort(repoPath.value);
    showConflicts.value = false;
    conflictState.value = null;
    mergeEditPath.value = "";
    repo.value = await openRepo(repoPath.value);
    selectedHash.value = "";
    await refreshAll();
    return true;
  });
  if (ok) notify("已取消合并");
}

function openConflicts() {
  if (conflictState.value?.inProgress) {
    showConflicts.value = true;
  }
}

function toggleIde() {
  if (!repo.value?.isGit) {
    showFiles.value = true;
    return;
  }
  showFiles.value = !showFiles.value;
}

async function focusWorkspaceSearch() {
  showFiles.value = true;
  await nextTick();
  ideWorkspace.value?.showSearch();
}

async function openGoToLine() {
  showFiles.value = true;
  await nextTick();
  ideWorkspace.value?.showGoToLine();
}

async function goToLastEdit() {
  showFiles.value = true;
  await nextTick();
  ideWorkspace.value?.goToLastEdit();
}

function recordLastEdit(location: LastEditLocation) {
  lastEditLocation.value = location;
}

async function openRemoteDialog() {
  try {
    remoteList.value = await remoteDetails(repoPath.value);
  } catch {
    remoteList.value = [];
  }
  remoteFormName.value = "";
  remoteFormUrl.value = "";
  remoteEditing.value = "";
  showRemoteDialog.value = true;
}

async function confirmAddRemote() {
  const name = remoteFormName.value.trim();
  const url = remoteFormUrl.value.trim();
  if (!name || !url) return;
  const message = await withBusy("正在添加远程…", async () => {
    const result = await addRemote(repoPath.value, name, url);
    remoteList.value = await remoteDetails(repoPath.value);
    remoteFormName.value = "";
    remoteFormUrl.value = "";
    return result;
  }, { errorPopup: true, errorTitle: "添加远程失败" });
  if (message) notify(message);
}

async function confirmRemoveRemote(name: string) {
  const message = await withBusy(`正在移除远程 ${name}…`, async () => {
    const result = await removeRemote(repoPath.value, name);
    remoteList.value = await remoteDetails(repoPath.value);
    await refreshAll();
    return result;
  }, { errorPopup: true, errorTitle: "移除远程失败" });
  if (message) notify(message);
}

async function startEditRemote(name: string) {
  remoteEditing.value = name;
  const detail = remoteList.value.find((r) => r.name === name);
  remoteFormUrl.value = detail?.url ?? "";
}

async function confirmEditRemoteUrl() {
  const name = remoteEditing.value;
  const url = remoteFormUrl.value.trim();
  if (!name || !url) return;
  const message = await withBusy("正在更新远程 URL…", async () => {
    const result = await setRemoteUrl(repoPath.value, name, url);
    remoteList.value = await remoteDetails(repoPath.value);
    remoteEditing.value = "";
    return result;
  }, { errorPopup: true, errorTitle: "更新远程 URL 失败" });
  if (message) notify(message);
}

async function handleApplyPatch() {
  const selected = await openFileDialog({
    title: "选择补丁文件",
    filters: [{ name: "补丁文件", extensions: ["patch", "diff"] }],
  });
  if (!selected) return;
  const message = await withBusy("正在应用补丁…", async () => {
    const result = await applyPatch(repoPath.value, selected);
    await refreshAll();
    return result;
  }, { errorPopup: true, errorTitle: "应用补丁失败" });
  if (message) notify(message);
}

async function openWorktreeDialog() {
  try {
    worktreeList.value = await listWorktree(repoPath.value);
  } catch {
    worktreeList.value = [];
  }
  worktreePath.value = "";
  worktreeBranch.value = "";
  worktreeCreateNew.value = false;
  showWorktreeDialog.value = true;
}

async function confirmAddWorktree() {
  const path = worktreePath.value.trim();
  const branch = worktreeBranch.value.trim();
  if (!path || !branch) return;
  const message = await withBusy("正在添加工作树…", async () => {
    const result = await addWorktree(repoPath.value, path, branch, worktreeCreateNew.value);
    worktreeList.value = await listWorktree(repoPath.value);
    worktreePath.value = "";
    worktreeBranch.value = "";
    return result;
  }, { errorPopup: true, errorTitle: "添加工作树失败" });
  if (message) notify(message);
}

async function confirmRemoveWorktree(path: string) {
  const message = await withBusy(`正在移除工作树…`, async () => {
    const result = await removeWorktree(repoPath.value, path);
    worktreeList.value = await listWorktree(repoPath.value);
    return result;
  }, { errorPopup: true, errorTitle: "移除工作树失败" });
  if (message) notify(message);
}

async function pickWorktreePath() {
  const selected = await openFileDialog({
    title: "选择工作树目录",
    directory: true,
    multiple: false,
  });
  if (selected && !Array.isArray(selected)) {
    worktreePath.value = selected;
  }
}

function toggleTerminal() {
  showTerminal.value = !showTerminal.value;
  if (showTerminal.value) {
    terminalReady.value = true;
  }
}

function openTerminalAt(cwd: string) {
  termStartCwd.value = cwd;
  if (!terminalReady.value) {
    terminalReady.value = true;
    showTerminal.value = true;
    return;
  }
  showTerminal.value = true;
  termSpawnSeq.value += 1;
}

function onGlobalKey(event: KeyboardEvent) {
  if (!props.active || !repo.value) return;
  const fromFormTextInput = isFormTextInput(event.target);
  if (
    !fromFormTextInput &&
    (event.ctrlKey || event.metaKey) &&
    event.shiftKey &&
    !event.altKey &&
    (event.key === "Backspace" || event.code === "Backspace")
  ) {
    event.preventDefault();
    event.stopPropagation();
    void goToLastEdit();
    return;
  }
  if (
    !fromFormTextInput &&
    (event.ctrlKey || event.metaKey) &&
    !event.altKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === "g"
  ) {
    event.preventDefault();
    event.stopPropagation();
    void openGoToLine();
    return;
  }
  if (event.altKey && !event.ctrlKey && (event.code === "F12" || event.key === "F12")) {
    event.preventDefault();
    event.stopPropagation();
    toggleTerminal();
  }
}

function isFormTextInput(target: EventTarget | null) {
  if (!(target instanceof Element)) return false;
  if (target.closest(".cm-editor")) return false;
  return Boolean(target.closest("input, textarea, select, [contenteditable]"));
}

watch(busy, (value) => {
  if (!value && pendingWatch) {
    scheduleGitRefresh(pendingWatch);
  }
});

watch(
  () => props.active,
  (active) => {
    if (!active) return;
    if (!loaded.value) {
      ensureLoaded(true);
      return;
    }
    revealMerge();
    scheduleGitRefresh("git");
  },
);

let stopWatch: UnlistenFn | undefined;

onMounted(() => {
  window.addEventListener("keydown", onGlobalKey, true);
  window.addEventListener("focus", onWindowResume);
  document.addEventListener("visibilitychange", onWindowResume);
  void listen<{ path: string; kind?: string }>("workdir-changed", (event) => {
    if (!sameRepo(event.payload.path, repoPath.value || props.path)) return;
    const kind = event.payload.kind === "git" ? "git" : "worktree";
    if (kind === "worktree") markFsDirty();
    if (busy.value) {
      pendingWatch = kind === "git" || pendingWatch === "git" ? "git" : "worktree";
      return;
    }
    scheduleGitRefresh(kind);
  }).then((unlisten) => {
    stopWatch = unlisten;
  });
  ensureLoaded(props.active);
});

onUnmounted(() => {
  window.removeEventListener("keydown", onGlobalKey, true);
  window.removeEventListener("focus", onWindowResume);
  document.removeEventListener("visibilitychange", onWindowResume);
  window.clearTimeout(watchTimer);
  stopWatch?.();
  void unwatchRepo(watchingPath.value || props.path);
});
</script>

<template>
  <div class="workspace-root">
    <template v-if="repo">
      <Toolbar
        :repo="repo"
        :branches="branches"
        :busy="busy"
        :dirty="isDirty"
        :merging="Boolean(conflictState?.inProgress)"
        :recent="recent"
        :files-open="showFiles"
        :terminal-open="showTerminal"
        :busy-text="statusText"
        :recent-branches="recentBranches"
        @files="toggleIde"
        @terminal="toggleTerminal"
        @open="emit('open')"
        @open-path="emit('openPath', $event)"
        @remove-recent="emit('removeRecent', $event)"
        @fetch="handleFetch"
        @pull="handlePull"
        @commit="openCommit()"
        @push="showPush = true"
        @merge="openMergeDialog"
        @rollback="openRollback()"
        @new-branch="openNewBranchFromCurrent"
        @conflicts="openConflicts"
        @settings="emit('settings')"
        @search="focusWorkspaceSearch"
        @go-to-line="openGoToLine"
        @go-to-last-edit="goToLastEdit"
        @remotes="openRemoteDialog"
        @patch="handleApplyPatch"
        @worktrees="openWorktreeDialog"
        @branch-action="handleBranchAction"
      />
      <div class="workspace-content" :class="{ combined: showFiles && repo.isGit }">
      <IdeWorkspace
        v-if="showFiles"
        ref="ideWorkspace"
        :repo-path="repoPath"
        :last-edit-location="lastEditLocation"
        @changed="() => { markFsDirty(); scheduleGitRefresh('worktree'); }"
        @last-edit="recordLastEdit"
        @open-terminal="openTerminalAt"
      />
      <main v-if="repo.isGit" class="workspace" :class="{ compact: showFiles }">
        <LogPanel
          :repo="repo"
          :commits="commits"
          :graph="graph"
          :selected-hash="selectedHash"
          :branches="branches"
          :dirty="isDirty"
          :busy="busy"
          :log-loading="logLoading"
          @select="handleSelect"
          @refs-change="handleRefsChange"
          @changed="handleLogChanged"
          @amend="openAmend"
          @checkout="handleCheckout"
          @show-changes="openCommitDiff('', $event)"
        />
        <FilesPanel
          v-if="!showFiles"
          :files="commitFiles"
          :message="commitMessage"
          :commit="detailCommit"
          @open="openCommitDiff($event)"
        />
      </main>
      </div>
      <TerminalPanel
        v-if="terminalReady"
        v-show="showTerminal"
        :repo-path="repoPath"
        :start-cwd="termStartCwd || repoPath"
        :spawn-seq="termSpawnSeq"
        :visible="showTerminal && active"
        @close="showTerminal = false"
      />
      <ErrorDialog
        v-if="actionError"
        :title="actionErrorTitle"
        :message="actionError"
        @close="actionError = ''"
      />
      <StatusBar :text="statusText" :error="errorText" />
      <div v-if="busy" class="git-busy-overlay">
        <div class="git-busy-card">
          <span class="btn-spinner" />
          <span>{{ statusText }}</span>
        </div>
      </div>
      <CommitDialog
        v-if="active && showCommit"
        :repo="repo"
        :changes="changes"
        :unversioned="unversioned"
        :busy="busy"
        :start-amend="startAmend"
        @close="showCommit = false; startAmend = false"
        @commit="handleCommit"
        @delete-untracked="handleDeleteUntracked"
      />
      <RollbackDialog
        v-if="active && showRollback && repo"
        :repo="repo"
        :changes="changes"
        :unversioned="unversioned"
        :busy="busy"
        @close="showRollback = false"
        @discard="handleDiscard"
      />
      <PushDialog
        v-if="active && showPush"
        :repo="repo"
        :busy="busy"
        :initial-branch="pushBranch || repo.branch"
        @close="showPush = false; pushBranch = ''"
        @push="handlePush"
      />
      <Modal v-if="branchDialog === 'new'" title="新建分支" @close="branchDialog = ''">
        <p>从 <strong>{{ actionBranch?.name }}</strong> 创建新分支</p>
        <label>分支名 <input v-model="actionName" /></label>
        <label><input v-model="checkoutNewBranch" type="checkbox" /> 创建后切换</label>
        <template #footer>
          <button type="button" class="secondary-btn" @click="branchDialog = ''">取消</button>
          <button type="button" class="primary-btn" :disabled="busy || !actionName.trim()" @click="confirmNewBranch">
            <span v-if="busy" class="btn-spinner" />
            创建
          </button>
        </template>
      </Modal>
      <Modal v-if="branchDialog === 'rename'" title="重命名分支" @close="branchDialog = ''">
        <p>将 <strong>{{ actionBranch?.name }}</strong> 重命名为：</p>
        <label>新名称 <input v-model="actionName" /></label>
        <template #footer>
          <button type="button" class="secondary-btn" @click="branchDialog = ''">取消</button>
          <button type="button" class="primary-btn" :disabled="busy || !actionName.trim()" @click="confirmRenameBranch">
            <span v-if="busy" class="btn-spinner" />
            重命名
          </button>
        </template>
      </Modal>
      <RevDiffDialog
        v-if="branchDialog === 'diff' && actionBranch"
        :repo-path="repoPath"
        :title="`${repo?.branch || 'HEAD'}（工作树） ↔ ${actionBranch.name}`"
        :from="actionBranch.name"
        to=""
        :from-label="actionBranch.name"
        :to-label="`工作树（${repo?.branch || 'HEAD'}，含未提交改动）`"
        reverse
        @close="branchDialog = ''"
      />
      <Modal
        v-if="branchDialog === 'pick-compare' && actionBranch"
        :title="`选择与 ${actionBranch.name} 比较的分支`"
        no-footer
        @close="branchDialog = ''"
      >
        <BranchFilterList
          :branches="branches"
          :exclude="[actionBranch.name]"
          :recent="recentBranches"
          :enable-actions="false"
          :default-open="['recent', 'local']"
          @select="openBranchCompare(actionBranch.name, $event)"
        />
      </Modal>
      <RevDiffDialog
        v-if="branchCompare"
        :repo-path="repoPath"
        :title="`分支差异 - ${branchCompare.from} ↔ ${branchCompare.to}`"
        :from="branchCompare.from"
        :to="branchCompare.to"
        :from-label="branchCompare.from"
        :to-label="branchCompare.to"
        @close="branchCompare = null"
      />
      <RevDiffDialog
        v-if="commitDiff"
        :repo-path="repoPath"
        :title="`提交 ${commitDiff.commit.shortHash} 的修改 - ${commitDiff.commit.message}`"
        :from="commitDiff.commit.parents[0] || EMPTY_TREE"
        :to="commitDiff.commit.hash"
        :from-label="commitDiff.commit.parents[0] ? `父提交 ${commitDiff.commit.parents[0].slice(0, 7)}` : '（初始提交，无父提交）'"
        :to-label="`${commitDiff.commit.shortHash} ${commitDiff.commit.message}`"
        :initial-path="commitDiff.path"
        @close="commitDiff = null"
      />
      <MergeDialog
        v-if="active && showMerge"
        :repo="repo"
        :branches="branches"
        :recent="recentBranches"
        :busy="busy"
        :initial-theirs="mergeInitialTheirs"
        :from-pull="mergeFromPull"
        @close="closeMergeDialog"
        @merge="handleMerge"
      />
      <ConflictsDialog
        v-if="active && showConflicts && conflictState && !mergeEditPath"
        :state="conflictState"
        :busy="busy"
        @close="showConflicts = false"
        @edit="mergeEditPath = $event"
        @accept="handleAcceptConflict"
        @continue="handleContinueMerge"
        @abort="handleAbortMerge"
      />
      <MergeEditorPage
        v-if="active && showConflicts && conflictState && mergeEditPath"
        :state="conflictState"
        :repo-path="repoPath"
        :path="mergeEditPath"
        :busy="busy"
        @back="mergeEditPath = ''"
        @save="handleSaveResolved"
      />
      <Modal v-if="showRemoteDialog" title="管理远程仓库" medium @close="showRemoteDialog = false">
        <div class="list-rows">
          <div v-for="r in remoteList" :key="r.name" class="list-row">
            <div class="row-main">
              <strong>{{ r.name }}</strong>
              <template v-if="remoteEditing === r.name">
                <input v-model="remoteFormUrl" class="row-input" @keyup.enter="confirmEditRemoteUrl" />
                <button type="button" class="row-btn" @click="confirmEditRemoteUrl">保存</button>
                <button type="button" class="row-btn muted" @click="remoteEditing = ''">取消</button>
              </template>
              <template v-else>
                <span class="row-url">{{ r.url }}</span>
                <button type="button" class="row-btn" @click="startEditRemote(r.name)">编辑</button>
                <button type="button" class="row-btn danger" @click="confirmRemoveRemote(r.name)">移除</button>
              </template>
            </div>
          </div>
          <p v-if="!remoteList.length" class="muted">暂无远程仓库</p>
        </div>
        <div class="add-form">
          <input v-model="remoteFormName" placeholder="名称" class="form-input" />
          <input v-model="remoteFormUrl" placeholder="URL" class="form-input grow" />
          <button type="button" class="primary-btn" :disabled="busy || !remoteFormName.trim() || !remoteFormUrl.trim()" @click="confirmAddRemote">
            <span v-if="busy" class="btn-spinner" />
            添加
          </button>
        </div>
        <template #footer>
          <button type="button" class="primary-btn" @click="showRemoteDialog = false">关闭</button>
        </template>
      </Modal>
      <Modal v-if="showWorktreeDialog" title="管理工作树" medium @close="showWorktreeDialog = false">
        <div class="list-rows">
          <div v-for="wt in worktreeList" :key="wt" class="list-row">
            <div class="row-main">
              <span class="row-url">{{ wt }}</span>
              <button type="button" class="row-btn danger" @click="confirmRemoveWorktree(wt)">移除</button>
            </div>
          </div>
          <p v-if="!worktreeList.length" class="muted">暂无工作树</p>
        </div>
        <div class="add-form">
          <div class="form-row">
            <input v-model="worktreePath" placeholder="目录路径" class="form-input grow" />
            <button type="button" class="row-btn" @click="pickWorktreePath">浏览…</button>
          </div>
          <div class="form-row">
            <input v-model="worktreeBranch" placeholder="分支名" class="form-input grow" />
            <label class="check-label"><input v-model="worktreeCreateNew" type="checkbox" /> 新建分支</label>
          </div>
          <button type="button" class="primary-btn" :disabled="busy || !worktreePath.trim() || !worktreeBranch.trim()" @click="confirmAddWorktree">
            <span v-if="busy" class="btn-spinner" />
            添加
          </button>
        </div>
        <template #footer>
          <button type="button" class="primary-btn" @click="showWorktreeDialog = false">关闭</button>
        </template>
      </Modal>
    </template>
    <div v-else class="empty-hint">正在打开仓库…</div>
  </div>
</template>

<style scoped>
.workspace-root {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.git-busy-overlay {
  position: absolute;
  inset: 36px 0 0;
  z-index: 80;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(43, 45, 48, 0.55);
  pointer-events: all;
}

.git-busy-card {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  padding: 12px 16px;
  border-radius: 8px;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  color: var(--text);
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
}

.workspace {
  position: relative;
  flex: 1;
  min-height: 0;
  display: flex;
}

.workspace-content {
  position: relative;
  flex: 1;
  min-height: 0;
  min-width: 0;
  display: flex;
}

.workspace-content.combined > .workspace {
  flex: 0 1 38%;
  min-width: 300px;
  max-width: 560px;
  border-left: 1px solid var(--border);
}

.workspace.compact {
  order: 2;
}

label {
  display: flex;
  align-items: center;
  gap: 8px;
}

input[type="text"],
label input:not([type="checkbox"]) {
  height: 30px;
  border: 1px solid var(--border-soft);
  background: var(--bg-input);
  border-radius: 4px;
  padding: 0 8px;
}

.err {
  color: var(--danger);
}

.list-rows {
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 240px;
  overflow-y: auto;
  margin-bottom: 12px;
}

.list-row {
  display: flex;
  align-items: center;
  padding: 6px 8px;
  border-radius: 4px;
  background: var(--bg-deep);
  border: 1px solid var(--border-soft);
}

.row-main {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 0;
}

.row-url {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--muted);
}

.row-input {
  flex: 1;
  min-width: 0;
  height: 26px;
  border: 1px solid var(--border-soft);
  background: var(--bg-input);
  border-radius: 4px;
  padding: 0 6px;
  font-size: 12px;
}

.row-btn {
  padding: 2px 10px;
  border-radius: 4px;
  border: 1px solid var(--border-soft);
  background: var(--bg-elevated);
  color: var(--text);
  cursor: pointer;
  font-size: 12px;
  white-space: nowrap;
}

.row-btn:hover {
  background: var(--bg-hover);
}

.row-btn.danger {
  color: var(--danger);
  border-color: var(--danger);
}

.row-btn.danger:hover {
  background: var(--danger);
  color: #fff;
}

.row-btn.muted {
  color: var(--muted);
}

.add-form {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--border-soft);
}

.form-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.form-input {
  height: 30px;
  border: 1px solid var(--border-soft);
  background: var(--bg-input);
  border-radius: 4px;
  padding: 0 8px;
  font-size: 13px;
}

.form-input.grow {
  flex: 1;
  min-width: 0;
}

.check-label {
  display: flex;
  align-items: center;
  gap: 4px;
  white-space: nowrap;
  font-size: 12px;
}

.muted {
  color: var(--muted);
  font-size: 12px;
}
</style>
