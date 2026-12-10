import { keymap, signal, Text, View } from "nsh";
import { Editor, type EditorRef, type EditorSearchResult } from "nsh/base";
import { fileUriToPath, isImageFile } from "../../lib/files";
import { saveImageAsset } from "../../lib/vaultFs";
import { refreshVault, updateTabContent, vaultRoot, type DocumentTab } from "../../store";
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

/** Native virtualized syntax-highlighted Source Editor with a single lightweight context bar. */
export function SourceEditor(props: { tab: DocumentTab }) {
  let editorRef: EditorRef | undefined;
  const softWrap = signal(true);
  const showSearch = signal(false);
  const searchQuery = signal("");
  const replaceDraft = signal("");
  const searchResult = signal<EditorSearchResult>({ count: 0, current: null });
  const imageDialogOpen = signal(false);
  const linkDialogOpen = signal(false);

  keymap.bind("mod+f", () => {
    showSearch.set(true);
  });

  const language = () => {
    if (props.tab.kind === "csv") return "csv";
    return "markdown";
  };

  const insertSnippet = (snippet: string) => {
    editorRef?.insert(snippet);
    editorRef?.focus();
  };

  const handleDrop = async (uris: string[]) => {
    const fs = await import("fs/promises");
    for (const uri of uris) {
      const localPath = fileUriToPath(uri);
      if (!isImageFile(localPath)) continue;
      try {
        const bytes = await fs.readFile(localPath);
        const name = localPath.split(/[\\/]/).pop() ?? "image.png";
        const ext = name.includes(".") ? `.${name.split(".").pop()}` : ".png";
        const saved = await saveImageAsset(vaultRoot(), props.tab.path, bytes, ext, name);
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
          <If when={props.tab.kind !== "csv"}>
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

        <DocumentModeControls tab={props.tab} />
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
        value={props.tab.content}
        language={language()}
        softWrap={softWrap()}
        lineNumbers
        folding
        activeLine
        fontSize={13}
        lineHeight={22}
        search={searchQuery().trim() ? { query: searchQuery() } : null}
        accessibilityLabel={`Source editor for ${props.tab.title}`}
        classes={{
          gutter: "bg-background px-3",
          lineNumber: "text-muted-foreground/50 font-mono text-xs tabular-nums",
          activeLineNumber: "text-foreground/85 font-medium",
          content: "px-5 py-3 bg-background",
          activeLine: "bg-muted/35",
          selection: "bg-primary/20",
        }}
        onChange={({ value }) => updateTabContent(props.tab.id, value)}
        onSearchChange={({ result }) => searchResult.set(result)}
        onFindWithSelection={({ query }) => {
          searchQuery.set(query);
          showSearch.set(true);
        }}
        class="flex-1 min-h-0"
      />

      <InsertImageDialog
        open={imageDialogOpen()}
        onOpenChange={imageDialogOpen.set}
        onInsert={(img) => {
          const alt = img.width ? `${img.alt}|${img.width}` : img.alt;
          insertSnippet(`![${alt}](${img.src})`);
        }}
      />

      <InsertLinkDialog
        open={linkDialogOpen()}
        onOpenChange={linkDialogOpen.set}
        onInsert={(link) => insertSnippet(`[${link.label ?? link.href}](${link.href})`)}
      />
    </View>
  );
}
