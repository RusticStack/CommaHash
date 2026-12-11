import { cleanup, Clipboard, effect, Scroll, signal, Text, View } from "nsh";
import {
  addColumnAfter,
  addRowAfter,
  chain,
  command,
  createRichEditor,
  deleteColumn,
  deleteRow,
  deleteTable,
  Details,
  extendMarkRange,
  insertContent,
  insertTable,
  markdown,
  redo,
  RichEditor,
  StarterKit,
  TableKit,
  undo,
  type RichEditorPastedFiles,
  type RichEditorRef,
} from "nsh/base";
import { fileUriToPath, isImageFile, resolveImageSource } from "../../lib/files";
import { combineFrontmatter, extractFrontmatter } from "../../lib/obsidian";
import { saveImageAsset } from "../../lib/vaultFs";
import {
  markTabDirty,
  refreshVault,
  registerTabFlush,
  tabContent,
  tabExternalRevision,
  tabPath,
  tabTitle,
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
import { FrontmatterBar } from "./FrontmatterBar";
import { InsertImageDialog, InsertLinkDialog } from "./ImageDialogs";

/**
 * Calm, content-first rich-text / live-preview Markdown editor.
 * Keeps chrome minimal: formatting bar is collapsed by default behind a single "Format" toggle,
 * while text selection reveals the contextual floating bubble menu automatically.
 */
export function MarkdownLiveEditor(props: { tabId: string }) {
  const initial = extractFrontmatter(tabContent(props.tabId));
  let lastRawYaml: string | null = initial.rawYaml;
  let lastAppliedBody: string = initial.body;
  let lastSyncedRevision = tabExternalRevision(props.tabId);
  let suppressOutgoing = false;
  let pendingSync = false;
  let syncTimer: ReturnType<typeof setTimeout> | null = null;
  let editorRef: RichEditorRef | undefined;

  const session = createRichEditor({
    extensions: [
      StarterKit.configure({
        heading: { levels: [1, 2, 3, 4] },
      }),
      TableKit.configure({
        table: { resizable: true, fullWidth: true },
      }),
      Details,
    ],
    plugins: [
      markdown({
        blockRules: true,
        inlineRules: true,
        paste: true,
        copyAsMarkdown: true,
      }),
    ],
    content: initial.body,
    format: "markdown",
    editable: true,
  });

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
    const mdBody = session.getMarkdown();
    lastAppliedBody = mdBody;
    const combined = combineFrontmatter(lastRawYaml, mdBody);
    updateTabContent(props.tabId, combined, { external: false, recordUndo: false });
  };

  registerTabFlush(props.tabId, flushMarkdownToStore);

  const stopRev = session.on("revision", ({ revision }) => {
    rev.set(revision);
  });

  // Debounce full-document Markdown serialization during rapid typing (flushed synchronously on save/mode-switch/close)
  const stopUpdate = session.on("update", () => {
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
    const parsed = extractFrontmatter(tabContent(props.tabId));
    lastRawYaml = parsed.rawYaml;
    if (parsed.body === lastAppliedBody) return;
    lastAppliedBody = parsed.body;
    suppressOutgoing = true;
    try {
      session.setContent(parsed.body, "markdown");
    } finally {
      suppressOutgoing = false;
    }
    rev.set(session.revision);
  });

  cleanup(() => {
    flushMarkdownToStore();
    registerTabFlush(props.tabId, null);
    stopRev();
    stopUpdate();
    session.dispose();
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

  const hasTextSelection = () => {
    rev();
    try {
      const sel = session.selection;
      return sel && typeof sel.from === "number" && typeof sel.to === "number" && sel.to > sel.from;
    } catch {
      return false;
    }
  };

  const insertImageAtCaret = (src: string, alt: string, width?: number) => {
    const resolved = resolveImageSource(src, tabPath(props.tabId), vaultRoot(), vaultAssetIndex());
    const attrs: Record<string, unknown> = { src: resolved || src, alt };
    if (width) attrs.width = width;
    session.run(command("setImage", attrs));
    session.focus();
  };

  const handlePasteFiles = async (paste: RichEditorPastedFiles) => {
    for (const file of paste.files) {
      if (!file.mime.startsWith("image/")) continue;
      try {
        const saved = await saveImageAsset(vaultRoot(), tabPath(props.tabId), file.data, file.mime, file.name);
        await refreshVault();
        insertImageAtCaret(saved.markdownSrc, file.name.replace(/\.[^.]+$/, "") || "Pasted image");
        showToast("Pasted image saved to assets", { description: saved.markdownSrc, tone: "success", timeout: 2200 });
      } catch (err) {
        showToast("Could not save pasted image", {
          description: err instanceof Error ? err.message : String(err),
          tone: "danger",
        });
      }
    }
    if (paste.uris.length > 0) {
      await handleDroppedImages(paste.uris);
    }
  };

  const handleDroppedImages = async (uris: string[]) => {
    const fs = await import("fs/promises");
    for (const uri of uris) {
      const localPath = fileUriToPath(uri);
      if (!isImageFile(localPath)) continue;
      try {
        const bytes = await fs.readFile(localPath);
        const name = localPath.split(/[\\/]/).pop() ?? "image.png";
        const ext = name.includes(".") ? `.${name.split(".").pop()}` : ".png";
        const saved = await saveImageAsset(vaultRoot(), tabPath(props.tabId), bytes, ext, name);
        await refreshVault();
        insertImageAtCaret(saved.markdownSrc, name.replace(/\.[^.]+$/, ""));
        showToast("Inserted dropped image", { description: saved.markdownSrc, tone: "success", timeout: 2200 });
      } catch {
        // Ignore unreadable image
      }
    }
  };

  const pasteClipboardImageCommand = async () => {
    try {
      const clip = await Clipboard.readImage();
      if (!clip) {
        showToast("Clipboard has no image", { tone: "warning", timeout: 2200 });
        return;
      }
      const resp = await fetch(clip.url);
      const bytes = new Uint8Array(await resp.arrayBuffer());
      const saved = await saveImageAsset(vaultRoot(), tabPath(props.tabId), bytes, "image/png", "pasted");
      await refreshVault();
      insertImageAtCaret(saved.markdownSrc, "Pasted image");
      showToast("Pasted image into document", { description: saved.markdownSrc, tone: "success", timeout: 2200 });
    } catch (err) {
      showToast("Clipboard paste failed", {
        description: err instanceof Error ? err.message : String(err),
        tone: "danger",
      });
    }
  };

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
                <Toggle
                  pressed={isMarkOrNodeActive("underline")}
                  onChange={() => session.run(command("toggleUnderline"))}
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
                <Toggle
                  pressed={isMarkOrNodeActive("highlight")}
                  onChange={() => session.run(command("toggleHighlight"))}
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
          if (e.uris.length > 0) void handleDroppedImages(e.uris);
        }}
      >
        <FrontmatterBar
          tabId={props.tabId}
          onUpdateSource={(next) => {
            flushMarkdownToStore();
            updateTabContent(props.tabId, next, { external: true });
          }}
        />

        <RichEditor
          ref={(r) => (editorRef = r)}
          editor={session}
          autoCorrect
          autoCapitalize="sentences"
          placeholder="Start writing, or type # for headings, - for lists, ``` for code…"
          accessibilityLabel={`Rich editor for ${tabTitle(props.tabId)}`}
          scrollMargin={{ top: 28, bottom: 32 }}
          onPasteFiles={({ paste }) => void handlePasteFiles(paste)}
          onFileDragEnter={() => dropActive.set(true)}
          onFileDragLeave={() => dropActive.set(false)}
          onFileDrop={(e) => {
            dropActive.set(false);
            if (e.uris.length > 0) void handleDroppedImages(e.uris);
          }}
          bubbleMenu={
            hasTextSelection() ? (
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
                <Toggle
                  pressed={isMarkOrNodeActive("highlight")}
                  onChange={() => session.run(command("toggleHighlight"))}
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
              Drop image to embed into document
            </Text>
          </View>
        </If>
      </View>

      <If when={imageDialogOpen()}>
        <InsertImageDialog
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
