import { cleanup, effect, keymap, openUrl, platform, Scroll, signal, Text, untracked, View, type InputRef } from "nsh";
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
  type RichRange,
} from "nsh/base";
import { resolveImageSource } from "../../lib/files";
import { LiveMarkdownBridge } from "../../lib/liveMarkdown";
import { extractFrontmatter, withProperty, type PropertyChange } from "../../lib/obsidian";
import {
  activeTabId,
  markTabDirty,
  findNote,
  onReveal,
  openNoteLink,
  openWikilink,
  openDroppedFiles,
  registerTabFlush,
  setFileDragOver,
  tabContent,
  tabExternalRevision,
  tabPath,
  tabTitle,
  tabViewMode,
  updateTabContent,
  vaultAllFiles,
  vaultAssetIndex,
  vaultRoot,
} from "../../store";
import { noteMaxWidth, noteTextStyle, settings } from "../../settings";
import {
  animateLayoutChange,
  Button,
  IconButton,
  Menu,
  MenuItem,
  MenuSeparator,
  modalOpen,
  showToast,
  Submenu,
  Toggle,
  Toolbar,
  ToolbarGroup,
  ToolbarSeparator,
} from "../../ui";
import { DocumentModeControls } from "../shell/DocumentWorkspace";
import { bindFindKey, SessionFindBar } from "./FindBar";
import { FrontmatterBar } from "./FrontmatterBar";
import { isTouched, readLiveSyntax, syntaxDecorations, textLines, type LiveSyntax, type SyntaxToken } from "./liveSyntax";
import { InsertImageDialog, InsertLinkDialog } from "./ImageDialogs";
import { createSessionFind, findPlugin } from "./sessionFind";
import {
  addClipboardImage,
  addImageData,
  addImageFiles,
  type InsertableImage,
} from "./noteImages";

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
    try {
      scratch ??= createRichEditor({ extensions, content: "", format: "markdown", editable: true });
      scratch.setContent(text, "markdown");
      return scratch.getMarkdown();
    } catch {
      // The parser fails on a few texts. As they are, they count as changed, and what the editor has is written.
      scratch = null;
      return text;
    }
  };

  const resolveImage = (src: string) => {
    const docPath = tabPath(props.tabId);
    const resolved = resolveImageSource(src, docPath, vaultRoot(docPath), vaultAssetIndex(docPath));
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
      new RichEditorPlugin("syntax"),
      findPlugin(),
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
  const addingProperty = signal(false);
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
    updateTabContent(props.tabId, head + lastAppliedBody);
  };

  registerTabFlush(props.tabId, flushMarkdownToStore);

  const stopRev = session.on("revision", ({ revision }) => {
    rev.set(revision);
    drawSyntax();
  });

  /* ── Obsidian's Syntax ── */

  // The marks of `[[links]]`, `==highlights==` and callouts stay in the text and are drawn over: the note is
  // styled as it is written, and its marks show while the caret is in them.
  let syntax: LiveSyntax = { tokens: [], blocks: [] };
  let touched: SyntaxToken[] = [];
  let syntaxTimer: ReturnType<typeof setTimeout> | null = null;
  const focused = signal(false);

  const selectionRange = (): RichRange | null => {
    const { type, anchor, head: end } = session.selection;
    if (!untracked(focused) || type === "all" || anchor === undefined || end === undefined) return null;
    return { from: Math.min(anchor, end), to: Math.max(anchor, end) };
  };

  /** Shows the marks the selection is in, and hides those it left. */
  const drawSyntax = (changed = false) => {
    if (closed || (syntaxTimer && !changed)) return; // The places are the old text's until it is read again.
    const selection = selectionRange();
    const now = syntax.tokens.filter((token) => isTouched(token, selection));
    if (!changed && now.length === touched.length && now.every((token, i) => token === touched[i])) return;
    touched = now;
    session.setDecorations("syntax", syntaxDecorations(syntax, selection));
  };

  const readSyntax = () => {
    if (syntaxTimer) clearTimeout(syntaxTimer);
    syntaxTimer = null;
    if (closed) return;
    const docPath = untracked(() => tabPath(props.tabId));
    syntax = readLiveSyntax(session.doc, (target) => target === "" || untracked(() => findNote(target, docPath)) !== null);
    drawSyntax(true);
  };
  const readSyntaxSoon = () => {
    if (syntaxTimer) clearTimeout(syntaxTimer);
    syntaxTimer = setTimeout(readSyntax, 60);
  };

  // Notes that come or go change which links lead somewhere.
  effect(() => {
    vaultAllFiles();
    readSyntaxSoon();
  });
  effect(() => {
    focused();
    untracked(() => drawSyntax(false));
  });

  const linkHere = () => (session.getAttributes("link") as { href?: string }).href;
  /** The link at the caret: a wikilink's note or a link's address. */
  const linkAtCaret = (): { label: string; open: () => void } | null => {
    rev();
    if (!focused() || hasSelectedText()) return null;
    const selection = selectionRange();
    const wikilink = selection && syntax.tokens.find((token) => token.link !== undefined && isTouched(token, selection));
    if (wikilink?.link) {
      const target = wikilink.link;
      return { label: target, open: () => void openWikilink(target, tabPath(props.tabId)) };
    }
    if (!isMarkOrNodeActive("link")) return null;
    const href = linkHere();
    return href ? { label: href, open: () => void openHref(href) } : null;
  };

  const openHref = async (href: string) => {
    if (/^https?:|^mailto:/i.test(href)) await openUrl(href).catch(() => {});
    else await openNoteLink(tabPath(props.tabId), href);
  };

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
    readSyntaxSoon();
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
    if (syntaxTimer) clearTimeout(syntaxTimer);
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
      const image = await addImageData(props.tabId, { bytes: pasted.data, mime: pasted.mime, name: pasted.name });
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

  const editProperty = (key: string, change: PropertyChange): boolean => {
    flushMarkdownToStore();
    const next = withProperty(tabContent(props.tabId), key, change);
    if (next === null) return false;
    setHead(splitSource(next).head);
    pendingSync = true;
    flushMarkdownToStore();
    return true;
  };

  /* ── Find ── */

  const showing = () => activeTabId() === props.tabId && tabViewMode(props.tabId) === "live";
  let editorRef: RichEditorRef | undefined;
  const find = createSessionFind(session, { lines: textLines, editor: () => editorRef });
  bindFindKey(showing, find.open);
  // The editor has no size before its first layout.
  onReveal(props.tabId, showing, (place) => setTimeout(() => !closed && find.goTo(place), 0));

  // While the editor has the focus it takes these keys itself. A press on a property leaves the focus elsewhere.
  effect(() => {
    if (!showing()) return;
    const step = (command: typeof undo) => () => {
      if (!untracked(modalOpen)) session.run(command());
    };
    const unbind = [
      keymap.bind("mod+z", step(undo), { when: "notEditing" }),
      keymap.bind("mod+y", step(redo), { when: "notEditing" }),
      keymap.bind("mod+shift+z", step(redo), { when: "notEditing" }),
    ];
    return () => unbind.forEach((stop) => stop());
  });

  const applyLink = ({ href, label }: { href: string; label?: string }) => {
    const isLink = isMarkOrNodeActive("link");
    const text = label ?? (isLink || hasSelectedText() ? null : href);
    const change = text
      ? insertContent({ type: "text", text, marks: [{ type: "link", attrs: { href } }] })
      : command("setLink", { href });
    session.run(isLink ? chain([extendMarkRange("link"), change]) : change);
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
            pressed={find.isOpen()}
            onChange={(on) => (on ? find.open() : find.close())}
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
            <MenuItem label="Property…" icon="tags" onSelect={() => addingProperty.set(true)} />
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
                tooltip={`Undo (${keymap.label("mod+z")})`}
                disabled={!canUndo()}
                onPress={() => session.run(undo())}
              />
              <IconButton
                icon="redo"
                size="xs"
                accessibilityLabel="Redo"
                tooltip={`Redo (${keymap.label("mod+y")})`}
                disabled={!canRedo()}
                onPress={() => session.run(redo())}
              />
            </View>
          </If>
        </View>

        <DocumentModeControls tabId={props.tabId} />
      </View>

      <SessionFindBar find={find} showing={showing} placeholder="Find in note…" />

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
        class={`flex-1 min-h-0 pt-3 ${dropActive() ? "bg-page-accent/20" : "bg-page"}`}
        onTouchEnd={({ modifiers }) => {
          // The press has put the caret in the link by then.
          const held = platform.os === "macos" ? modifiers.platform : modifiers.control;
          if (held) setTimeout(() => linkAtCaret()?.open(), 0);
        }}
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
          adding={addingProperty()}
          onAddingChange={addingProperty.set}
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
          onFocus={() => focused.set(true)}
          onBlur={() => focused.set(false)}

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
            ) : linkAtCaret() ? (
              <View class="rounded-(--radius-lg) border border-border/65 bg-popover p-1 shadow-xl">
                <Button
                  variant="ghost"
                  size="xs"
                  icon="externalLink"
                  accessibilityLabel={`Open ${linkAtCaret()?.label}`}
                  tooltip={`${keymap.label("mod+a").replace(/\+?A$/, "")}+click`}
                  onPress={() => linkAtCaret()?.open()}
                  class="max-w-80"
                >
                  <Text class="min-w-0 shrink truncate text-xs text-popover-foreground">{linkAtCaret()?.label}</Text>
                </Button>
              </View>
            ) : undefined
          }
          styles={{
            content: { maxWidth: noteMaxWidth(), ...noteTextStyle() },
            nodes: {
              paragraph: noteTextStyle(),
              "heading[level=1]": noteTextStyle(1),
              "heading[level=2]": noteTextStyle(2),
              "heading[level=3]": noteTextStyle(3),
              "heading[level=4]": noteTextStyle(4),
            },
          }}
          classes={{
            root: "flex-1 min-h-0 bg-page",
            content: "mx-auto w-full px-8 pb-28 pt-2 gap-3.5 text-page-foreground",
            caret: "bg-page-primary",
            selection: "bg-page-primary/20",
            placeholder: "text-page-muted-foreground/75",
            bulletMarker: "text-page-muted-foreground/75",
            orderedMarker: "text-page-muted-foreground/75 tabular-nums",
            taskCheckbox:
              "mr-2 mt-1.5 size-4 rounded-(--radius-sm) border border-page-input bg-page-card checked:border-page-primary checked:bg-page-primary",
            taskCheckmark: "text-page-primary-foreground",
            selectedCell: "bg-page-accent/50",
            tableGrip: "bg-page-muted-foreground/40 rounded-(--radius-full)",
            tableResizeHandle: "bg-page-primary/75",
            tableDropIndicator: "bg-page-primary",
            nodes: {
              paragraph: "mb-2.5 text-page-foreground",
              heading: "font-semibold text-page-foreground tracking-tight",
              "heading[level=1]": "mt-5 mb-1",
              "heading[level=2]": "mt-5 mb-1",
              "heading[level=3]": "mt-4",
              "heading[level=4]": "mt-3",
              blockquote: "mb-4 mt-1 rounded-(--radius-lg) bg-page-card/80 px-4 pb-1 pt-3 text-page-muted-foreground",
              // Syntax colors follow the app's appearance, and so does the block behind them.
              codeBlock: "mb-4 mt-1 rounded-(--radius-lg) bg-code-bg p-4 font-mono text-xs leading-6 text-foreground",
              // The space under a paragraph is for running text: items lie closer.
              listItem: "-mb-2",
              taskItem: "-mb-2",
              bulletList: "mb-2.5 pl-6",
              orderedList: "mb-2.5 pl-6",
              taskList: "mb-2.5 pl-1",
              horizontalRule: "my-4 border-t border-page-border/50",
              table: "my-3 rounded-(--radius-lg) border-page-border bg-page-card/35 overflow-hidden",
              // The paragraph in a cell has its own space below.
              tableHeader: "bg-page-card/85 px-3.5 pt-2.5 text-xs font-medium text-page-muted-foreground border-b border-page-border/50",
              tableCell: "px-3.5 pt-2.5 text-xs text-page-foreground border-b border-page-border/35",
              image: "rounded-(--radius-lg) my-3",
            },
            marks: {
              bold: "font-semibold text-page-foreground",
              italic: "italic",
              underline: "underline",
              strike: "line-through text-page-muted-foreground",
              code: "rounded-(--radius-sm) bg-page-code px-1.5 py-0.5 font-mono text-xs text-page-foreground",
              link: "text-page-primary underline",
              highlight: "rounded-(--radius-sm) bg-page-highlight text-page-highlight-foreground px-1",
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
          initialHref={linkHere()}
          onOpenChange={linkDialogOpen.set}
          onInsert={applyLink}
        />
      </If>
    </View>
  );
}
