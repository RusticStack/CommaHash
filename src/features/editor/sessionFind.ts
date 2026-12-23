import { cleanup, signal, untracked, type InputRef } from "nsh";
import {
  chain,
  deleteRange,
  insertText,
  RichEditorPlugin,
  setTextSelection,
  type RichEditorRef,
  type RichEditorSession,
  type RichNodeJSON,
  type RichRange,
} from "nsh/base";
import { findMatches } from "../../lib/find";
import type { Reveal } from "../../store";

/** The key of the plugin that marks what was found: a session needs it. */
const FOUND = "find";
export const findPlugin = () => new RichEditorPlugin(FOUND);

/** A piece of text without anything between its letters, and where it is in the document. */
export interface FindLine {
  from: number;
  text: string;
  /** Pieces that are marked as a whole when a match is in them. */
  code?: RichRange[];
}

interface Match extends RichRange {
  /** What is marked for it. */
  marked: RichRange;
}

/** A letter can be in a long document ten thousand times: this many are marked on each side of the current one. */
const MARKED_AROUND = 500;

export interface SessionFind {
  isOpen: () => boolean;
  query: () => string;
  count: () => number;
  /** Which match the user is at, from 0. */
  current: () => number | null;
  takeInput: (input: InputRef) => void;
  setQuery: (query: string) => void;
  step: (by: 1 | -1) => void;
  replace: (text: string) => void;
  replaceAll: (text: string) => void;
  open: () => void;
  /** Leaves the match the user got to selected. */
  close: () => void;
  /** Goes to where a search of all files found something. */
  goTo: (place: Reveal) => void;
}

/** Finds text in a rich editor, for a `FindBar`. */
export function createSessionFind(
  session: RichEditorSession,
  options: { lines: (doc: RichNodeJSON) => FindLine[]; editor: () => RichEditorRef | undefined },
): SessionFind {
  let input: InputRef | undefined;
  let timer: ReturnType<typeof setTimeout> | null = null;
  const isOpen = signal(false);
  const query = signal("");
  const matches = signal<Match[]>([]);
  const current = signal<number | null>(null);
  const currentMatch = (): Match | undefined => untracked(() => matches()[current() ?? -1]);

  const draw = () =>
    untracked(() => {
      const at = current() ?? 0;
      const here = matches()[at];
      session.setDecorations(
        FOUND,
        matches()
          .slice(Math.max(0, at - MARKED_AROUND), at + MARKED_AROUND)
          // The same piece of code can hold more matches than the current one.
          .filter((match) => match === here || match.marked.from !== here.marked.from)
          .map((match) => ({
            ...match.marked,
            kind: "inline",
            attrs: { class: match === here ? "bg-page-find-current text-page-highlight-foreground" : "bg-page-find-match" },
          })),
      );
    });

  /** Finds the query in the document as it is now. The match at or after `near` becomes the current one. */
  const findAgain = (near: number) => {
    const wanted = untracked(query);
    const found =
      wanted.trim() === ""
        ? []
        : options.lines(session.doc).flatMap((line) =>
            findMatches(line.text, wanted).map((at) => {
              const from = line.from + at;
              const to = from + wanted.length;
              // Code in a line is marked as a whole: its box would come apart otherwise.
              const code = (line.code ?? []).filter((piece) => piece.from < to && piece.to > from);
              const marked = {
                from: Math.min(from, ...code.map((piece) => piece.from)),
                to: Math.max(to, ...code.map((piece) => piece.to)),
              };
              return { from, to, marked };
            }),
          );
    matches.set(found);
    current.set(found.length > 0 ? Math.max(0, found.findIndex((match) => match.from >= near)) : null);
    draw();
  };
  const placeNow = () =>
    currentMatch()?.from ?? Math.min(session.selection.anchor ?? 0, session.selection.head ?? 0);
  const show = () => {
    const match = currentMatch();
    if (match) options.editor()?.scrollToPosition(match.from, { block: "center" });
  };

  const stop = session.on("update", () => {
    if (!untracked(isOpen)) return;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => findAgain(placeNow()), 150);
  });
  cleanup(() => {
    if (timer) clearTimeout(timer);
    stop();
  });

  const replaced = (match: Match, text: string) =>
    text ? [setTextSelection(match.from, match.to), insertText(text)] : [deleteRange({ from: match.from, to: match.to })];

  const close = () => {
    const match = currentMatch();
    if (timer) clearTimeout(timer);
    isOpen.set(false);
    query.set("");
    matches.set([]);
    current.set(null);
    session.setDecorations(FOUND, []);
    if (match) session.run(setTextSelection(match.from, match.to));
    session.focus();
  };

  return {
    isOpen,
    query,
    count: () => matches().length,
    current,
    takeInput: (ref) => (input = ref),
    setQuery: (next) => {
      const near = placeNow();
      query.set(next);
      findAgain(near);
      show();
    },
    step: (by) => {
      const count = matches().length;
      if (count === 0) return;
      current.update((at) => ((at ?? 0) + by + count) % count);
      draw();
      show();
    },
    replace: (text) => {
      const match = currentMatch();
      if (!match) return;
      session.run(chain(replaced(match, text)));
      findAgain(match.from + text.length);
      show();
    },
    replaceAll: (text) => {
      // From the last one on: the places of those before stay right.
      const all = untracked(matches).toReversed();
      if (all.length === 0) return;
      session.run(chain(all.flatMap((match) => replaced(match, text))));
      findAgain(0);
    },
    open: () => {
      isOpen.set(true);
      input?.focus();
    },
    close,
    goTo: (place) => {
      if (place.find) isOpen.set(true);
      query.set(place.text);
      findAgain(0);
      const count = matches().length;
      if (count > 0) {
        current.set(Math.min(place.before, count - 1));
        options.editor()?.scrollToPosition(currentMatch()!.from, { block: place.find ? "center" : "start" });
      }
      if (place.find) {
        draw();
        return;
      }
      const match = currentMatch();
      close();
      if (match) session.run(setTextSelection(match.from));
    },
  };
}
