import { cleanup, effect, keymap, Scroll, signal, Text, untracked, View, type InputRef } from "nsh";
import {
  addColumnAfter,
  addRowAfter,
  chain,
  command,
  createRichEditor,
  defineExtension,
  deleteColumn,
  deleteRange,
  deleteRow,
  deleteTable,
  Details,
  extendMarkRange,
  insertContent,
  insertContentAt,
  insertTable,
  insertText,
  markdown,
  redo,
  RichEditor,
  RichEditorPlugin,
  setTextSelection,
  StarterKit,
  TableKit,
  undo,
  type RichEditorPastedFiles,
  type RichEditorRef,
  type RichEditorSession,
  type RichNodeJSON,
  type RichRange,
} from "nsh/base";
import { resolveImageSource } from "../../lib/files";
import { findMatches } from "../../lib/find";
import { LiveMarkdownBridge } from "../../lib/liveMarkdown";
import {
  extractFrontmatter,
  withProperty,
  type FrontmatterProperty,
} from "../../lib/obsidian";
import {
  activeTabId,
  dialogOpen,
  markTabDirty,
  openDroppedFiles,
  registerTabFlush,
  setFileDragOver,
  tabContent,
  tabExternalRevision,
  tabPath,
  tabTitle,
  tabViewMode,
  updateTabContent,
  vaultAssetIndex,
  vaultRoot,
} from "../../store";
import {
  animateLayoutChange,
  Button,
  IconButton,
  Menu,
  MenuItem,
  MenuSeparator,
  showToast,
  Submenu,
  Toggle,
  Toolbar,
  ToolbarGroup,
  ToolbarSeparator,
} from "../../ui";
import { DocumentModeControls } from "../shell/DocumentWorkspace";
import { bindFindKey, FindBar } from "./FindBar";
import { FrontmatterBar } from "./FrontmatterBar";
import { InsertImageDialog, InsertLinkDialog } from "./ImageDialogs";
import {
  addClipboardImage,
  addImageData,
  addImageFiles,
  type InsertableImage,
} from "./noteImages";

interface TextLine {
  from: number;
  text: string;
  /** A line of a code block. */
  inCode: boolean;
  /** The pieces of code in the line. */
  code: RichRange[];
}

interface Match extends RichRange {
  /** What is marked for it. */
  marked: RichRange;
}

/** Every line of text in the document and where it starts: images and line breaks end one. */
function textLines(doc: RichNodeJSON): TextLine[] {
  const lines: TextLine[] = [];
  // Gives back the position after the node, which starts at `at`.
  const visit = (node: RichNodeJSON, at: number): number => {
    if (node.type === "image" || node.type === "hardBreak" || node.type === "horizontalRule") return at + 1;
    const inCode = node.type === "codeBlock";
    let next = at + 1;
    let open = false;
    for (const child of node.content ?? []) {
      if (child.type !== "text") {
        next = visit(child, next);
        open = false;
        continue;
      }
      (child.text ?? "").split("\n").forEach((text, i) => {
        if (i > 0) next++;
        if (open && i === 0) lines[lines.length - 1].text += text;
        else lines.push({ from: next, text, inCode, code: [] });
        if (child.marks?.some((mark) => mark.type === "code")) {
          lines[lines.length - 1].code.push({ from: next, to: next + text.length });
        }
        next += text.length;
      });
      open = true;
    }
    return next + 1;
  };
  visit(doc, -1);
  return lines;
}

/**
 * Calm, content-first rich-text / live-preview Markdown editor.
 * Keeps chrome minimal: formatting bar is collapsed by default behind a single "Format" toggle,
 * while text selection reveals the contextual floating bubble menu automatically.
 */
export function MarkdownLiveEditor(props: { tabId: string }) {
  const extensions = [
    StarterKit.configure({
      heading: { levels: [1, 2, 3, 4] },
    }),
    TableKit.configure({
      table: { resizable: true, fullWidth: true },
    }),
    Details,
    // The properties are in the document without showing in it: undo takes their changes back in turn with the text's.
    defineExtension({
      name: "properties",
      addGlobalAttributes: () => [{ types: ["doc"], attributes: { properties: { default: null } } }],
    }),
  ];

  // A second document, never shown: it tells how the editor writes a piece of Markdown.
  let scratch: RichEditorSession | null = null;
  const canonicalize = (text: string) => {
    scratch ??= createRichEditor({ extensions, content: "", format: "markdown", editable: true });
    scratch.setContent(text, "markdown");
    return scratch.getMarkdown();
  };

  const resolveImage = (src: string) => {
    const resolved = resolveImageSource(src, tabPath(props.tabId), vaultRoot(), vaultAssetIndex());
    return resolved && resolved !== src ? resolved : null;
  };

  /** The source's properties block with the blank lines under it, exactly as written, and the body from its first text on. */
  const splitSource = (source: string) => {
    const body = extractFrontmatter(source).body.replace(/^(\r?\n)+/, "");
    return { head: source.slice(0, source.length - body.length), body };
  };

  const opened = splitSource(tabContent(props.tabId));
  let { head, body: lastAppliedBody } = opened;
  // What the editor cannot hold (callouts, wikilinks, comments, the way lists are written) stays in the bridge.
  let bridge = new LiveMarkdownBridge(lastAppliedBody, { canonicalize, resolveImage });
  let lastSyncedRevision = tabExternalRevision(props.tabId);
  let suppressOutgoing = false;
  let pendingSync = false;
  let historyMoved = false;
  let closed = false;
  let syncTimer: ReturnType<typeof setTimeout> | null = null;

  const session = createRichEditor({
    extensions,
    plugins: [
      markdown({
        blockRules: true,
        inlineRules: true,
        paste: true,
        copyAsMarkdown: true,
      }),
      new RichEditorPlugin("find"),
    ],
    content: bridge.editorText,
    format: "markdown",
    editable: true,
  });
  bridge.setBaseline(session.getMarkdown());

  const rev = signal(session.revision);
  const formatBarOpen = signal(false);
  const imageDialogOpen = signal(false);
  const linkDialogOpen = signal(false);
  const dropActive = signal(false);

  const flushMarkdownToStore = () => {
    if (syncTimer) {
      clearTimeout(syncTimer);
      syncTimer = null;
    }
    if (!pendingSync) return;
    pendingSync = false;
    if (historyMoved) {
      historyMoved = false;
      head = (session.doc.attrs?.properties as string | null) ?? opened.head;
    }
    lastAppliedBody = bridge.merge(session.getMarkdown());
    updateTabContent(props.tabId, head + lastAppliedBody, { external: false, recordUndo: false });
  };

  registerTabFlush(props.tabId, flushMarkdownToStore);

  const stopRev = session.on("revision", ({ revision }) => {
    rev.set(revision);
  });

  const stopHistory = session.on("transaction", (tr) => {
    if ((tr as { origin?: string }).origin === "history") historyMoved = true;
  });

  /** Puts the properties block into the document: one step of its history. */
  const setHead = (next: string) => {
    if (next === head) return;
    head = next;
    session.dispatch({ steps: [{ stepType: "docAttr", attr: "properties", value: next }] });
  };

  // Debounce full-document Markdown serialization during rapid typing (flushed synchronously on save/mode-switch/close)
  const stopUpdate = session.on("update", () => {
    if (findOpen()) findAgainSoon();
    if (suppressOutgoing) return;
    pendingSync = true;
    markTabDirty(props.tabId);
    if (syncTimer) clearTimeout(syncTimer);
    syncTimer = setTimeout(flushMarkdownToStore, 140);
  });

  // Sync ONLY when externalRevision bumps AND body actually changed (makes Ctrl+E round-trips instant!)
  effect(() => {
    const extRev = tabExternalRevision(props.tabId);
    if (extRev === lastSyncedRevision) return;
    lastSyncedRevision = extRev;
    if (syncTimer) {
      clearTimeout(syncTimer);
      syncTimer = null;
    }
    pendingSync = false;
    const next = splitSource(tabContent(props.tabId));
    setHead(next.head);
    if (next.body === lastAppliedBody) return;
    lastAppliedBody = next.body;
    bridge = new LiveMarkdownBridge(next.body, { canonicalize, resolveImage });
    suppressOutgoing = true;
    try {
      session.setContent(bridge.editorText, "markdown");
      bridge.setBaseline(session.getMarkdown());
    } finally {
      suppressOutgoing = false;
    }
    rev.set(session.revision);
  });

  cleanup(() => {
    closed = true;
    flushMarkdownToStore();
    registerTabFlush(props.tabId, null);
    stopRev();
    stopHistory();
    stopUpdate();
    if (findTimer) clearTimeout(findTimer);
    session.dispose();
    scratch?.dispose();
  });

  const isMarkOrNodeActive = (name: string, attrs?: Record<string, unknown>) => {
    rev();
    try {
      return session.isActive(name, attrs ?? null);
    } catch {
      return false;
    }
  };

  const canUndo = () => {
    rev();
    return session.undoDepth > 0;
  };
  const canRedo = () => {
    rev();
    return session.redoDepth > 0;
  };
  const inTable = () => isMarkOrNodeActive("table");

  const hasSelectedText = () => {
    rev();
    const { type, anchor, head: end } = session.selection;
    return type === "all" ? !session.isEmpty : type === "text" && anchor !== end;
  };

  /** The selected text of every line the selection touches, without the spaces around it and a callout's `[!type]`. */
  const selectedRuns = (): { from: number; to: number; text: string }[] => {
    if (!hasSelectedText()) return [];
    const { type, anchor = 0, head: end = 0 } = session.selection;
    const [first, last] = type === "all" ? [0, Infinity] : [Math.min(anchor, end), Math.max(anchor, end)];
    // Code blocks take no marks.
    const lines = textLines(session.doc).filter((line) => !line.inCode);
    return lines.flatMap((line) => {
      const callout = /^\s*\[![\w-]+\][+-]?/.exec(line.text)?.[0].length ?? 0;
      const start = Math.max(first - line.from, callout);
      const selected = line.text.slice(start, Math.max(start, last - line.from));
      const text = selected.trim();
      if (text === "") return [];
      const from = line.from + start + (selected.length - selected.trimStart().length);
      return [{ from, to: from + text.length, text }];
    });
  };

  const insertImageAtCaret = (src: string, alt: string, width?: number) => {
    const uri = resolveImage(src);
    // The note keeps the path as it is written; the editor needs a URI it can load.
    if (uri) bridge.registerImage(uri, src);
    session.run(command("setImage", { src: uri ?? src, alt: width ? `${alt}|${width}` : alt }));
    session.focus();
  };

  const insertImages = (images: InsertableImage[]) => {
    if (closed) return; // Another tab came up while the image was copied.
    for (const image of images) insertImageAtCaret(image.src, image.alt);
  };

  const handleFiles = (uris: string[]) =>
    openDroppedFiles(uris, async (images) => insertImages(await addImageFiles(props.tabId, images)));

  const handlePasteFiles = async (paste: RichEditorPastedFiles) => {
    // Office copies a picture of the text along with the text.
    if (paste.uris.length === 0 && paste.text.trim()) {
      session.run(insertContent(paste.text, "markdown"));
      return;
    }
    for (const pasted of paste.files) {
      if (!pasted.mime.startsWith("image/")) continue;
      const image = await addImageData(props.tabId, pasted.data, pasted.mime, pasted.name);
      if (image) insertImages([image]);
    }
    for (const file of paste.tooLarge) {
      showToast("The pasted file is too large", { description: file.name, tone: "warning" });
    }
    if (paste.uris.length > 0) await handleFiles(paste.uris);
  };

  const pasteClipboardImageCommand = async () => {
    const image = await addClipboardImage(props.tabId);
    if (image) insertImages([image]);
  };

  /** Puts Markdown marks the editor has no style of its own for around the selected text, or takes them away. */
  const toggleMarkup = (open: string, close: string) => {
    if (!hasSelectedText()) {
      const { head: caret } = session.selection;
      session.run(insertText(open + close));
      if (typeof caret === "number") session.run(setTextSelection(caret + open.length));
      session.focus();
      return;
    }
    // Marks end with their line, so each one gets its own. The last goes first: it moves no other.
    const runs = selectedRuns().reverse();
    if (runs.length === 0) return;
    const inner = (text: string) => text.slice(open.length, text.length - close.length);
    const isMarked = ({ text }: { text: string }) =>
      text.length > open.length + close.length &&
      text.startsWith(open) &&
      text.endsWith(close) &&
      !inner(text).includes(open);
    const marking = !runs.every(isMarked);
    let grown = 0;
    const steps = runs.flatMap((run) => {
      if (marking && isMarked(run)) return [];
      // Marks do not nest: those within the text go.
      const old = [...run.text.matchAll(open === close ? new RegExp(open, "g") : new RegExp(`${open}|${close}`, "g"))];
      const removed = old.reverse().map(([mark], i) => {
        const from = run.from + (old[i].index ?? 0);
        grown -= mark.length;
        return deleteRange({ from, to: from + mark.length });
      });
      if (!marking) return removed;
      grown += open.length + close.length;
      return [
        insertContentAt(run.to, close, { updateSelection: false }),
        ...removed,
        insertContentAt(run.from, open, { updateSelection: false }),
      ];
    });
    session.run(chain([...steps, setTextSelection(runs[runs.length - 1].from, runs[0].to + grown)]));
    session.focus();
  };

  const editProperty = (key: string, value: FrontmatterProperty["value"] | null) => {
    flushMarkdownToStore();
    setHead(splitSource(withProperty(tabContent(props.tabId), key, value)).head);
    pendingSync = true;
    flushMarkdownToStore();
  };

  /* ── Find ── */

  const showing = () => activeTabId() === props.tabId && tabViewMode(props.tabId) === "live";
  let editorRef: RichEditorRef | undefined;
  let findInput: InputRef | undefined;
  let findTimer: ReturnType<typeof setTimeout> | null = null;
  const findOpen = signal(false);
  const findQuery = signal("");
  const matches = signal<Match[]>([]);
  const currentMatch = signal<number | null>(null);

  const drawMatches = () => {
    const at = currentMatch() ?? 0;
    const current = matches()[at];
    // A letter can be in a long note ten thousand times: those around the current match are drawn.
    const near = matches().slice(Math.max(0, at - 500), at + 500);
    session.setDecorations(
      "find",
      near
        // The same piece of code can hold more matches than the current one.
        .filter((match) => match === current || match.marked.from !== current.marked.from)
        .map((match) => ({
          ...match.marked,
          kind: "inline",
          attrs: { class: match === current ? "bg-find-current text-highlight-foreground" : "bg-find-match" },
        })),
    );
  };

  /** Finds the query in the note as it is now. The match at or after `near` becomes the current one. */
  const findAgain = (near: number) => {
    const query = findQuery();
    const found =
      query.trim() === ""
        ? []
        : textLines(session.doc).flatMap((line) =>
            findMatches(line.text, query).map((at) => {
              const from = line.from + at;
              const to = from + query.length;
              // Code in a line is marked as a whole: its box would come apart otherwise.
              const code = line.code.filter((piece) => piece.from < to && piece.to > from);
              const marked = {
                from: Math.min(from, ...code.map((piece) => piece.from)),
                to: Math.max(to, ...code.map((piece) => piece.to)),
              };
              return { from, to, marked };
            }),
          );
    matches.set(found);
    currentMatch.set(found.length > 0 ? Math.max(0, found.findIndex((match) => match.from >= near)) : null);
    drawMatches();
  };

  const placeOfFind = () => matches()[currentMatch() ?? 0]?.from ?? Math.min(session.selection.anchor ?? 0, session.selection.head ?? 0);

  const findAgainSoon = () => {
    if (findTimer) clearTimeout(findTimer);
    findTimer = setTimeout(() => findAgain(placeOfFind()), 150);
  };

  const showCurrentMatch = () => {
    const match = matches()[currentMatch() ?? -1];
    if (match) editorRef?.scrollToPosition(match.from, { block: "center" });
  };

  const setFindQuery = (query: string) => {
    findQuery.set(query);
    findAgain(placeOfFind());
    showCurrentMatch();
  };

  const stepMatch = (by: 1 | -1) => {
    const count = matches().length;
    if (count === 0) return;
    currentMatch.update((at) => ((at ?? 0) + by + count) % count);
    drawMatches();
    showCurrentMatch();
  };

  const openFind = () => {
    findOpen.set(true);
    findInput?.focus();
  };

  /** Leaves the match the user got to selected. */
  const closeFind = () => {
    const match = matches()[currentMatch() ?? -1];
    if (findTimer) clearTimeout(findTimer);
    findOpen.set(false);
    findQuery.set("");
    matches.set([]);
    currentMatch.set(null);
    session.setDecorations("find", []);
    if (match) session.run(setTextSelection(match.from, match.to));
    session.focus();
  };

  bindFindKey(showing, openFind);

  // While the editor has the focus it takes these keys itself. A press on a property leaves the focus elsewhere.
  effect(() => {
    if (!showing()) return;
    const step = (command: typeof undo) => () => {
      if (!untracked(dialogOpen)) session.run(command());
    };
    const unbind = [
      keymap.bind("mod+z", step(undo), { when: "notEditing" }),
      keymap.bind("mod+y", step(redo), { when: "notEditing" }),
      keymap.bind("mod+shift+z", step(redo), { when: "notEditing" }),
    ];
    return () => unbind.forEach((stop) => stop());
  });

  const applyLink = (link: { href: string; label?: string }) => {
    if (link.label) {
      session.run(insertContent(`[${link.label}](${link.href})`, "markdown"));
    } else if (isMarkOrNodeActive("link")) {
      session.run(chain([extendMarkRange("link"), command("setLink", { href: link.href })]));
    } else {
      session.run(command("setLink", { href: link.href }));
    }
    session.focus();
  };

  const insertCalloutBlock = (type: string, title: string) => {
    session.run(insertContent(`> [!${type}] ${title}\n> Write note details here.\n`, "markdown"));
    session.focus();
  };

  const toggleFormatBar = () => {
    animateLayoutChange();
    formatBarOpen.update((v) => !v);
  };

  return (
    <View class="flex-1 min-h-0 bg-background">
      {/* Single Lightweight Context Bar (zero filename duplication) */}
      <View class="h-10 flex-row items-center justify-between gap-2 px-4">
        <View class="flex-row items-center gap-1">
          <Toggle
            pressed={formatBarOpen()}
            onChange={toggleFormatBar}
            icon="type"
            label="Format"
            size="xs"
            accessibilityLabel="Toggle formatting toolbar"
            tooltip="Show or hide formatting controls"
            testID="toggle-format-bar"
          />
          <Toggle
            pressed={findOpen()}
            onChange={(on) => (on ? openFind() : closeFind())}
            icon="search"
            label="Find"
            size="xs"
            accessibilityLabel="Find in note"
            tooltip={`Find (${keymap.label("mod+f")})`}
          />

          <Menu
            trigger={
              <Button
                variant="ghost"
                size="xs"
                icon="plus"
                label="Insert"
                accessibilityLabel="Insert block or media"
                testID="live-insert-menu"
              />
            }
          >
            <MenuItem
              label="Image…"
              icon="image"
              onSelect={() => imageDialogOpen.set(true)}
            />
            <MenuItem
              label="Paste image from clipboard"
              icon="copy"
              onSelect={() => void pasteClipboardImageCommand()}
            />
            <MenuItem
              label="Link…"
              icon="link"
              onSelect={() => linkDialogOpen.set(true)}
            />
            <MenuSeparator />
            <MenuItem
              label="3×3 Table"
              icon="table"
              onSelect={() => session.run(insertTable({ rows: 3, cols: 3, withHeaderRow: true }))}
            />
            <Submenu label="Obsidian Callout" icon="info">
              <MenuItem label="Note callout" icon="info" onSelect={() => insertCalloutBlock("note", "Note")} />
              <MenuItem label="Tip callout" icon="flame" onSelect={() => insertCalloutBlock("tip", "Tip")} />
              <MenuItem label="Warning callout" icon="alertTriangle" onSelect={() => insertCalloutBlock("warning", "Warning")} />
            </Submenu>
            <MenuItem
              label="Code block"
              icon="codeBlock"
              onSelect={() => session.run(command("toggleCodeBlock"))}
            />
            <MenuSeparator />
            <MenuItem
              label="Horizontal divider"
              icon="minus"
              onSelect={() => session.run(command("setHorizontalRule"))}
            />
            <MenuItem
              label="A4 Page break"
              icon="printer"
              onSelect={() => session.run(insertContent("\n---pagebreak---\n", "markdown"))}
            />
            <If when={inTable()}>
              <>
                <MenuSeparator />
                <MenuItem label="Add table row below" icon="rows" onSelect={() => session.run(addRowAfter())} />
                <MenuItem label="Add table column right" icon="columns" onSelect={() => session.run(addColumnAfter())} />
                <MenuItem label="Delete table row" icon="minus" onSelect={() => session.run(deleteRow())} />
                <MenuItem label="Delete table column" icon="minus" onSelect={() => session.run(deleteColumn())} />
                <MenuItem label="Delete table" icon="trash" destructive onSelect={() => session.run(deleteTable())} />
              </>
            </If>
          </Menu>

          <If when={canUndo() || canRedo()}>
            <View class="flex-row items-center gap-0.5 pl-1">
              <IconButton
                icon="undo"
                size="xs"
                accessibilityLabel="Undo"
                tooltip="Undo (Ctrl+Z)"
                disabled={!canUndo()}
                onPress={() => session.run(undo())}
              />
              <IconButton
                icon="redo"
                size="xs"
                accessibilityLabel="Redo"
                tooltip="Redo (Ctrl+Y)"
                disabled={!canRedo()}
                onPress={() => session.run(redo())}
              />
            </View>
          </If>
        </View>

        <DocumentModeControls tabId={props.tabId} />
      </View>

      <If when={findOpen()}>
        <FindBar
          ref={(input) => (findInput = input)}
          query={findQuery()}
          onQueryChange={setFindQuery}
          placeholder="Find in note…"
          count={matches().length}
          current={currentMatch()}
          onNext={() => stepMatch(1)}
          onPrevious={() => stepMatch(-1)}
          onClose={closeFind}
        />
      </If>

      {/* Collapsible Contextual Formatting Drawer (hidden by default to maximize calm writing space) */}
      <If when={formatBarOpen()}>
        <View class="mx-4 mb-2 rounded-(--radius) bg-card/80 px-2 py-1">
          <Scroll horizontal scrollbar={false} contentClass="flex-row items-center">
            <Toolbar accessibilityLabel="Formatting controls">
              <ToolbarGroup accessibilityLabel="Headings">
                <Toggle
                  pressed={isMarkOrNodeActive("heading", { level: 1 })}
                  onChange={() => session.run(command("toggleHeading", { level: 1 }))}
                  icon="heading1"
                  size="xs"
                  accessibilityLabel="Heading 1"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("heading", { level: 2 })}
                  onChange={() => session.run(command("toggleHeading", { level: 2 }))}
                  icon="heading2"
                  size="xs"
                  accessibilityLabel="Heading 2"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("heading", { level: 3 })}
                  onChange={() => session.run(command("toggleHeading", { level: 3 }))}
                  icon="heading3"
                  size="xs"
                  accessibilityLabel="Heading 3"
                />
              </ToolbarGroup>

              <ToolbarSeparator />

              <ToolbarGroup accessibilityLabel="Text formatting">
                <Toggle
                  pressed={isMarkOrNodeActive("bold")}
                  onChange={() => session.run(command("toggleBold"))}
                  icon="bold"
                  size="xs"
                  accessibilityLabel="Bold"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("italic")}
                  onChange={() => session.run(command("toggleItalic"))}
                  icon="italic"
                  size="xs"
                  accessibilityLabel="Italic"
                />
                <IconButton
                  onPress={() => toggleMarkup("<u>", "</u>")}
                  icon="underline"
                  size="xs"
                  accessibilityLabel="Underline"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("strike")}
                  onChange={() => session.run(command("toggleStrike"))}
                  icon="strikethrough"
                  size="xs"
                  accessibilityLabel="Strikethrough"
                />
                <IconButton
                  onPress={() => toggleMarkup("==", "==")}
                  icon="highlighter"
                  size="xs"
                  accessibilityLabel="Highlight"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("code")}
                  onChange={() => session.run(command("toggleCode"))}
                  icon="code"
                  size="xs"
                  accessibilityLabel="Inline code"
                />
              </ToolbarGroup>

              <ToolbarSeparator />

              <ToolbarGroup accessibilityLabel="Lists and blocks">
                <Toggle
                  pressed={isMarkOrNodeActive("bulletList")}
                  onChange={() => session.run(command("toggleBulletList"))}
                  icon="list"
                  size="xs"
                  accessibilityLabel="Bullet list"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("orderedList")}
                  onChange={() => session.run(command("toggleOrderedList"))}
                  icon="listOrdered"
                  size="xs"
                  accessibilityLabel="Numbered list"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("taskList")}
                  onChange={() => session.run(command("toggleTaskList"))}
                  icon="listChecks"
                  size="xs"
                  accessibilityLabel="Task checklist"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("blockquote")}
                  onChange={() => session.run(command("toggleBlockquote"))}
                  icon="quote"
                  size="xs"
                  accessibilityLabel="Blockquote"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("codeBlock")}
                  onChange={() => session.run(command("toggleCodeBlock"))}
                  icon="codeBlock"
                  size="xs"
                  accessibilityLabel="Code block"
                />
              </ToolbarGroup>
            </Toolbar>
          </Scroll>
        </View>
      </If>

      {/* Main Rich Editor Canvas */}
      <View
        class={`flex-1 min-h-0 pt-3 ${dropActive() ? "bg-accent/20" : "bg-background"}`}
        onFileDragEnter={() => dropActive.set(true)}
        onFileDragLeave={() => dropActive.set(false)}
        onFileDrop={(e) => {
          dropActive.set(false);
          setFileDragOver(false);
          if (e.uris.length > 0) void handleFiles(e.uris);
        }}
      >
        <FrontmatterBar
          tabId={props.tabId}
          onEditProperty={editProperty}
        />

        <RichEditor
          ref={(ref) => (editorRef = ref)}
          editor={session}
          autoCorrect
          autoCapitalize="sentences"
          placeholder="Start writing, or type # for headings, - for lists, ``` for code…"
          accessibilityLabel={`Rich editor for ${tabTitle(props.tabId)}`}
          scrollMargin={{ top: 28, bottom: 32 }}
          onPasteFiles={({ paste }) => void handlePasteFiles(paste)}
          bubbleMenu={
            hasSelectedText() ? (
              <View class="flex-row items-center gap-0.5 rounded-(--radius-lg) border border-border/65 bg-popover p-1 shadow-xl">
                <Toggle
                  pressed={isMarkOrNodeActive("bold")}
                  onChange={() => session.run(command("toggleBold"))}
                  icon="bold"
                  size="xs"
                  accessibilityLabel="Bold"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("italic")}
                  onChange={() => session.run(command("toggleItalic"))}
                  icon="italic"
                  size="xs"
                  accessibilityLabel="Italic"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("code")}
                  onChange={() => session.run(command("toggleCode"))}
                  icon="code"
                  size="xs"
                  accessibilityLabel="Code"
                />
                <IconButton
                  onPress={() => toggleMarkup("==", "==")}
                  icon="highlighter"
                  size="xs"
                  accessibilityLabel="Highlight"
                />
                <Toggle
                  pressed={isMarkOrNodeActive("strike")}
                  onChange={() => session.run(command("toggleStrike"))}
                  icon="strikethrough"
                  size="xs"
                  accessibilityLabel="Strikethrough"
                />
                <IconButton
                  icon="link"
                  size="xs"
                  accessibilityLabel="Add link"
                  onPress={() => linkDialogOpen.set(true)}
                />
              </View>
            ) : undefined
          }
          classes={{
            root: "flex-1 min-h-0 bg-background",
            content: "mx-auto w-full max-w-[700px] px-8 pb-28 pt-2 gap-3.5 text-base leading-7 text-foreground",
            caret: "bg-primary",
            selection: "bg-primary/20",
            placeholder: "text-muted-foreground/75",
            bulletMarker: "text-muted-foreground/75",
            orderedMarker: "text-muted-foreground/75 tabular-nums",
            taskCheckbox:
              "mr-2 size-4 rounded-(--radius-sm) border border-input bg-card checked:border-primary checked:bg-primary",
            taskCheckmark: "text-primary-foreground",
            selectedCell: "bg-accent/50",
            tableGrip: "bg-muted-foreground/40 rounded-(--radius-full)",
            tableResizeHandle: "bg-primary/75",
            tableDropIndicator: "bg-primary",
            nodes: {
              paragraph: "text-base leading-7 text-foreground",
              heading: "font-semibold text-foreground tracking-tight",
              "heading[level=1]": "text-2xl leading-9 mt-5 mb-1",
              "heading[level=2]": "text-xl leading-8 mt-5 mb-1",
              "heading[level=3]": "text-lg leading-7 mt-4",
              "heading[level=4]": "text-base leading-6 mt-3",
              blockquote: "rounded-(--radius-lg) bg-card/80 py-3 px-4 text-muted-foreground",
              codeBlock: "rounded-(--radius-lg) bg-code-bg p-4 font-mono text-xs leading-6 text-foreground",
              bulletList: "pl-6 gap-1.5",
              orderedList: "pl-6 gap-1.5",
              taskList: "pl-1 gap-2",
              horizontalRule: "my-4 border-t border-border/50",
              table: "my-3 rounded-(--radius-lg) bg-card/35 overflow-hidden",
              tableHeader: "bg-card/85 px-3.5 py-2.5 text-xs font-medium text-muted-foreground border-b border-border/50",
              tableCell: "px-3.5 py-2.5 text-xs text-foreground border-b border-border/35",
              image: "rounded-(--radius-lg) my-3",
            },
            marks: {
              bold: "font-semibold text-foreground",
              italic: "italic",
              underline: "underline",
              strike: "line-through text-muted-foreground",
              code: "rounded-(--radius-sm) bg-code-bg px-1.5 py-0.5 font-mono text-xs text-foreground",
              link: "text-primary underline",
              highlight: "rounded-(--radius-sm) bg-highlight text-highlight-foreground px-1",
            },
          }}
          class="flex-1 min-h-0"
        />

        <If when={dropActive()}>
          <View class="pointer-events-none absolute inset-4 items-center justify-center rounded-(--radius-lg) border-2 border-dashed border-primary/70 bg-accent/20">
            <Text class="text-sm font-medium text-accent-foreground">
              Drop an image to add it here, or a document to open it
            </Text>
          </View>
        </If>
      </View>

      <If when={imageDialogOpen()}>
        <InsertImageDialog
          tabId={props.tabId}
          open={imageDialogOpen()}
          onOpenChange={imageDialogOpen.set}
          onInsert={(img) => insertImageAtCaret(img.src, img.alt, img.width)}
        />
      </If>

      <If when={linkDialogOpen()}>
        <InsertLinkDialog
          open={linkDialogOpen()}
          onOpenChange={linkDialogOpen.set}
          onInsert={applyLink}
        />
      </If>
    </View>
  );
}
