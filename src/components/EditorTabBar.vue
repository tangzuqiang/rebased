<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";

export interface EditorTabBarItem {
  path: string;
  name: string;
  dirty: boolean;
}

defineProps<{
  tabs: EditorTabBarItem[];
  activePath: string;
}>();

const emit = defineEmits<{
  select: [path: string];
  close: [path: string];
  closeLeft: [path: string];
  closeRight: [path: string];
  closeAll: [];
  closeOthers: [path: string];
}>();

const menu = ref({ open: false, x: 0, y: 0, path: "" });

function openMenu(event: MouseEvent, path: string) {
  event.preventDefault();
  menu.value = {
    open: true,
    x: Math.min(event.clientX, window.innerWidth - 168),
    y: Math.min(event.clientY, window.innerHeight - 132),
    path,
  };
}

function closeMenu() {
  menu.value.open = false;
}

function run(action: "closeLeft" | "closeRight" | "closeAll" | "closeOthers") {
  const path = menu.value.path;
  closeMenu();
  if (action === "closeLeft") emit("closeLeft", path);
  else if (action === "closeRight") emit("closeRight", path);
  else if (action === "closeOthers") emit("closeOthers", path);
  else emit("closeAll");
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") closeMenu();
}

onMounted(() => document.addEventListener("keydown", onKeydown));
onUnmounted(() => document.removeEventListener("keydown", onKeydown));
</script>

<template>
  <div class="editor-tab-bar" role="tablist">
    <button
      v-for="tab in tabs"
      :key="tab.path"
      type="button"
      role="tab"
      class="editor-tab"
      :class="{ active: tab.path === activePath }"
      :aria-selected="tab.path === activePath"
      :title="tab.path"
      @click="emit('select', tab.path)"
      @click.middle.prevent="emit('close', tab.path)"
      @contextmenu="openMenu($event, tab.path)"
    >
      <span v-if="tab.dirty" class="dirty" title="未保存" />
      <span class="name">{{ tab.name }}</span>
      <span
        class="close"
        role="button"
        tabindex="0"
        title="关闭"
        aria-label="关闭"
        @click.stop="emit('close', tab.path)"
        @keydown.enter.stop="emit('close', tab.path)"
        @keydown.space.prevent.stop="emit('close', tab.path)"
      >×</span>
    </button>
    <Teleport to="body">
      <div v-if="menu.open" class="tab-menu-mask" @mousedown="closeMenu" @contextmenu.prevent="closeMenu">
        <div
          class="popup-menu tab-context-menu"
          :style="{ left: `${menu.x}px`, top: `${menu.y}px` }"
          @mousedown.stop
          @contextmenu.prevent
        >
          <button type="button" @click="run('closeLeft')">关闭左侧</button>
          <button type="button" @click="run('closeRight')">关闭右侧</button>
          <button type="button" @click="run('closeAll')">关闭全部</button>
          <button type="button" @click="run('closeOthers')">关闭其他</button>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.editor-tab-bar {
  flex: none;
  display: flex;
  min-width: 0;
  height: 32px;
  overflow-x: auto;
  overflow-y: hidden;
  border-bottom: 1px solid var(--border);
  background: var(--bg-tabbar);
}

.editor-tab-bar::-webkit-scrollbar {
  height: 4px;
}

.editor-tab {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 7px;
  max-width: 220px;
  height: 32px;
  padding: 0 7px 0 11px;
  border-right: 1px solid var(--border);
  color: var(--text-muted);
  user-select: none;
}

.editor-tab:hover {
  background: var(--bg-hover);
  color: var(--text);
}

.editor-tab.active {
  box-shadow: inset 0 2px 0 var(--accent);
  background: var(--bg-tab-active);
  color: var(--text);
}

.name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.dirty {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--text-warn);
}

.close {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  border-radius: 4px;
  color: var(--text-dim);
  font-size: 16px;
  line-height: 1;
}

.editor-tab:hover .close,
.editor-tab.active .close {
  color: var(--text-muted);
}

.close:hover {
  background: var(--bg-selected);
  color: var(--text);
}

.tab-menu-mask {
  position: fixed;
  inset: 0;
  z-index: 1000;
}

.tab-context-menu {
  position: fixed;
  min-width: 160px;
}
</style>
