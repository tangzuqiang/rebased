import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import {
  LanguageDescription,
  bracketMatching,
  indentOnInput,
  syntaxHighlighting,
} from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { highlightSelectionMatches, search, searchKeymap } from "@codemirror/search";
import { Annotation, Compartment, EditorSelection, EditorState, type Extension } from "@codemirror/state";
import {
  EditorView,
  GutterMarker,
  drawSelection,
  gutter,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { classHighlighter } from "@lezer/highlight";
import { getFileBlame } from "../api";
import type { BlameLine } from "../types";

export interface IdeEditorOptions {
  parent: HTMLElement;
  doc?: string;
  repo?: string;
  path?: string;
  readOnly?: boolean;
  onChange?: (content: string) => void;
  onUserEdit?: (position: { line: number; column: number; offset: number }) => void;
  onSave?: (content: string) => void;
  extensions?: Extension[];
}

export interface IdeEditor {
  readonly view: EditorView;
  getDoc(): string;
  setDoc(doc: string): void;
  setRepo(repo: string): void;
  setPath(path: string): void;
  setReadOnly(readOnly: boolean): void;
  update(options: { doc?: string; path?: string; readOnly?: boolean }): void;
  goTo(line: number, column?: number): void;
  focus(): void;
  destroy(): void;
}

const externalUpdate = Annotation.define<boolean>();

const phrases = EditorState.phrases.of({
  Find: "查找",
  Replace: "替换",
  next: "下一个",
  previous: "上一个",
  all: "全部",
  "match case": "区分大小写",
  regexp: "正则",
  "by word": "全词",
  replace: "替换",
  "replace all": "全部替换",
  close: "关闭",
  "current match": "当前匹配",
  "on line": "第",
  "Go to line": "跳转到行",
  go: "跳转",
});

export function createIdeEditor(options: IdeEditorOptions): IdeEditor {
  const language = new Compartment();
  const editing = new Compartment();
  const blame = new Compartment();
  let repo = options.repo ?? "";
  let path = options.path ?? "";
  let languageRequest = 0;
  let blameRequest = 0;
  let blameEnabled = false;
  let blameLoading = false;
  let blameDirty = false;
  let blameError = "";
  let blameLines: BlameLine[] = [];
  let blameMenu: HTMLElement | null = null;
  let destroyed = false;

  const view = new EditorView({
    parent: options.parent,
    state: EditorState.create({
      doc: options.doc ?? "",
      extensions: [
        phrases,
        lineNumbers({
          domEventHandlers: {
            contextmenu(_view, _line, event) {
              openBlameMenu(event as MouseEvent);
              return true;
            },
          },
        }),
        blame.of([]),
        highlightActiveLineGutter(),
        history(),
        drawSelection(),
        indentOnInput(),
        bracketMatching(),
        highlightActiveLine(),
        highlightSelectionMatches(),
        search({ top: true }),
        syntaxHighlighting(classHighlighter),
        EditorState.tabSize.of(4),
        language.of([]),
        editing.of(editingExtensions(Boolean(options.readOnly))),
        keymap.of([
          {
            key: "Mod-s",
            preventDefault: true,
            run: (current) => {
              options.onSave?.(current.state.doc.toString());
              return true;
            },
          },
          ...searchKeymap,
          ...historyKeymap,
          indentWithTab,
          ...defaultKeymap,
        ]),
        EditorView.updateListener.of((update) => {
          if (
            update.docChanged &&
            !update.transactions.some((transaction) => transaction.annotation(externalUpdate))
          ) {
            options.onChange?.(update.state.doc.toString());
            const offset = update.state.selection.main.head;
            const line = update.state.doc.lineAt(offset);
            options.onUserEdit?.({
              line: line.number,
              column: offset - line.from + 1,
              offset,
            });
            if (blameEnabled) {
              blameDirty = true;
              blameLines = [];
              blameError = "文件已修改，请保存后刷新 Git 追踪";
              renderBlame();
            }
          }
        }),
        ...(options.extensions ?? []),
      ],
    }),
  });

  function loadLanguage(filename: string) {
    const request = ++languageRequest;
    const name = filename.replace(/\\/g, "/").split("/").pop() ?? filename;
    const description = LanguageDescription.matchFilename(languages, name);
    if (!description) {
      view.dispatch({ effects: language.reconfigure([]) });
      return;
    }
    void description
      .load()
      .then((support) => {
        if (destroyed || request !== languageRequest) return;
        view.dispatch({ effects: language.reconfigure(support) });
      })
      .catch(() => undefined);
  }

  function setDoc(doc: string) {
    if (destroyed || doc === view.state.doc.toString()) return;
    const scrollDOM = view.scrollDOM;
    const scrollTop = scrollDOM.scrollTop;
    const scrollLeft = scrollDOM.scrollLeft;
    const nextLength = doc.length;
    const ranges = view.state.selection.ranges.map((range) =>
      EditorSelection.range(
        clampPosition(range.anchor, nextLength),
        clampPosition(range.head, nextLength),
      )
    );
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: doc },
      selection: EditorSelection.create(ranges, view.state.selection.mainIndex),
      annotations: externalUpdate.of(true),
    });
    requestAnimationFrame(() => {
      if (destroyed) return;
      scrollDOM.scrollTop = scrollTop;
      scrollDOM.scrollLeft = scrollLeft;
    });
  }

  function setRepo(nextRepo: string) {
    if (destroyed || nextRepo === repo) return;
    repo = nextRepo;
    disableBlame();
  }

  function setPath(nextPath: string) {
    if (destroyed || nextPath === path) return;
    path = nextPath;
    disableBlame();
    loadLanguage(path);
  }

  function setReadOnly(readOnly: boolean) {
    if (destroyed) return;
    view.dispatch({ effects: editing.reconfigure(editingExtensions(readOnly)) });
  }

  function openBlameMenu(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    if (!blameMenu) {
      blameMenu = document.createElement("div");
      blameMenu.className = "ide-editor-context-menu popup-menu";
      blameMenu.addEventListener("mousedown", (menuEvent) => menuEvent.stopPropagation());
      document.body.appendChild(blameMenu);
    }
    renderBlameMenu();
    const width = 220;
    const left = Math.min(event.clientX, window.innerWidth - width - 8);
    const top = Math.min(event.clientY, window.innerHeight - 120);
    blameMenu.style.left = `${Math.max(8, left)}px`;
    blameMenu.style.top = `${Math.max(8, top)}px`;
    blameMenu.style.display = "block";
    window.setTimeout(() => {
      document.addEventListener("mousedown", closeBlameMenu, { once: true });
      document.addEventListener("keydown", closeBlameMenuOnEscape, { once: true });
    });
  }

  function renderBlameMenu() {
    if (!blameMenu) return;
    blameMenu.textContent = "";
    if (blameLoading) {
      const item = document.createElement("div");
      item.className = "item muted";
      item.textContent = "正在读取 Git 追踪…";
      blameMenu.appendChild(item);
      return;
    }
    if (blameEnabled) {
      const refresh = document.createElement("button");
      refresh.type = "button";
      refresh.textContent = blameDirty ? "刷新 Git 追踪" : "重新读取 Git 追踪";
      refresh.addEventListener("click", () => void refreshBlame());
      blameMenu.appendChild(refresh);

      const close = document.createElement("button");
      close.type = "button";
      close.textContent = "关闭 Git 追踪";
      close.addEventListener("click", () => {
        closeBlameMenu();
        disableBlame();
      });
      blameMenu.appendChild(close);
    } else {
      const open = document.createElement("button");
      open.type = "button";
      open.textContent = "开启 Git 追踪";
      open.addEventListener("click", () => void enableBlame());
      blameMenu.appendChild(open);
    }
    if (blameError) {
      const item = document.createElement("div");
      item.className = "item muted";
      item.textContent = blameError;
      blameMenu.appendChild(item);
    }
  }

  function closeBlameMenu() {
    if (blameMenu) blameMenu.style.display = "none";
  }

  function closeBlameMenuOnEscape(event: KeyboardEvent) {
    if (event.key === "Escape") closeBlameMenu();
  }

  async function enableBlame() {
    if (destroyed || blameLoading) return;
    blameEnabled = true;
    renderBlame();
    await refreshBlame();
  }

  function disableBlame() {
    if (!blameEnabled && !blameLines.length && !blameError) return;
    blameEnabled = false;
    blameDirty = false;
    blameError = "";
    blameLines = [];
    blameRequest += 1;
    renderBlame();
    renderBlameMenu();
  }

  async function refreshBlame() {
    if (destroyed || blameLoading) return;
    const request = ++blameRequest;
    blameEnabled = true;
    blameLoading = true;
    blameError = "";
    renderBlameMenu();
    try {
      if (!path.trim()) throw new Error("未保存文件无法读取 Git 追踪");
      const lines = await getFileBlame(repo || undefined, path);
      if (destroyed || request !== blameRequest) return;
      blameLines = lines;
      blameDirty = false;
      blameError = lines.length ? "" : "没有可显示的 Git 追踪信息";
    } catch (error) {
      if (destroyed || request !== blameRequest) return;
      blameLines = [];
      blameDirty = false;
      blameError = error instanceof Error ? error.message : String(error);
    } finally {
      if (!destroyed && request === blameRequest) {
        blameLoading = false;
        renderBlame();
        renderBlameMenu();
      }
    }
  }

  function renderBlame() {
    if (destroyed) return;
    const lines = blameEnabled && !blameDirty ? blameLines.slice() : [];
    view.dispatch({ effects: blame.reconfigure(lines.length ? blameExtension(lines) : []) });
  }

  loadLanguage(path);

  return {
    view,
    getDoc: () => view.state.doc.toString(),
    setDoc,
    setRepo,
    setPath,
    setReadOnly,
    update(next) {
      if (next.doc !== undefined) setDoc(next.doc);
      if (next.path !== undefined) setPath(next.path);
      if (next.readOnly !== undefined) setReadOnly(next.readOnly);
    },
    goTo(line, column = 1) {
      if (destroyed) return;
      const lineInfo = view.state.doc.line(
        Math.min(Math.max(1, Math.trunc(line || 1)), view.state.doc.lines),
      );
      const position = Math.min(
        lineInfo.to,
        lineInfo.from + Math.max(0, Math.trunc(column || 1) - 1),
      );
      view.dispatch({
        selection: { anchor: position },
        effects: EditorView.scrollIntoView(position, { y: "center" }),
      });
      view.focus();
    },
    focus: () => view.focus(),
    destroy() {
      if (destroyed) return;
      destroyed = true;
      languageRequest += 1;
      blameRequest += 1;
      closeBlameMenu();
      blameMenu?.remove();
      view.destroy();
    },
  };
}

function editingExtensions(readOnly: boolean): Extension {
  return [
    EditorState.readOnly.of(readOnly),
    EditorView.editable.of(!readOnly),
  ];
}

function clampPosition(position: number, length: number) {
  return Math.min(Math.max(0, position), length);
}

class BlameMarker extends GutterMarker {
  constructor(private readonly text: string) {
    super();
  }

  eq(other: GutterMarker) {
    return other instanceof BlameMarker && other.text === this.text;
  }

  toDOM() {
    const dom = document.createElement("span");
    dom.className = "cm-blame-text";
    dom.textContent = this.text;
    dom.title = this.text;
    return dom;
  }
}

function blameExtension(lines: BlameLine[]): Extension {
  return gutter({
    class: "cm-blame-gutter",
    lineMarker(view, line) {
      const lineNumber = view.state.doc.lineAt(line.from).number;
      const item = lines[lineNumber - 1];
      return item ? new BlameMarker(formatBlame(item)) : null;
    },
    initialSpacer() {
      return new BlameMarker("作者 0000-00-00");
    },
  });
}

function formatBlame(line: BlameLine) {
  const author = line.author.trim() || "未知作者";
  const date = formatDate(line.timestamp);
  return date ? `${author} ${date}` : author;
}

function formatDate(timestamp: number) {
  if (!timestamp) return "";
  const date = new Date(timestamp * 1000);
  if (Number.isNaN(date.getTime())) return "";
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}
