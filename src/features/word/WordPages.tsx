import type { NativeWordPage } from "commahash-native";
import { cleanup, computed, effect, Scroll, signal, Text, untracked, View } from "nsh";
import {
  RichEditor,
  type RichEditorPastedFiles,
  type RichEditorRef,
  type RichEditorSession,
  type RichNodeJSON,
} from "nsh/base";
import { paragraphsIn, sizeOf } from "./docWalk";
import { guessHeights, laidOutRun, roomsOf, shownPages, type BlockBox, type ShownPage } from "./longPages";
import { pageAt, paginate, type FlowBlock, type PageBox, type Pagination } from "./paginate";
import { headingMarks, SCREEN_PER_PRINT, wordDecorations, type HeadingMark, type Room, type WordStyles } from "./wordLook";
import { WORD_LOOK } from "./wordSchema";

/** The desk that shows between two pages, in points of the screen. */
const DESK_GAP = 20;
/** With more blocks than this the editor lays out only those near the window. */
const MOST_LAID_OUT = 300;

/** The number of a heading, and where it stands. */
type PlacedNumber = HeadingMark & { x: number; y: number };

/** What the pages are: the room above the blocks that start one, and those that show. */
interface Layout {
  shifts: number[];
  shown: ShownPage[];
  total: number;
  /** What is left free on the last page of a long document. */
  rest: number;
}

interface Block {
  type: string;
  from: number;
  to: number;
  startsPage: boolean;
}

/** The blocks of the document itself, and where each is. A page break belongs to the page it ends. */
function topBlocks(doc: RichNodeJSON): Block[] {
  let at = 0;
  let afterBreak = false;
  return (doc.content ?? []).map((node) => {
    const block = { type: node.type, from: at, to: at + sizeOf(node), startsPage: afterBreak || node.attrs?.pageBreakBefore === true };
    at = block.to;
    afterBreak = node.type === "pageBreak";
    return block;
  });
}

/** The numbers for so many headings, before a change of them is numbered anew: those after the caret keep theirs. */
export function fitNumbers(numbers: readonly string[], count: number, beforeCaret: number): readonly string[] {
  if (numbers.length === count) return numbers;
  const kept = Math.min(beforeCaret, count, numbers.length);
  const after = Math.min(count, numbers.length) - kept;
  const fresh = Array.from({ length: Math.max(0, count - numbers.length) }, () => "");
  return [...numbers.slice(0, kept), ...fresh, ...numbers.slice(numbers.length - after)];
}

/**
 * A Word document on its pages, edited in place. The text is one flow: what starts a page is moved down by a margin
 * of its own, and strips of the desk lie over the room this makes between two pages. In a long document the pages
 * before the window come from how tall the text there is about.
 */
export function WordPages(props: {
  ref?: (ref: RichEditorRef) => void;
  session: RichEditorSession;
  styles: WordStyles;
  /** The numbers in front of the headings, in their order. */
  numbers: readonly string[];
  page: NativeWordPage;
  zoom: number;
  title: string;
  onPageChange?: (page: { current: number; total: number }) => void;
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
  const layout = signal<Layout>({ shifts: [], shown: [{ index: 0, top: 0, height: untracked(textHeight) }], total: 1, rest: 0 });
  /** The numbers of the headings that are laid out, and where they stand. */
  const numbered = signal<PlacedNumber[]>([]);
  /** How far the document is scrolled, and how much of it shows. */
  const seen = signal({ offset: 0, height: 0 });
  let timer: ReturnType<typeof setTimeout> | null = null;
  let placing: ReturnType<typeof setTimeout> | null = null;
  let closed = false;
  /** The document as it was last drawn. */
  let doc: RichNodeJSON = { type: "doc" };
  let blocks: Block[] = [];
  /** What the pages added to each of them. */
  let rooms: Room[] = [];
  /** The space above and below the text of the paragraphs that is inside them, in a long document. */
  const spaces = new Map<number, { before: number; after: number }>();
  let marks: HeadingMark[] = [];
  /** How tall the blocks of a long document are, for this document. */
  let heights: number[] = [];
  let sizedDoc: RichNodeJSON | null = null;
  /** Those that were laid out, by what is in the blocks: `keys` has that for each. */
  const measured = new Map<string, number>();
  let keys: string[] = [];
  let laidOut = { from: 0, to: 0 };
  let pagination: Pagination | null = null;
  /** When the pages last changed, and how tall the blocks that are laid out were when they were last looked at. */
  let changedAt = 0;
  let lastLie = "";

  /** The looks of the paragraphs, with the room above those that start a page added to their own. */
  const draw = () => {
    const { session, styles, numbers } = props;
    doc = session.doc;
    blocks = topBlocks(doc);
    const { shifts } = untracked(layout);
    const isLong = blocks.length > MOST_LAID_OUT;
    rooms = isLong ? roomsOf(blocks.map(({ type }) => type), shifts) : blocks.map((_, i) => ({ above: shifts[i] }));
    const roomAt = new Map(blocks.map(({ from }, i) => [from, rooms[i]]));
    marks = [];
    if (numbers.some(Boolean)) {
      const caret = session.selection.head ?? 0;
      const headings = paragraphsIn(doc, 0, Number.MAX_SAFE_INTEGER).filter(({ node }) => node.type === "heading");
      const before = headings.filter(({ from }) => from < caret).length;
      marks = headingMarks(doc, styles, fitNumbers(numbers, headings.length, before));
    }
    spaces.clear();
    const indents = new Map(marks.map(({ from, room }) => [from, room]));
    session.setDecorations(WORD_LOOK, wordDecorations(doc, styles, roomAt, indents, isLong ? spaces : undefined));
  };

  /** How far below the top of its box the text of a block starts. */
  const textTop = (index: number) => (rooms[index]?.top ?? 0) + (spaces.get(blocks[index].from)?.before ?? 0);
  const boxOf = (pos: number) => props.session.nodeRect(pos) as (BlockBox & { x: number }) | null;

  /** Puts the numbers beside their headings. Gives whether one moved. */
  const placeNumbers = (): boolean => {
    placing = null;
    if (closed) return false;
    const isLong = blocks.length > MOST_LAID_OUT;
    const [from, to] = isLong ? [blocks[laidOut.from]?.from ?? 0, blocks[laidOut.to - 1]?.to ?? 0] : [0, Infinity];
    const tops = new Map(blocks.map((block, i) => [block.from, textTop(i)]));
    const next = marks.flatMap((mark) => {
      const box = mark.from >= from && mark.from < to ? boxOf(mark.from) : null;
      return box ? [{ ...mark, x: box.x - mark.room, y: box.y + (tops.get(mark.from) ?? 0) }] : [];
    });
    if (JSON.stringify(next) === JSON.stringify(untracked(numbered))) return false;
    numbered.set(next);
    return true;
  };

  /** Lays the blocks on pages by how they lie now, without the room added before; nothing before all are laid out. */
  const onPages = (): Layout | null => {
    const { shifts } = untracked(layout);
    let added = 0;
    const flow: FlowBlock[] = [];
    for (const [i, block] of blocks.entries()) {
      const box = boxOf(block.from);
      if (!box) return null;
      added += shifts[i] ?? 0;
      // The editor measures from the edge of the paper, a page counts from its text.
      const top = box.y - margins().top - added;
      flow.push({ top, bottom: top + box.height, startsPage: block.startsPage });
    }
    const { pages, ...pagination } = paginate(flow, textHeight(), gap());
    return { shifts: pagination.shifts, shown: pages.map((page, index) => ({ ...page, index })), total: pages.length, rest: 0 };
  };

  /** The same for a document of which only the blocks near the window are laid out. */
  const onLongPages = (): Layout | null => {
    if (sizedDoc !== doc) {
      keys = (doc.content ?? []).map((node) => JSON.stringify(node));
      const guessed = guessHeights(doc, props.styles, width() - margins().left - margins().right);
      heights = guessed.map((height, i) => measured.get(keys[i]) ?? height);
      sizedDoc = doc;
      pagination = null;
    }
    const boxes = new Map<number, BlockBox | null>();
    const boxAt = (index: number) => {
      let box = boxes.get(index);
      if (box === undefined) boxes.set(index, (box = boxOf(blocks[index].from)));
      return box;
    };
    const { offset, height } = untracked(seen);
    const roomAbove = (index: number) => rooms[index]?.above ?? 0;
    const run = laidOutRun(blocks.length, boxAt, roomAbove, offset + height / 2, margins().top);
    if (!run) return null;
    laidOut = run;

    // After the pages changed, the blocks lie where they did until the editor has laid them out anew.
    const lie = Array.from({ length: run.to - run.from }, (_, i) => boxAt(run.from + i)!.height).join();
    const since = Date.now() - changedAt;
    const isLaidOut = since > 1000 || (since > 60 && lie !== lastLie);
    lastLie = lie;
    if (!pagination || isLaidOut) {
      for (let i = run.from; i < run.to; i++) {
        const { top = 0, bottom = 0 } = rooms[i] ?? {};
        const own = boxAt(i)!.height - top - bottom;
        // Places are whole points of the screen: what differs by less is the same, or the pages would never rest.
        if (own > 0 && Math.abs(own - heights[i]) > 1.5) heights[i] = own;
        measured.set(keys[i], heights[i]);
      }
      let end = 0;
      const flow = blocks.map(({ from, startsPage }, i): FlowBlock => {
        const { before, after } = spaces.get(from) ?? { before: 0, after: 0 };
        const top = end + before;
        end += heights[i];
        return { top, bottom: end - after, startsPage };
      });
      pagination = paginate(flow, textHeight(), gap());
    }
    const textAt = (index: number) => {
      const box = boxAt(index);
      return box && { y: box.y + textTop(index), height: box.height };
    };
    const shown = shownPages(pagination, run, textAt, margins().top, gap());
    return { shifts: pagination.shifts.map(Math.round), shown, total: pagination.pages.length, rest: Math.round(pagination.rest) };
  };

  const measure = () => {
    if (timer) clearTimeout(timer);
    timer = null;
    if (closed) return;
    const next = blocks.length > MOST_LAID_OUT ? onLongPages() : onPages();
    const before = untracked(layout);
    const isSame = !next || JSON.stringify(next) === JSON.stringify(before);
    // What was added or laid out moves the rest, and the editor does not say when it has moved: look again, later each
    // time, until nothing moves any more.
    const hasMoved = placeNumbers() || !isSame;
    looks = hasMoved ? 0 : looks + 1;
    if (looks < 5) timer = setTimeout(measure, 80 * 2 ** looks);
    if (!next || isSame) return;
    layout.set(next);
    if (JSON.stringify(next.shifts) === JSON.stringify(before.shifts)) return;
    changedAt = Date.now();
    draw();
  };
  /** How often nothing had moved since something last did. */
  let looks = 0;
  const measureSoon = () => {
    looks = 0;
    if (timer) clearTimeout(timer);
    timer = setTimeout(measure, 80);
  };
  /** While a long document scrolls, other blocks of it are laid out. */
  const scrolled = () => {
    if (blocks.length <= MOST_LAID_OUT) return;
    // One that is about to look is left to it: scrolling goes on for longer than that.
    scrolling ??= setTimeout(() => {
      scrolling = null;
      looks = 0;
      measure();
    }, 40);
  };
  let scrolling: ReturnType<typeof setTimeout> | null = null;

  const stop = untracked(() => props.session).on("update", () => {
    draw();
    placing ??= setTimeout(placeNumbers, 16);
    measureSoon();
  });
  effect(() => {
    void [props.styles, props.page, props.numbers];
    measured.clear();
    sizedDoc = null;
    untracked(draw);
    measureSoon();
  });
  cleanup(() => {
    closed = true;
    stop();
    if (timer) clearTimeout(timer);
    if (placing) clearTimeout(placing);
    if (scrolling) clearTimeout(scrolling);
  });

  effect(() => {
    const { shown, total } = layout();
    const { offset, height } = seen();
    const current = shown[pageAt(shown, offset + height / 2 - margins().top)].index + 1;
    untracked(() => props.onPageChange?.({ current, total }));
  });

  /** Where the paper of a page begins and ends. */
  const paperTop = (page: PageBox) => page.top;
  const paperEnd = (page: PageBox) => margins().top + page.top + page.height + margins().bottom;
  /** The end of a document whose blocks are all laid out: its last page is as tall as the others, however little is on it. */
  const minHeight = () => {
    const { shown, total } = layout();
    const last = shown[shown.length - 1];
    return shown.length === total ? margins().top + last.top + Math.max(last.height, textHeight()) + margins().bottom : undefined;
  };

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
              onContentSizeChange={measureSoon}
              onPasteFiles={({ paste }) => props.onPasteFiles?.(paste)}
              onScroll={({ offset, size }) => {
                const { offset: was, height } = untracked(seen);
                if (Math.abs(was - offset.y) < 0.5 && height === size.height) return;
                seen.set({ offset: offset.y, height: size.height });
                scrolled();
              }}
              contentLayer={
                <>
                  <Each of={layout().shown.filter(({ index }) => index < layout().total - 1)} key={(page: ShownPage) => page.index}>
                    {(page) => <View style={{ top: paperEnd(page()), height: DESK_GAP }} class="absolute inset-x-0 bg-page-desk" />}
                  </Each>
                  <Each of={numbered()} key={(mark: PlacedNumber) => mark.from}>
                    {(mark) => (
                      <Text
                        style={{
                          left: mark().x,
                          top: mark().y,
                          fontFamily: mark().look.fontFamily,
                          fontSize: mark().look.fontSize,
                          lineHeight: mark().look.fontSize * mark().look.lineHeight,
                          fontWeight: mark().look.bold ? "bold" : "normal",
                          fontStyle: mark().look.italic ? "italic" : "normal",
                          color: mark().look.color ?? undefined,
                        }}
                        class="absolute text-page-foreground"
                      >
                        {mark().text}
                      </Text>
                    )}
                  </Each>
                  <Each of={layout().shown} key={(page: ShownPage) => page.index}>
                    {(page) => (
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
                            {props.page.pageNumbers ? String(page().index + 1) : ""}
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
                  paddingBottom: margins().bottom + layout().rest,
                  paddingLeft: margins().left,
                  minHeight: minHeight(),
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
