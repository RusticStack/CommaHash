import { SearchNative, type NativeSearchResult } from "commahash-native";
import { computed, effect, List, signal, Text, View, type InputRef } from "nsh";
import type { DocumentKind } from "../../lib/files";
import { openFileAt, openFileFromDisk, searchRequests, vaultAllFiles, workspaceFolders } from "../../store";
import { Button, EmptyState, Icon, IconButton, Input } from "../../ui";
import { iconForKind } from "./fileIcon";

const FILE_LIMIT = 200;

/** A row of the results: a file, or a line in it. */
interface ResultRow {
  key: string;
  path: string;
  kind: DocumentKind;
  /** The file's name and folder; null for a line. */
  file: { name: string; folder: string; count: number } | null;
  line: { number: number; before: string; matched: string; after: string } | null;
}

function toRows(result: NativeSearchResult): ResultRow[] {
  return result.files.flatMap((file) => {
    const kind = file.kind as DocumentKind;
    const folder = file.relativePath.slice(0, -file.name.length).replace(/\/$/, "");
    return [
      { key: file.path, path: file.path, kind, file: { name: file.name, folder, count: file.count }, line: null },
      ...file.lines.map((line) => ({
        key: `${file.path}:${line.line}`,
        path: file.path,
        kind,
        file: null,
        line: { number: line.line, before: line.before, matched: line.matched, after: line.after },
      })),
    ];
  });
}

const query = signal("");
const matchCase = signal(false);

/** Finds text in every document of the open folders. */
export function SearchPanel() {
  const result = signal<NativeSearchResult | null>(null);
  const error = signal<string | null>(null);
  let latest = 0;
  let field: InputRef | undefined;

  effect(() => {
    searchRequests();
    field?.focus();
  });

  effect(() => {
    const text = query();
    const exact = matchCase();
    const folders = workspaceFolders();
    vaultAllFiles(); // Files that came or went change the results.
    const request = ++latest;
    if (text.trim() === "" || folders.length === 0) {
      result.set(null);
      error.set(null);
      return;
    }
    const timer = setTimeout(() => {
      SearchNative.searchFiles(folders, text, exact, FILE_LIMIT).then(
        (found) => {
          if (request !== latest) return;
          error.set(null);
          result.set(found);
        },
        (err) => {
          if (request === latest) error.set(err instanceof Error ? err.message : String(err));
        },
      );
    }, 150);
    return () => clearTimeout(timer);
  });

  const rows = computed(() => {
    const found = result();
    return found ? toRows(found) : [];
  });

  const summary = () => {
    const found = result();
    if (!found || found.files.length === 0) return null;
    const files = `${found.files.length}${found.truncated ? "+" : ""} ${found.files.length === 1 ? "file" : "files"}`;
    return `${found.total.toLocaleString()} ${found.total === 1 ? "match" : "matches"} in ${files}`;
  };

  return (
    <View class="flex-1 min-h-0">
      <View class="flex-row items-center gap-1 px-2.5 pb-2">
        <Input
          ref={(ref) => (field = ref)}
          variant="soft"
          value={query()}
          onChange={query.set}
          leadingIcon="search"
          placeholder="Search in all files…"
          accessibilityLabel="Search in all files"
          size="xs"
          autoCorrect={false}
          testID="workspace-search"
          class="flex-1"
        />
        <IconButton
          icon="caseSensitive"
          size="xs"
          selected={matchCase()}
          accessibilityLabel="Match case"
          tooltip="Match case"
          onPress={() => matchCase.update((on) => !on)}
        />
      </View>
      <If when={error()}>
        {(message) => <Text class="px-4 pb-2 text-xs text-destructive">{message()}</Text>}
      </If>
      <If when={summary()}>
        {(text) => <Text class="px-4 pb-1.5 text-xs tabular-nums text-muted-foreground">{text()}</Text>}
      </If>
      <List
        each={rows()}
        keyExtractor={(row: ResultRow) => row.key}
        estimatedItemSize={28}
        class="flex-1 min-h-0"
        contentClass="px-2.5 pb-3"
        accessibilityLabel="Search results"
        empty={() => (
          <If when={query().trim() !== "" && result() !== null}>
            <EmptyState icon="search" title="No matches" description="No document in the open folders has this text." />
          </If>
        )}
      >
        {(row) => (
          <If
            when={row().file}
            else={
              <Button
                variant="ghost"
                size="xs"
                accessibilityLabel={`Line ${row().line?.number}: ${row().line?.before}${row().line?.matched}${row().line?.after}`}
                onPress={() => {
                  const line = row().line;
                  if (line) void openFileAt(row().path, line.number, line.matched, true);
                }}
                class="w-full justify-start pl-7 pr-2"
              >
                <Text class="min-w-0 flex-1 truncate text-xs text-muted-foreground">
                  {/* The match stays in view in a narrow sidebar. */}
                  {(row().line?.before ?? "").slice(-18)}
                  <Text class="font-semibold text-sidebar-foreground">{row().line?.matched}</Text>
                  {row().line?.after}
                </Text>
              </Button>
            }
          >
            {(file) => (
              <Button
                variant="ghost"
                size="xs"
                accessibilityLabel={`Open ${file().name}`}
                onPress={() => void openFileFromDisk(row().path)}
                class="mt-1 w-full justify-start gap-2 px-2"
              >
                <Icon name={iconForKind(row().kind)} size="xs" tone="muted-foreground" />
                <Text class="min-w-0 shrink truncate text-xs font-medium text-sidebar-foreground">{file().name}</Text>
                <Text class="min-w-0 flex-1 truncate text-xs text-muted-foreground/80">{file().folder}</Text>
                <Text class="text-xs tabular-nums text-muted-foreground">{file().count}</Text>
              </Button>
            )}
          </If>
        )}
      </List>
    </View>
  );
}
