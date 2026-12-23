import { cleanup, Clipboard, effect, keymap, signal, View, type InputRef } from "nsh";
import { Editor, type EditorRef, type EditorSearchResult } from "nsh/base";
import { fileUriToPath, isImageFile } from "../../lib/files";
import {
  handleDroppedUris,
  openDroppedFiles,
  setFileDragOver,
  tabContent,
  tabKind,
  tabTitle,
  updateTabContent,
} from "../../store";
import {
  Button,
  Input,
  Menu,
  MenuItem,
  MenuSeparator,
  Toggle,
} from "../../ui";
import { DocumentModeControls } from "../shell/DocumentWorkspace";
import { bindFindKey, FindBar } from "./FindBar";
import { InsertImageDialog, InsertLinkDialog } from "./ImageDialogs";
import { addClipboardImage, addImageFiles, type InsertableImage } from "./noteImages";

/**
 * Native virtualized syntax-highlighted Source Editor of one tab, with that tab's undo history.
 * Kept mounted (hidden via `display: "none"` when inactive) so mode and tab switches are instant.
 */
export function SourceEditor(props: { tabId: string; active: boolean }) {
  let editorRef: EditorRef | undefined;
  let findInput: InputRef | undefined;
  const softWrap = signal(true);
  const showSearch = signal(false);
  const searchQuery = signal("");
  const replaceDraft = signal("");
  const searchResult = signal<EditorSearchResult>({ count: 0, current: null });
  const imageDialogOpen = signal(false);
  const linkDialogOpen = signal(false);

  const text = signal(tabContent(props.tabId));
  const isCsv = () => tabKind(props.tabId) === "csv";

  // The text follows the tab only while it shows: a hidden editor has nothing to redraw.
  effect(() => {
    if (props.active) {
      text.set(tabContent(props.tabId));
    } else {
      showSearch.set(false);
      searchQuery.set("");
    }
  });

  const openSearch = () => {
    showSearch.set(true);
    findInput?.focus();
  };
  const closeSearch = () => {
    showSearch.set(false);
    searchQuery.set("");
    editorRef?.focus();
  };
  bindFindKey(() => props.active, openSearch);

  const insertSnippet = (snippet: string) => {
    editorRef?.insert(snippet);
    editorRef?.focus();
  };

  const insertImages = (images: InsertableImage[]) => {
    if (images.length > 0) insertSnippet(images.map((image) => `![${image.alt}](${image.src})`).join("\n\n"));
  };

  const handleDrop = async (uris: string[]) => {
    if (isCsv()) {
      await handleDroppedUris(uris);
      return;
    }
    await openDroppedFiles(uris, async (images) => insertImages(await addImageFiles(props.tabId, images)));
  };

  // The editor pastes text only: images and copied image files are the app's to add.
  const paste = async () => {
    const files = (await Clipboard.readFiles().catch(() => [])).map(fileUriToPath).filter(isImageFile);
    if (files.length > 0) {
      insertImages(await addImageFiles(props.tabId, files));
      return;
    }
    const hasText = (await Clipboard.readText().catch(() => "")) !== "";
    if (!hasText && (await Clipboard.readImage().catch(() => null))) {
      const image = await addClipboardImage(props.tabId);
      if (image) insertImages([image]);
      return;
    }
    editorRef?.run("paste");
  };

  let unbindPaste: (() => void) | null = null;
  const releasePaste = () => {
    unbindPaste?.();
    unbindPaste = null;
  };
  const takePaste = () => {
    releasePaste();
    if (isCsv()) return;
    unbindPaste = keymap.bind("mod+v", () => void paste(), { when: "always", overFocused: true });
  };

  cleanup(releasePaste);

  return (
    <View
      class="flex-1 min-h-0 bg-background"
      onFileDrop={(e) => {
        setFileDragOver(false);
        if (e.uris.length > 0) void handleDrop(e.uris);
      }}
    >
      {/* Single Lightweight Context Bar */}
      <View class="h-10 flex-row items-center justify-between gap-2 px-4">
        <View class="flex-row items-center gap-1">
          <Toggle
            pressed={softWrap()}
            onChange={softWrap.set}
            label="Wrap"
            size="xs"
            accessibilityLabel="Toggle soft word wrap"
          />
          <Toggle
            pressed={showSearch()}
            onChange={(on) => (on ? openSearch() : closeSearch())}
            icon="search"
            label="Find"
            size="xs"
            accessibilityLabel="Find and replace"
            tooltip={`Find & Replace (${keymap.label("mod+f")})`}
          />
          <If when={!isCsv()}>
            <Menu
              trigger={
                <Button variant="ghost" size="xs" icon="plus" label="Snippet" />
              }
            >
              <MenuItem label="Heading 2" icon="heading2" onSelect={() => insertSnippet("\n## ")} />
              <MenuItem label="Code block" icon="codeBlock" onSelect={() => insertSnippet("\n```ts\n\n```\n")} />
              <MenuItem label="Task checklist" icon="listChecks" onSelect={() => insertSnippet("\n- [ ] ")} />
              <MenuItem
                label="Markdown table"
                icon="table"
                onSelect={() =>
                  insertSnippet("\n| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n| Value | Value | Value |\n")
                }
              />
              <MenuSeparator />
              <MenuItem label="Link…" icon="link" onSelect={() => linkDialogOpen.set(true)} />
              <MenuItem label="Image…" icon="image" onSelect={() => imageDialogOpen.set(true)} />
            </Menu>
          </If>
        </View>

        <DocumentModeControls tabId={props.tabId} />
      </View>

      <If when={showSearch()}>
        <FindBar
          ref={(input) => (findInput = input)}
          query={searchQuery()}
          onQueryChange={searchQuery.set}
          placeholder="Find in source…"
          count={searchResult().count}
          current={searchResult().current}
          onNext={() => editorRef?.run("findNext")}
          onPrevious={() => editorRef?.run("findPrevious")}
          onClose={closeSearch}
        >
          <Input
            variant="soft"
            value={replaceDraft()}
            onChange={replaceDraft.set}
            placeholder="Replace with…"
            accessibilityLabel="Replace text"
            size="xs"
            class="w-44"
          />
          <Button
            variant="secondary"
            size="xs"
            label="Replace"
            disabled={searchResult().count === 0}
            onPress={() => editorRef?.replace(replaceDraft())}
          />
          <Button
            variant="secondary"
            size="xs"
            label="All"
            disabled={searchResult().count === 0}
            onPress={() => void editorRef?.replaceAll(replaceDraft())}
          />
        </FindBar>
      </If>

      {/* Virtualized Code / Source Editor */}
      <Editor
        ref={(r) => (editorRef = r)}
        value={text()}
        language={isCsv() ? "csv" : "markdown"}
        softWrap={softWrap()}
        lineNumbers
        folding
        activeLine
        fontSize={13}
        lineHeight={22}
        search={props.active && searchQuery().trim() ? { query: searchQuery() } : null}
        accessibilityLabel={`Source editor for ${tabTitle(props.tabId)}`}
        classes={{
          gutter: "bg-background px-3",
          lineNumber: "text-muted-foreground/50 font-mono text-xs tabular-nums",
          activeLineNumber: "text-foreground/85 font-medium",
          content: "px-5 py-3 bg-background",
          activeLine: "bg-muted/35",
          selection: "bg-primary/20",
          searchMatch: "bg-find-match",
          currentSearchMatch: "bg-find-current",
        }}
        onChange={({ value }) => {
          if (props.active) updateTabContent(props.tabId, value);
        }}
        onFocus={takePaste}
        onBlur={releasePaste}
        onSearchChange={({ result }) => searchResult.set(result)}
        onFindWithSelection={({ query }) => {
          if (props.active) {
            searchQuery.set(query);
            openSearch();
          }
        }}
        class="flex-1 min-h-0"
      />

      <If when={imageDialogOpen()}>
        <InsertImageDialog
          tabId={props.tabId}
          open={imageDialogOpen()}
          onOpenChange={imageDialogOpen.set}
          onInsert={(img) => {
            const alt = img.width ? `${img.alt}|${img.width}` : img.alt;
            insertSnippet(`![${alt}](${img.src})`);
          }}
        />
      </If>

      <If when={linkDialogOpen()}>
        <InsertLinkDialog
          open={linkDialogOpen()}
          onOpenChange={linkDialogOpen.set}
          onInsert={(link) => insertSnippet(`[${link.label ?? link.href}](${link.href})`)}
        />
      </If>
    </View>
  );
}
