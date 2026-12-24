import type { NativeWordPage } from "commahash-native";
import { cleanup, computed, effect, Scroll, signal, Text, untracked, View } from "nsh";
import {
  RichEditor,
  type RichEditorPastedFiles,
  type RichEditorRef,
  type RichEditorSession,
  type RichNodeJSON,
} from "nsh/base";
import { sizeOf } from "./docWalk";
import { pageAt, paginate, type FlowBlock, type PageBox, type Pagination } from "./paginate";
import { SCREEN_PER_PRINT, wordDecorations, type WordStyles } from "./wordLook";
import { WORD_LOOK } from "./wordSchema";

/** The desk that shows between two pages, in points of the screen. */
const DESK_GAP = 20;
/** With more blocks than this the editor lays out only those near the window, so there is no telling where pages end. */
const MOST_ON_PAGES = 300;

interface Block {
  from: number;
  to: number;
  startsPage: boolean;
}

/** The blocks of the document itself, and where each is. A page break belongs to the page it ends. */
function topBlocks(doc: RichNodeJSON): Block[] {
  let at = 0;
  let afterBreak = false;
  return (doc.content ?? []).map((node) => {
    const block = { from: at, to: at + sizeOf(node), startsPage: afterBreak || node.attrs?.pageBreakBefore === true };
    at = block.to;
    afterBreak = node.type === "pageBreak";
    return block;
  });
}

/**
 * A Word document on its pages, edited in place. The text is one flow: what starts a page is moved down by a margin
 * of its own, and strips of the desk lie over the room this makes between two pages. A very long document is one page
 * without an end.
 */
export function WordPages(props: {
  ref?: (ref: RichEditorRef) => void;
  session: RichEditorSession;
  styles: WordStyles;
  page: NativeWordPage;
  zoom: number;
  title: string;
  /** Which page shows; none when the document is too long for pages. */
  onPageChange?: (page: { current: number; total: number } | null) => void;
  onPasteFiles?: (files: RichEditorPastedFiles) => void;
}) {
  const scaled = (points: number) => points * SCREEN_PER_PRINT;
  const width = () => scaled(props.page.widthPt);
  const margins = computed(() => ({
    top: scaled(props.page.marginTop),
    right: scaled(props.page.marginRight),
    bottom: scaled(props.page.marginBottom),
    left: scaled(props.page.marginLeft),
  }));
  const textHeight = () => scaled(props.page.heightPt) - margins().top - margins().bottom;
  const gap = () => margins().bottom + DESK_GAP + margins().top;

  /** How tall the desk is on the screen. */
  const viewport = signal(0);
  const layout = signal<Pagination>({ shifts: [], pages: [{ top: 0, height: untracked(textHeight) }] });
  const hasPages = signal(true);
  /** How far the document is scrolled, and how much of it shows. */
  const seen = signal({ offset: 0, height: 0 });
  /** How tall all of the text is. */
  let flowHeight = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let closed = false;

  /** The looks of the paragraphs, with the room above those that start a page added to their own. */
  const draw = () => {
    const { session, styles } = props;
    const doc = session.doc;
    const { shifts } = untracked(layout);
    const rooms = new Map<number, number>();
    topBlocks(doc).forEach((block, i) => shifts[i] && rooms.set(block.from, shifts[i]));
    session.setDecorations(WORD_LOOK, wordDecorations(doc, styles, rooms));
  };

  /** Lays the blocks on pages by how they lie now, without the room added before; nothing before all are laid out. */
  const onPages = (blocks: Block[]): Pagination | null => {
    const { shifts } = untracked(layout);
    let added = 0;
    const flow: FlowBlock[] = [];
    for (const [i, block] of blocks.entries()) {
      const box = props.session.nodeRect(block.from) as { y: number; height: number } | null;
      if (!box) return null;
      added += shifts[i] ?? 0;
      // The editor measures from the edge of the paper, a page counts from its text.
      const top = box.y - margins().top - added;
      flow.push({ top, bottom: top + box.height, startsPage: block.startsPage });
    }
    return paginate(flow, textHeight(), gap());
  };
  const measure = () => {
    timer = null;
    if (closed) return;
    const blocks = topBlocks(props.session.doc);
    const fits = blocks.length <= MOST_ON_PAGES;
    const next = fits ? onPages(blocks) : { shifts: [], pages: [{ top: 0, height: Math.max(textHeight(), flowHeight) }] };
    if (!next) return;
    hasPages.set(fits);
    const before = untracked(layout);
    if (JSON.stringify(next) === JSON.stringify(before)) return;
    layout.set(next);
    if (JSON.stringify(next.shifts) !== JSON.stringify(before.shifts)) draw();
  };
  const measureSoon = () => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(measure, 80);
  };

  const stop = untracked(() => props.session).on("update", () => {
    draw();
    measureSoon();
  });
  effect(() => {
    void [props.styles, props.page];
    untracked(draw);
    measureSoon();
  });
  cleanup(() => {
    closed = true;
    stop();
    if (timer) clearTimeout(timer);
  });

  effect(() => {
    const { pages } = layout();
    const { offset, height } = seen();
    const current = pageAt(pages, offset + height / 2 - margins().top) + 1;
    const page = hasPages() ? { current, total: pages.length } : null;
    untracked(() => props.onPageChange?.(page));
  });

  /** Where the paper of a page begins and ends. */
  const paperTop = (page: PageBox) => page.top;
  const paperEnd = (page: PageBox) => margins().top + page.top + page.height + margins().bottom;
  const last = () => layout().pages[layout().pages.length - 1];

  return (
    <View onLayout={({ bounds }) => viewport.set(bounds.size.height)} class="min-h-0 flex-1 overflow-hidden bg-page-desk">
      {/* Up and down the editor scrolls itself; a page wider than the desk moves sideways here. */}
      <Scroll horizontal class="flex-1" contentClass="min-w-full items-center">
        <View testID="word-paper" style={{ width: width() * props.zoom, height: viewport() }} class="shrink-0">
          {/* The whole page is scaled, as a picture of it: lines break in the same places at every zoom. */}
          <View
            style={{
              width: width(),
              height: viewport() / props.zoom,
              transform: [{ scale: props.zoom }],
              transformOrigin: "top left",
            }}
          >
            <RichEditor
              ref={(ref) => props.ref?.(ref)}
              editor={props.session}
              autoCorrect
              autoCapitalize="sentences"
              accessibilityLabel={`Document ${props.title}`}
              onContentSizeChange={({ contentSize }) => {
                flowHeight = contentSize.height;
                measureSoon();
              }}
              onPasteFiles={({ paste }) => props.onPasteFiles?.(paste)}
              onScroll={({ offset, size }) => seen.set({ offset: offset.y, height: size.height })}
              contentLayer={
                <>
                  <Each of={layout().pages.slice(0, -1)} key={(_: PageBox, i: number) => i}>
                    {(page) => <View style={{ top: paperEnd(page()), height: DESK_GAP }} class="absolute inset-x-0 bg-page-desk" />}
                  </Each>
                  <Each of={layout().pages} key={(_: PageBox, i: number) => i}>
                    {(page, i) => (
                      <>
                        <View
                          style={{ top: paperTop(page()), height: margins().top, left: margins().left, right: margins().right }}
                          class="absolute justify-center"
                        >
                          <Text class="text-xs text-page-muted-foreground">
                            {props.page.headerText}
                          </Text>
                        </View>
                        <View
                          style={{ top: paperEnd(page()) - margins().bottom, height: margins().bottom, left: margins().left, right: margins().right }}
                          class="absolute flex-row items-center justify-between gap-4"
                        >
                          <Text class="text-xs shrink text-page-muted-foreground">
                            {props.page.footerText}
                          </Text>
                          <Text class="text-xs text-page-muted-foreground">
                            {props.page.pageNumbers ? String(i() + 1) : ""}
                          </Text>
                        </View>
                      </>
                    )}
                  </Each>
                </>
              }
              styles={{
                root: { width: width() },
                content: {
                  paddingTop: margins().top,
                  // A table is often as wide as the text, and its left line comes on top of that.
                  paddingRight: Math.max(0, margins().right - 1),
                  paddingBottom: margins().bottom,
                  paddingLeft: margins().left,
                  // The last page is as tall as the others, however little is on it.
                  minHeight: margins().top + last().top + Math.max(last().height, textHeight()) + margins().bottom,
                },
              }}
              classes={{
                root: "flex-1",
                content: "bg-page",
                caret: "bg-page-foreground",
                selection: "bg-page-primary/25",
                bulletMarker: "text-page-foreground",
                orderedMarker: "text-page-foreground",
                nodes: {
                  paragraph: "text-page-foreground",
                  heading: "text-page-foreground",
                  // Each line belongs to one cell, and the left and top ones to the table.
                  table: "border-l border-t border-page-foreground/60",
                  tableCell: "border-r border-b border-page-foreground/60 px-[7px]",
                  tableHeader: "border-r border-b border-page-foreground/60 px-[7px]",
                },
                marks: { bold: "font-bold", italic: "italic", underline: "underline", strike: "line-through", link: "text-page-primary underline" },
              }}
              class="min-h-0 flex-1"
            />
          </View>
        </View>
      </Scroll>
    </View>
  );
}
