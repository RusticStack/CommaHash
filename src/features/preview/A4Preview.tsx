import { ExportNative } from "commahash-native";
import { computed, List, signal, Text, View, type JSX } from "nsh";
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
import { a4Options } from "../export/exportTab";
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

/** A sheet of paper, shown as large as the zoom says: all that is on it grows and shrinks as one picture. */
function Sheet(props: { margin: number; marginTop: number; children: JSX.Element }) {
  const height = signal(A4_BASE_HEIGHT_PT);
  return (
    <View style={{ width: A4_BASE_WIDTH_PT * a4Zoom(), height: height() * a4Zoom() }} class="shrink-0">
      <View
        onLayout={({ bounds }) => height.set(bounds.size.height)}
        style={{
          width: A4_BASE_WIDTH_PT,
          minHeight: A4_BASE_HEIGHT_PT,
          paddingHorizontal: props.margin,
          paddingVertical: props.marginTop,
          transform: [{ scale: a4Zoom() }],
          transformOrigin: "top left",
        }}
        class="absolute left-0 top-0 justify-between rounded-(--radius-lg) border border-page-border/70 bg-page shadow-md"
      >
        {props.children}
      </View>
    </View>
  );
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
  const marginPt = () => Math.round((marginMm() / 25.4) * 72);

  const mdPages = computed<MdA4PageItem[]>(() => {
    if (kind() === "csv") return [];
    const count = tabMarkdownDoc(props.tabId).layOutA4(a4Options(props.tabId));
    return Array.from({ length: count }, (_, pageIndex) => ({ key: `md-page-${pageIndex}`, pageIndex }));
  });
  /** The text of a page, which only a note that is laid out has. */
  const mdPageSource = (pageIndex: number) =>
    pageIndex < mdPages().length ? tabMarkdownDoc(props.tabId).a4PageAt(pageIndex) ?? "" : "";

  const csvPages = computed<CsvA4PageItem[]>(() => {
    if (kind() !== "csv") return [];
    const { rowCount } = tabCsvSheet(props.tabId);
    const rows = ExportNative.csvPageRows(marginMm(), a4ShowHeader(), a4ShowFooter());
    const pages: CsvA4PageItem[] = [];
    let startIdx = 0;
    do {
      const endIdx = Math.min(rowCount, startIdx + (startIdx === 0 ? rows.first : rows.others));
      pages.push({ key: `csv-page-${startIdx + 1}`, startIdx, endIdx, startRow: startIdx + 1, pageIndex: pages.length });
      startIdx = endIdx;
    } while (startIdx < rowCount);
    return pages;
  });

  /** The sizes and columns of the table's PDF. */
  const table = computed(() => {
    if (kind() !== "csv") return null;
    const sheet = tabCsvSheet(props.tabId);
    const layout = sheet.printLayout(marginMm());
    const columns = sheet.columns();
    return {
      titleHeight: layout.titleHeight,
      headHeight: layout.headHeight,
      rowHeight: layout.rowHeight,
      cells: layout.columns.map((width) => ({ width, paddingHorizontal: 5 })),
      texts: columns.map(({ isNumeric }) => ({
        fontSize: layout.textSize,
        textAlign: isNumeric ? ("right" as const) : ("left" as const),
      })),
    };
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
          estimatedItemSize={A4_BASE_HEIGHT_PT * a4Zoom() + 32}
          class="flex-1 min-h-0"
          contentClass="items-center gap-7 px-6 py-8 pb-16"
        >
          {(item) => (
            <Sheet margin={marginPt()} marginTop={Math.max(24, Math.round(marginPt() * 0.85))}>
              <View class="gap-3">
                <If when={a4ShowHeader()}>
                  <View class="flex-row items-center justify-between border-b border-page-border/45 pb-2 mb-1">
                    <Text class="truncate text-xs text-page-muted-foreground">{title()}</Text>
                    <Text class="font-mono text-xs text-page-muted-foreground">A4 · {marginMm()} mm</Text>
                  </View>
                </If>

                <MarkdownContent
                  source={mdPageSource(item().pageIndex)}
                  docPath={docPath()}
                  isMdx={kind() === "mdx"}
                  includeFrontmatter={item().pageIndex === 0}
                  textWidth={A4_BASE_WIDTH_PT - 2 * marginPt() - 2}
                  compact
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
            </Sheet>
          )}
        </List>
      </If>

      <If when={kind() === "csv"}>
        <List
          each={csvPages()}
          keyExtractor={(p: CsvA4PageItem) => p.key}
          estimatedItemSize={A4_BASE_HEIGHT_PT * a4Zoom() + 32}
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
            <Sheet margin={marginPt()} marginTop={marginPt()}>
              <View>
                <If when={a4ShowHeader()}>
                  <View class="mb-1.5 flex-row items-center justify-between border-b border-page-border/45 pb-1">
                    <Text class="truncate text-xs font-medium text-page-foreground">
                      {title()}
                    </Text>
                    <Text class="font-mono text-xs text-page-muted-foreground">
                      Rows {page().startRow}–{Math.max(page().startRow, page().endIdx)}
                    </Text>
                  </View>
                </If>

                <If when={page().pageIndex === 0}>
                  <View style={{ height: table()?.titleHeight }} class="justify-center">
                    <Text style={{ fontSize: 20 }} class="truncate font-bold text-page-foreground">
                      {title()}
                    </Text>
                  </View>
                </If>

                <View class="border border-page-border/60">
                  <View
                    style={{ height: table()?.headHeight }}
                    class="flex-row items-center border-b border-page-border/60 bg-page-card/85"
                  >
                    <Each of={pageHeaders()} key={(_, c) => `h-${c}`}>
                      {(hdr, c) => (
                        <View style={table()?.cells[c()]}>
                          <Text style={table()?.texts[c()]} class="truncate font-semibold text-page-foreground">
                            {hdr()}
                          </Text>
                        </View>
                      )}
                    </Each>
                  </View>

                  <Each of={pageRows()} key={(_, r) => `r-${r}`}>
                    {(row) => (
                      <View
                        style={{ height: table()?.rowHeight }}
                        class="flex-row items-center border-b border-page-border/35 last:border-b-0"
                      >
                        <Each of={row()} key={(_, c) => `c-${c}`}>
                          {(cell, c) => (
                            <View style={table()?.cells[c()]}>
                              <Text style={table()?.texts[c()]} class="truncate tabular-nums text-page-foreground">
                                {cell()}
                              </Text>
                            </View>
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
            </Sheet>
            );
          }}
        </List>
      </If>
    </View>
  );
}
