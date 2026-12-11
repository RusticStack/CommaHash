import { effect, keymap, signal, Text, View } from "nsh";
import { Editor, type EditorRef, type EditorSearchResult } from "nsh/base";
import { fileUriToPath, isImageFile } from "../../lib/files";
import { saveImageAsset } from "../../lib/vaultFs";
import {
  refreshVault,
  tabContent,
  tabIds,
  tabKind,
  tabPath,
  tabTitle,
  updateTabContent,
  vaultRoot,
} from "../../store";
import {
  Button,
  IconButton,
  Input,
  Menu,
  MenuItem,
  MenuSeparator,
  showToast,
  Toggle,
} from "../../ui";
import { DocumentModeControls } from "../shell/DocumentWorkspace";
import { InsertImageDialog, InsertLinkDialog } from "./ImageDialogs";

/**
 * Pooled native virtualized syntax-highlighted Source Editor.
 * Kept mounted (hidden via `display: "none"` when inactive) so switching modes leaks zero nodes.
 */
export function SourceEditor(props: { tabId: string | null; active: boolean }) {
  let editorRef: EditorRef | undefined;
  const softWrap = signal(true);
  const showSearch = signal(false);
  const searchQuery = signal("");
  const replaceDraft = signal("");
  const searchResult = signal<EditorSearchResult>({ count: 0, current: null });
  const imageDialogOpen = signal(false);
  const linkDialogOpen = signal(false);

  const initialId = props.active && props.tabId ? props.tabId : null;
  const cachedValue = signal(initialId ? tabContent(initialId) : "");
  const cachedLanguage = signal<"csv" | "markdown">(
    initialId && tabKind(initialId) === "csv" ? "csv" : "markdown",
  );
  let cachedTabId: string | null = initialId;

  keymap.bind("mod+f", () => {
    if (props.active) showSearch.set(true);
  });

  // Sync Editor buffer ONLY while active (preserving buffer on hide eliminates 1,900+ ops on Ctrl+E round-trips)
  effect(() => {
    const id = props.tabId;
    if (props.active && id) {
      cachedTabId = id;
      cachedValue.set(tabContent(id));
      cachedLanguage.set(tabKind(id) === "csv" ? "csv" : "markdown");
    } else {
      showSearch.set(false);
      searchQuery.set("");
      if (cachedTabId && !tabIds().includes(cachedTabId)) {
        cachedTabId = null;
        cachedValue.set("");
      }
    }
  });

  const currentKind = () => (props.tabId ? tabKind(props.tabId) : "markdown");
  const currentTitle = () => (props.tabId ? tabTitle(props.tabId) : "");
  const currentPath = () => (props.tabId ? tabPath(props.tabId) : null);

  const insertSnippet = (snippet: string) => {
    editorRef?.insert(snippet);
    editorRef?.focus();
  };

  const handleDrop = async (uris: string[]) => {
    if (!props.active || !props.tabId) return;
    const fs = await import("fs/promises");
    for (const uri of uris) {
      const localPath = fileUriToPath(uri);
      if (!isImageFile(localPath)) continue;
      try {
        const bytes = await fs.readFile(localPath);
        const name = localPath.split(/[\\/]/).pop() ?? "image.png";
        const ext = name.includes(".") ? `.${name.split(".").pop()}` : ".png";
        const saved = await saveImageAsset(vaultRoot(), currentPath(), bytes, ext, name);
        await refreshVault();
        insertSnippet(`\n![${name.replace(/\.[^.]+$/, "")}](${saved.markdownSrc})\n`);
        showToast("Inserted image link", { description: saved.markdownSrc, tone: "success", timeout: 2000 });
      } catch {
        // Ignore
      }
    }
  };

  return (
    <View
      class="flex-1 min-h-0 bg-background"
      onFileDrop={(e) => {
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
            onChange={showSearch.set}
            icon="search"
            label="Find"
            size="xs"
            accessibilityLabel="Find and replace"
            tooltip="Find & Replace (Ctrl+F)"
          />
          <If when={currentKind() !== "csv"}>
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

        <If when={props.tabId}>
          {(id) => <DocumentModeControls tabId={id()} />}
        </If>
      </View>

      {/* Soft Inline Find & Replace pill bar (only shown when active) */}
      <If when={showSearch()}>
        <View class="mx-4 mb-2 flex-row flex-wrap items-center gap-2 rounded-(--radius) bg-card/85 px-3 py-2">
          <Input
            variant="soft"
            value={searchQuery()}
            onChange={searchQuery.set}
            onSubmit={() => editorRef?.run("findNext")}
            leadingIcon="search"
            placeholder="Find in source…"
            accessibilityLabel="Find text"
            size="xs"
            autoFocus
            class="w-52"
          />
          <Input
            variant="soft"
            value={replaceDraft()}
            onChange={replaceDraft.set}
            placeholder="Replace with…"
            accessibilityLabel="Replace text"
            size="xs"
            class="w-44"
          />
          <IconButton
            icon="arrowUp"
            size="xs"
            accessibilityLabel="Previous match"
            onPress={() => editorRef?.run("findPrevious")}
          />
          <IconButton
            icon="arrowDown"
            size="xs"
            accessibilityLabel="Next match"
            onPress={() => editorRef?.run("findNext")}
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
          <Text class="text-xs font-mono tabular-nums text-muted-foreground">
            {searchResult().count > 0
              ? `${(searchResult().current ?? 0) + 1} / ${searchResult().count}`
              : searchQuery().trim()
                ? "0 matches"
                : ""}
          </Text>
          <IconButton
            icon="x"
            size="xs"
            accessibilityLabel="Close find bar"
            onPress={() => {
              showSearch.set(false);
              searchQuery.set("");
            }}
          />
        </View>
      </If>

      {/* Virtualized Code / Source Editor */}
      <Editor
        ref={(r) => (editorRef = r)}
        value={cachedValue()}
        language={cachedLanguage()}
        softWrap={softWrap()}
        lineNumbers
        folding
        activeLine
        fontSize={13}
        lineHeight={22}
        search={props.active && searchQuery().trim() ? { query: searchQuery() } : null}
        accessibilityLabel={`Source editor for ${currentTitle()}`}
        classes={{
          gutter: "bg-background px-3",
          lineNumber: "text-muted-foreground/50 font-mono text-xs tabular-nums",
          activeLineNumber: "text-foreground/85 font-medium",
          content: "px-5 py-3 bg-background",
          activeLine: "bg-muted/35",
          selection: "bg-primary/20",
        }}
        onChange={({ value }) => {
          if (props.active && props.tabId) {
            updateTabContent(props.tabId, value);
          }
        }}
        onSearchChange={({ result }) => searchResult.set(result)}
        onFindWithSelection={({ query }) => {
          if (props.active) {
            searchQuery.set(query);
            showSearch.set(true);
          }
        }}
        class="flex-1 min-h-0"
      />

      <If when={imageDialogOpen()}>
        <InsertImageDialog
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
