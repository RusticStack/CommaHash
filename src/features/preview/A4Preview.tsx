import { computed, List, Text, View } from "nsh";
import {
  A4_MARGIN_MM,
  a4IncludeFrontmatter,
  a4MarginPreset,
  a4ShowFooter,
  a4ShowHeader,
  a4Zoom,
  openExportDialog,
  setA4IncludeFrontmatter,
  setA4MarginPreset,
  setA4ShowFooter,
  setA4ShowHeader,
  setA4Zoom,
  tabCsvSheet,
  tabKind,
  tabMarkdownDoc,
  tabPath,
  tabTitle,
  type A4MarginPreset,
} from "../../store";
import {
  Badge,
  Button,
  IconButton,
  Select,
  Toggle,
} from "../../ui";
import { DocumentModeControls } from "../shell/DocumentWorkspace";
import { MarkdownContent } from "./MarkdownDocumentView";

const A4_BASE_WIDTH_PT = 595;
const A4_BASE_HEIGHT_PT = 842;

interface MdA4PageItem {
  key: string;
  pageIndex: number;
}

interface CsvA4PageItem {
  key: string;
  startIdx: number;
  endIdx: number;
  startRow: number;
  pageIndex: number;
}

/**
 * Virtualized A4 Page Preview mode (210 × 297 mm) for both Markdown/MDX and CSV documents.
 * Uses `<List>` virtualization so multi-hundred-page documents and large CSVs mount only visible sheets.
 */
export function A4Preview(props: { tabId: string }) {
  const kind = () => tabKind(props.tabId);
  const title = () => tabTitle(props.tabId);
  const docPath = () => tabPath(props.tabId);

  const marginMm = () => A4_MARGIN_MM[a4MarginPreset()];
  const marginPt = () => Math.round((marginMm() / 25.4) * 72 * a4Zoom());
  const sheetWidth = () => Math.round(A4_BASE_WIDTH_PT * a4Zoom());
  const sheetMinHeight = () => Math.round(A4_BASE_HEIGHT_PT * a4Zoom());

  const mdPages = computed<MdA4PageItem[]>(() => {
    if (kind() === "csv") return [];
    const count = tabMarkdownDoc(props.tabId).a4PageCount(marginMm(), a4IncludeFrontmatter());
    // Store only lightweight page index stubs (zero eager 800-page Markdown string marshaling!)
    const stubs = new Array<MdA4PageItem>(count);
    for (let pageIndex = 0; pageIndex < count; pageIndex++) {
      stubs[pageIndex] = { key: `md-page-${pageIndex}`, pageIndex };
    }
    return stubs;
  });

  const csvPages = computed<CsvA4PageItem[]>(() => {
    if (kind() !== "csv") return [];
    const sheet = tabCsvSheet(props.tabId);
    const rowsPerPage = a4MarginPreset() === "narrow" ? 28 : a4MarginPreset() === "wide" ? 18 : 22;
    const rowLen = sheet.rowCount;
    const total = Math.max(1, rowLen);
    const pageCount = Math.ceil(total / rowsPerPage);
    // Store only lightweight page bounds (zero eager row materialization across 2,000+ pages!)
    const chunks = new Array<CsvA4PageItem>(pageCount);
    for (let p = 0; p < pageCount; p++) {
      const startIdx = p * rowsPerPage;
      chunks[p] = {
        key: `csv-page-${startIdx + 1}`,
        startIdx,
        endIdx: Math.min(rowLen, startIdx + rowsPerPage),
        startRow: startIdx + 1,
        pageIndex: p,
      };
    }
    return chunks;
  });

  const totalPages = () =>
    kind() === "csv" ? Math.max(1, csvPages().length) : Math.max(1, mdPages().length);

  return (
    <View class="flex-1 min-h-0 bg-page-desk">
      {/* Single Unified Top Context Bar */}
      <View class="flex-row flex-wrap items-center justify-between gap-2 bg-background px-4 py-1.5">
        <View class="flex-row flex-wrap items-center gap-1.5">
          <Select
            accessibilityLabel="Page margins"
            size="xs"
            value={a4MarginPreset()}
            onChange={(v) => {
              if (v === "narrow" || v === "standard" || v === "wide") {
                setA4MarginPreset(v as A4MarginPreset);
              }
            }}
            items={[
              { value: "narrow", label: "15 mm" },
              { value: "standard", label: "25 mm" },
              { value: "wide", label: "32 mm" },
            ]}
            class="w-24"
          />

          <Toggle
            pressed={a4ShowHeader()}
            onChange={setA4ShowHeader}
            label="Header"
            size="xs"
            accessibilityLabel="Show running header"
          />
          <Toggle
            pressed={a4ShowFooter()}
            onChange={setA4ShowFooter}
            label="Page #"
            size="xs"
            accessibilityLabel="Show page numbers"
          />
          <If when={kind() !== "csv"}>
            <Toggle
              pressed={a4IncludeFrontmatter()}
              onChange={setA4IncludeFrontmatter}
              label="Properties"
              size="xs"
              accessibilityLabel="Include frontmatter properties"
            />
          </If>

          <View class="flex-row items-center gap-0.5 pl-1">
            <IconButton
              icon="zoomOut"
              size="xs"
              accessibilityLabel="Zoom out A4 preview"
              onPress={() => setA4Zoom(a4Zoom() - 0.1)}
            />
            <Text class="w-10 text-center font-mono text-xs tabular-nums text-muted-foreground">
              {`${Math.round(a4Zoom() * 100)}%`}
            </Text>
            <IconButton
              icon="zoomIn"
              size="xs"
              accessibilityLabel="Zoom in A4 preview"
              onPress={() => setA4Zoom(a4Zoom() + 0.1)}
            />
          </View>

          <Badge
            label={`${totalPages()} ${totalPages() === 1 ? "page" : "pages"}`}
            tone="neutral"
            mono
          />
        </View>

        <View class="flex-row items-center gap-1.5">
          <Button
            variant="secondary"
            size="xs"
            icon="fileOutput"
            label="DOCX"
            onPress={() => openExportDialog("docx")}
          />
          <Button
            variant="primary"
            size="xs"
            icon="printer"
            label="PDF"
            testID="a4-export-pdf-btn"
            onPress={() => openExportDialog("pdf")}
          />
          <DocumentModeControls tabId={props.tabId} hideExport />
        </View>
      </View>

      {/* Virtualized Paginated A4 Sheets — mounts ONLY the visible sheets */}
      <If when={kind() !== "csv"}>
        <List
          each={mdPages()}
          keyExtractor={(p: MdA4PageItem) => p.key}
          estimatedItemSize={A4_BASE_HEIGHT_PT + 32}
          class="flex-1 min-h-0"
          contentClass="items-center gap-7 px-6 py-8 pb-16"
        >
          {(item) => (
            <View
              style={{
                width: sheetWidth(),
                minHeight: sheetMinHeight(),
                paddingHorizontal: marginPt(),
                paddingVertical: Math.max(24, Math.round(marginPt() * 0.85)),
              }}
              class="justify-between rounded-(--radius-lg) border border-page-border/70 bg-page shadow-md"
            >
              <View class="gap-3">
                <If when={a4ShowHeader()}>
                  <View class="flex-row items-center justify-between border-b border-page-border/45 pb-2 mb-1">
                    <Text class="truncate text-xs text-page-muted-foreground">{title()}</Text>
                    <Text class="font-mono text-xs text-page-muted-foreground">A4 · {marginMm()} mm</Text>
                  </View>
                </If>

                <MarkdownContent
                  source={
                    tabMarkdownDoc(props.tabId).a4PageAt(
                      marginMm(),
                      a4IncludeFrontmatter(),
                      item().pageIndex,
                    ) ?? ""
                  }
                  docPath={docPath()}
                  isMdx={kind() === "mdx"}
                  compact
                  includeFrontmatter={item().pageIndex === 0 && a4IncludeFrontmatter()}
                />
              </View>

              <If when={a4ShowFooter()}>
                <View class="mt-6 flex-row items-center justify-between border-t border-page-border/45 pt-2">
                  <Text class="text-xs text-page-muted-foreground">CommaHash</Text>
                  <Text class="font-mono text-xs tabular-nums text-page-muted-foreground">
                    Page {item().pageIndex + 1} of {totalPages()}
                  </Text>
                </View>
              </If>
            </View>
          )}
        </List>
      </If>

      <If when={kind() === "csv"}>
        <List
          each={csvPages()}
          keyExtractor={(p: CsvA4PageItem) => p.key}
          estimatedItemSize={A4_BASE_HEIGHT_PT + 32}
          class="flex-1 min-h-0"
          contentClass="items-center gap-7 px-6 py-8 pb-16"
        >
          {(page) => {
            const pageHeaders = () => tabCsvSheet(props.tabId).headers();
            const pageRows = () => {
              const p = page();
              return tabCsvSheet(props.tabId).rawRowsRange(p.startIdx, p.endIdx);
            };
            return (
            <View
              style={{
                width: sheetWidth(),
                minHeight: sheetMinHeight(),
                paddingHorizontal: Math.max(20, Math.round(marginPt() * 0.75)),
                paddingVertical: Math.max(24, Math.round(marginPt() * 0.85)),
              }}
              class="justify-between rounded-(--radius-lg) border border-page-border/70 bg-page shadow-md"
            >
              <View class="gap-3">
                <If when={a4ShowHeader()}>
                  <View class="flex-row items-center justify-between border-b border-page-border/45 pb-2">
                    <Text class="truncate text-xs font-medium text-page-foreground">
                      {title()}
                    </Text>
                    <Text class="font-mono text-xs text-page-muted-foreground">
                      Rows {page().startRow}–{Math.max(page().startRow, page().endIdx)}
                    </Text>
                  </View>
                </If>

                <View class="rounded-(--radius) bg-page-card/45 overflow-hidden">
                  <View class="flex-row bg-page-card/85 border-b border-page-border/50">
                    <Each of={pageHeaders()} key={(_, c) => `h-${c}`}>
                      {(hdr) => (
                        <Text class="flex-1 min-w-0 truncate px-2.5 py-2 text-xs font-medium text-page-muted-foreground">
                          {hdr()}
                        </Text>
                      )}
                    </Each>
                  </View>

                  <Each of={pageRows()} key={(_, r) => `r-${r}`}>
                    {(row) => (
                      <View class="flex-row border-b border-page-border/35 last:border-b-0 bg-page">
                        <Each of={row()} key={(_, c) => `c-${c}`}>
                          {(cell) => (
                            <Text class="flex-1 min-w-0 truncate px-2.5 py-2 text-xs tabular-nums text-page-foreground">
                              {cell()}
                            </Text>
                          )}
                        </Each>
                      </View>
                    )}
                  </Each>
                </View>
              </View>

              <If when={a4ShowFooter()}>
                <View class="mt-6 flex-row items-center justify-between border-t border-page-border/45 pt-2">
                  <Text class="text-xs text-page-muted-foreground">CommaHash · Tabular Sheet</Text>
                  <Text class="font-mono text-xs tabular-nums text-page-muted-foreground">
                    Page {page().pageIndex + 1} of {totalPages()}
                  </Text>
                </View>
              </If>
            </View>
            );
          }}
        </List>
      </If>
    </View>
  );
}
