import type { NativeCellMatch } from "commahash-native";
import { cleanup, computed, effect, keymap, openUrl, signal, Text, untracked, View, type InputRef, type JSX, type ViewRef } from "nsh";
import { Menu as DesktopMenu } from "nsh/desktop";
import { activeTabId, dialogOpen, onReveal, registerTabFlush } from "../../store";
import { Button, IconButton, Popover, showToast } from "../../ui";
import { bindFindKey, FindBar, ReplaceControls } from "../editor/FindBar";
import { InsertLinkDialog } from "../editor/ImageDialogs";
import { chartNumber } from "./chartRows";
import { createFormulaAssist } from "./formulaAssist";
import { FormulaBar, FormulaHints } from "./FormulaBar";
import type { OpenSheet } from "./openSheet";
import { SheetCharts } from "./SheetCharts";
import { cellMenu, hasHeader, tableRange } from "./sheetCommands";
import { parseRange, rangeName } from "./sheetGeometry";
import { SheetGrid, ZOOM_MAX, ZOOM_MIN } from "./SheetGrid";
import { SheetTabs } from "./SheetTabs";
import { SheetToolbar } from "./SheetToolbar";

const MOST_MATCHES = 5000;

/** An Excel workbook: its toolbar, the formula bar, the cells, and the tabs of its sheets. */
export function SheetEditor(props: {
  tabId: string;
  open: OpenSheet;
  /** What the app adds to the end of the toolbar. */
  trailing?: JSX.Element;
}) {
  // The workbook of a tab is another one only in another `SheetEditor`.
  const open = untracked(() => props.open);
  const tabId = untracked(() => props.tabId);
  const { book } = open;
  const showing = () => activeTabId() === tabId;
  const assist = createFormulaAssist(open);
  const cellField = signal<ViewRef | null>(null);
  const barField = signal<ViewRef | null>(null);
  const isLinking = signal(false);
  let focusCells = () => {};

  // What is being typed counts when the document is saved or left.
  registerTabFlush(tabId, () => void open.commit(), () => untracked(open.draft) !== null);
  cleanup(() => registerTabFlush(tabId, null));

  effect(() => {
    if (!showing()) return;
    setTimeout(() => !untracked(dialogOpen) && untracked(showing) && focusCells(), 0);
  });

  // While a cell has the focus it takes these keys itself. A press on the toolbar leaves the focus elsewhere.
  effect(() => {
    if (!showing()) return;
    const step = (run: () => void) => () => {
      if (!untracked(dialogOpen)) run();
    };
    const unbind = [
      keymap.bind("mod+z", step(() => open.undo()), { when: "notEditing" }),
      keymap.bind("mod+y", step(() => open.redo()), { when: "notEditing" }),
      keymap.bind("mod+shift+z", step(() => open.redo()), { when: "notEditing" }),
    ];
    return () => unbind.forEach((stop) => stop());
  });

  /* ── Find ── */

  const isFinding = signal(false);
  const query = signal("");
  const at = signal<number | null>(null);
  let findInput: InputRef | undefined;
  const found = computed((): { matches: NativeCellMatch[]; more: boolean } => {
    void open.version();
    return isFinding() && query().trim() ? book.find(query(), { limit: MOST_MATCHES }) : { matches: [], more: false };
  });
  const showMatch = (index: number) => {
    const match = untracked(found).matches[index];
    if (!match) return;
    at.set(index);
    const { sheet, row, col } = match;
    open.goTo({ sheet, range: { rowStart: row, rowEnd: row, colStart: col, colEnd: col } });
  };
  const stepMatch = (direction: 1 | -1) => {
    const count = untracked(found).matches.length;
    if (count === 0 || !open.commit()) return;
    const now = untracked(at);
    showMatch(now === null ? (direction > 0 ? 0 : count - 1) : (now + direction + count) % count);
  };
  const openFind = (text?: string) => {
    if (text !== undefined) query.set(text);
    at.set(null);
    isFinding.set(true);
    setTimeout(() => findInput?.focus(), 0);
  };
  const closeFind = () => {
    isFinding.set(false);
    focusCells();
  };
  const replace = (text: string) => {
    const index = untracked(at);
    const match = index === null ? undefined : untracked(found).matches[index];
    if (!match) return stepMatch(1);
    open.act(() => book.replace(match.sheet, match.row, match.col, untracked(query), text));
    // The next match took the place of the one that was replaced.
    const count = untracked(found).matches.length;
    if (count > 0) showMatch(Math.min(index!, count - 1));
    else at.set(null);
  };
  const replaceAll = (text: string) => {
    const done = open.act(() => book.replaceAll(untracked(query), text));
    if (!done) return;
    at.set(null);
    showToast(`Replaced in ${done.changed} ${done.changed === 1 ? "cell" : "cells"}`, {
      description: done.skipped > 0 ? `${done.skipped} stayed as they were: their formulas would not work with it.` : undefined,
    });
  };
  bindFindKey(showing, () => openFind());

  onReveal(tabId, showing, (place) => {
    const cells = book.placeOfLine(place.line, place.text);
    if (cells) open.goTo(cells);
    if (place.find) openFind(place.text);
  });

  /* ── What is put into the sheet ── */

  const insertChart = () => {
    if (!open.commit()) return;
    const range = tableRange(open);
    const view = untracked(open.columns);
    const id = open.change((_, sheet) =>
      book.addChart(sheet, {
        kind: "column",
        range: rangeName(range),
        hasHeader: hasHeader(open, range) || range.rowStart === range.rowEnd ? undefined : false,
        row: range.rowStart,
        col: range.colEnd + 2,
        width: 480,
        height: 288,
      }),
    );
    if (id === undefined) return;
    // Beside the cells it shows, where the user sees it.
    const zoom = untracked(open.zoom);
    const right = view.startOf(range.colEnd + 2) + 480 * zoom;
    const { x, y } = untracked(() => open.scroll());
    const width = untracked(gridWidth);
    if (width > 0 && right - x > width) open.scrollTo(right - width, y);
  };
  const gridWidth = signal(0);

  const applyLink = ({ href, label }: { href: string; label?: string }) => {
    // Cells of this workbook are named as formulas name them.
    const isPlace = parseRange(href) !== null || /^[^:/]+![$A-Za-z]+[$\d]+/.test(href);
    open.act((_, sheet) => {
      const { row, col } = untracked(() => open.selection()).active;
      if (label || book.cell(sheet, row, col).kind === "empty") book.setCell(sheet, row, col, label ?? href);
      book.setLink(sheet, row, col, isPlace ? `#${href}` : href);
    });
    focusCells();
  };
  const followLink = (link: string) => {
    if (!link.startsWith("#")) return void openUrl(link);
    const [place] = book.references(untracked(open.sheetId), 0, 0, `=${link.slice(1)}`);
    if (place) open.goTo(place);
    else showToast("The place this link leads to is gone", { tone: "warning" });
  };

  /* ── The line about the selection ── */

  const summary = computed(() => {
    void open.version();
    const { range } = open.selection();
    if (range.rowStart === range.rowEnd && range.colStart === range.colEnd) return null;
    const all = book.summary(open.sheetId(), range);
    return all.count > 1 ? all : null;
  });
  const notes = open.notes();
  const stepZoom = (direction: 1 | -1) =>
    open.zoom.update((zoom) => Math.round(Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, zoom + direction * 0.1)) * 10) / 10);

  return (
    <View testID="sheet-editor" class="min-h-0 flex-1 bg-background" onLayout={({ bounds }) => gridWidth.set(bounds.size.width)}>
      <SheetToolbar
        open={open}
        onFocusCells={() => focusCells()}
        onInsertChart={insertChart}
        onInsertLink={() => isLinking.set(true)}
        isFinding={isFinding()}
        onFind={(on) => (on ? openFind() : closeFind())}
        trailing={props.trailing}
      />
      <FormulaBar open={open} assist={assist} onFocusCells={() => focusCells()} viewRef={barField.set} />
      <If when={isFinding()}>
        <FindBar
          ref={(input) => (findInput = input)}
          query={query()}
          onQueryChange={(text) => {
            query.set(text);
            at.set(null);
          }}
          placeholder="Find in workbook…"
          count={found().matches.length}
          current={at()}
          onNext={() => stepMatch(1)}
          onPrevious={() => stepMatch(-1)}
          onClose={closeFind}
        >
          <ReplaceControls disabled={found().matches.length === 0} onReplace={replace} onReplaceAll={replaceAll} />
        </FindBar>
      </If>
      <SheetGrid
        open={open}
        onReady={(focus) => (focusCells = focus)}
        onMenu={(place) => void DesktopMenu.popup(cellMenu(open, { onLink: () => isLinking.set(true), onChart: insertChart }), place)}
        onFind={() => openFind()}
        onComplete={() => assist.complete()}
        onSuggestion={(direction) => assist.step(direction)}
        fieldRef={cellField.set}
      >
        {(view) => <SheetCharts open={open} view={view()} onFocusCells={() => focusCells()} />}
      </SheetGrid>
      <If when={open.draft()?.text.startsWith("=")}>
        <FormulaHints
          assist={assist}
          anchor={open.draft()?.place === "bar" ? barField() : cellField()}
          onPicked={() => focusCells()}
        />
      </If>
      <View class="h-8 flex-row items-center gap-3 px-3">
        <SheetTabs open={open} onFocusCells={() => focusCells()} />
        <View class="flex-1" />
        <If when={notes}>
          {(text) => (
            <Popover
              placement="top"
              trigger={<Button variant="ghost" size="xs" icon="info" label="Not shown here" accessibilityLabel="What this file has that is not shown" />}
            >
              <Text class="max-w-80 text-xs text-popover-foreground">{text()}</Text>
            </Popover>
          )}
        </If>
        <If when={open.activeCell().link}>
          {(link) => (
            <Button
              variant="ghost"
              size="xs"
              icon="externalLink"
              accessibilityLabel={`Open ${link()}`}
              onPress={() => followLink(link())}
              class="min-w-0 max-w-60 shrink"
            >
              <Text class="min-w-0 shrink truncate text-xs text-muted-foreground">{link().replace(/^#/, "")}</Text>
            </Button>
          )}
        </If>
        <If when={open.activeCell().comment}>
          {(comment) => (
            <Popover placement="top" trigger={<Button variant="ghost" size="xs" icon="info" label="Comment" />}>
              <Text class="max-w-80 text-xs text-popover-foreground">{comment()}</Text>
            </Popover>
          )}
        </If>
        <If when={summary()}>
          {(all) => (
            <Text testID="sheet-summary" class="text-xs tabular-nums text-muted-foreground">
              {[
                all().numbers > 0 && `Sum ${chartNumber(all().sum)}`,
                all().average != null && `Average ${chartNumber(all().average!)}`,
                `Count ${all().count}`,
              ]
                .filter(Boolean)
                .join("   ")}
            </Text>
          )}
        </If>
        <View class="flex-row items-center">
          <IconButton icon="zoomOut" size="xs" accessibilityLabel="Zoom out" tooltip="Zoom out" disabled={open.zoom() <= ZOOM_MIN} onPress={() => stepZoom(-1)} />
          <Text class="w-10 text-center text-xs tabular-nums text-muted-foreground">{Math.round(open.zoom() * 100)}%</Text>
          <IconButton icon="zoomIn" size="xs" accessibilityLabel="Zoom in" tooltip="Zoom in" disabled={open.zoom() >= ZOOM_MAX} onPress={() => stepZoom(1)} />
        </View>
      </View>
      <If when={isLinking()}>
        <InsertLinkDialog
          isOffice
          open={isLinking()}
          initialHref={open.activeCell().link?.replace(/^#/, "") ?? undefined}
          onOpenChange={(isOpen) => {
            isLinking.set(isOpen);
            if (!isOpen) focusCells();
          }}
          onInsert={applyLink}
        />
      </If>
    </View>
  );
}
