import { computed, Scroll, Text, View } from "nsh";
import { parseCsv } from "../../lib/csv";
import { paginateMarkdownForA4 } from "../../lib/obsidian";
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
  type A4MarginPreset,
  type DocumentTab,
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

/**
 * Calm A4 Page Preview mode (210 × 297 mm) for both Markdown/MDX and CSV documents.
 * Uses ONE unified top bar over a soft neutral studio desk backdrop.
 */
export function A4Preview(props: { tab: DocumentTab }) {
  const marginMm = () => A4_MARGIN_MM[a4MarginPreset()];
  const marginPt = () => Math.round((marginMm() / 25.4) * 72 * a4Zoom());
  const sheetWidth = () => Math.round(A4_BASE_WIDTH_PT * a4Zoom());
  const sheetMinHeight = () => Math.round(A4_BASE_HEIGHT_PT * a4Zoom());

  const mdPages = computed(() => {
    if (props.tab.kind === "csv") return [];
    return paginateMarkdownForA4(props.tab.content, {
      marginMm: marginMm(),
      includeFrontmatter: a4IncludeFrontmatter(),
    });
  });

  const csvPages = computed(() => {
    if (props.tab.kind !== "csv") return [];
    const parsed = parseCsv(props.tab.content, undefined, props.tab.path);
    const rowsPerPage = a4MarginPreset() === "narrow" ? 28 : a4MarginPreset() === "wide" ? 18 : 22;
    const chunks: { headers: string[]; rows: string[][]; startRow: number }[] = [];
    for (let i = 0; i < Math.max(1, parsed.rows.length); i += rowsPerPage) {
      chunks.push({
        headers: parsed.headers,
        rows: parsed.rows.slice(i, i + rowsPerPage),
        startRow: i + 1,
      });
    }
    return chunks;
  });

  const totalPages = () =>
    props.tab.kind === "csv" ? Math.max(1, csvPages().length) : Math.max(1, mdPages().length);

  return (
    <View class="flex-1 min-h-0 bg-paper-desk">
      {/* Single Unified Top Context Bar */}
      <View class="flex-row flex-wrap items-center justify-between gap-2 bg-background px-4 py-2">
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
          <If when={props.tab.kind !== "csv"}>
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
          <DocumentModeControls tab={props.tab} hideExport />
        </View>
      </View>

      {/* Paginated A4 Sheets Scroll Area */}
      <Scroll class="flex-1 min-h-0" contentClass="items-center gap-7 px-6 py-8 pb-16">
        <If when={props.tab.kind !== "csv"}>
          <Each of={mdPages()} key={(_, idx) => `md-page-${idx}`}>
            {(pageMd, idx) => (
              <View
                style={{
                  width: sheetWidth(),
                  minHeight: sheetMinHeight(),
                  paddingHorizontal: marginPt(),
                  paddingVertical: Math.max(24, Math.round(marginPt() * 0.85)),
                }}
                class="justify-between rounded-(--radius-lg) border border-paper-border/70 bg-paper shadow-md"
              >
                <View class="gap-3">
                  <If when={a4ShowHeader()}>
                    <View class="flex-row items-center justify-between border-b border-border/45 pb-2 mb-1">
                      <Text class="truncate text-xs text-paper-muted">{props.tab.title}</Text>
                      <Text class="font-mono text-xs text-paper-muted">A4 · {marginMm()} mm</Text>
                    </View>
                  </If>

                  <MarkdownContent
                    source={pageMd()}
                    docPath={props.tab.path}
                    isMdx={props.tab.kind === "mdx"}
                    compact
                    includeFrontmatter={idx() === 0 && a4IncludeFrontmatter()}
                  />
                </View>

                <If when={a4ShowFooter()}>
                  <View class="mt-6 flex-row items-center justify-between border-t border-border/45 pt-2">
                    <Text class="text-xs text-paper-muted">CommaHash</Text>
                    <Text class="font-mono text-xs tabular-nums text-paper-muted">
                      Page {idx() + 1} of {totalPages()}
                    </Text>
                  </View>
                </If>
              </View>
            )}
          </Each>
        </If>

        <If when={props.tab.kind === "csv"}>
          <Each of={csvPages()} key={(p) => `csv-page-${p.startRow}`}>
            {(page, idx) => (
              <View
                style={{
                  width: sheetWidth(),
                  minHeight: sheetMinHeight(),
                  paddingHorizontal: Math.max(20, Math.round(marginPt() * 0.75)),
                  paddingVertical: Math.max(24, Math.round(marginPt() * 0.85)),
                }}
                class="justify-between rounded-(--radius-lg) border border-paper-border/70 bg-paper shadow-md"
              >
                <View class="gap-3">
                  <If when={a4ShowHeader()}>
                    <View class="flex-row items-center justify-between border-b border-border/45 pb-2">
                      <Text class="truncate text-xs font-medium text-paper-foreground">
                        {props.tab.title}
                      </Text>
                      <Text class="font-mono text-xs text-paper-muted">
                        Rows {page().startRow}–{page().startRow + Math.max(0, page().rows.length - 1)}
                      </Text>
                    </View>
                  </If>

                  <View class="rounded-(--radius) bg-card/45 overflow-hidden">
                    <View class="flex-row bg-card/85 border-b border-border/50">
                      <Each of={page().headers} key={(_, c) => `h-${c}`}>
                        {(hdr) => (
                          <View class="flex-1 min-w-0 px-2.5 py-2">
                            <Text class="truncate text-xs font-medium text-muted-foreground">
                              {hdr()}
                            </Text>
                          </View>
                        )}
                      </Each>
                    </View>

                    <Each of={page().rows} key={(_, r) => `r-${page().startRow + r}`}>
                      {(row) => (
                        <View class="flex-row border-b border-border/35 last:border-b-0 bg-paper">
                          <Each of={row()} key={(_, c) => `c-${c}`}>
                            {(cell) => (
                              <View class="flex-1 min-w-0 px-2.5 py-2">
                                <Text class="truncate text-xs tabular-nums text-paper-foreground">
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
                  <View class="mt-6 flex-row items-center justify-between border-t border-border/45 pt-2">
                    <Text class="text-xs text-paper-muted">CommaHash · Tabular Sheet</Text>
                    <Text class="font-mono text-xs tabular-nums text-paper-muted">
                      Page {idx() + 1} of {totalPages()}
                    </Text>
                  </View>
                </If>
              </View>
            )}
          </Each>
        </If>
      </Scroll>
    </View>
  );
}
