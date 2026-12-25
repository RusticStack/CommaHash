import { computed, effect, signal, token, untracked } from "nsh";
import { findMatches } from "../../lib/find";
import { parseNote, runTexts, type FindMarks } from "../../lib/noteDocument";

/** A note as the view shows it: in one piece, or in sections that are made as they scroll into view. */
export interface NoteSections {
  count: () => number;
  sourceAt: (index: number) => string;
  isMdx: () => boolean;
}

/** Finds text in a note that is read: counts the matches of every section and tells each which to mark. */
export function createNoteFind(note: NoteSections) {
  const open = signal(false);
  /** Scrolls to the match without marking it or showing the find bar. */
  const quiet = signal(false);
  const query = signal("");
  const at = signal(0);
  const step = signal(0);
  /** The text of the sections read so far. */
  const texts = signal<string[][]>([]);

  // A long note is read a few sections at a time, so that it does not hold up the window.
  effect(() => {
    if (!open()) {
      texts.set([]);
      return;
    }
    const count = note.count();
    const read: string[][] = [];
    let timer: ReturnType<typeof setTimeout> | null = null;
    const readOn = () => {
      const pause = Date.now() + 10;
      do {
        if (read.length < count) read.push(runTexts(parseNote(note.sourceAt(read.length), note.isMdx(), "", read.length === 0)));
      } while (read.length < count && Date.now() < pause);
      texts.set([...read]);
      timer = read.length < count ? setTimeout(() => untracked(readOn), 0) : null;
    };
    readOn();
    return () => {
      if (timer) clearTimeout(timer);
    };
  });

  /** How many matches each section has. */
  const counts = computed(() => {
    const text = query();
    return texts().map((runs) => runs.reduce((sum, run) => sum + findMatches(run, text).length, 0));
  });
  const count = computed(() => counts().reduce((sum, n) => sum + n, 0));
  const current = computed(() => (count() > 0 ? Math.min(at(), count() - 1) : null));

  /** The section the current match is in, and its place there. */
  const place = computed(() => {
    let left = current();
    if (left === null) return null;
    let section = 0;
    while (left >= counts()[section]) left -= counts()[section++];
    return { section, index: left };
  });

  const goTo = (index: number) => {
    at.set(index);
    step.update((n) => n + 1);
  };

  return {
    open,
    quiet,
    goToText: ({ text, before, find }: { text: string; before: number; find: boolean }) => {
      open.set(true);
      quiet.set(!find);
      query.set(text);
      goTo(before);
    },
    query,
    count,
    current,
    place,
    /** Changes whenever the current match is to come into view. */
    step,
    setQuery: (text: string) => {
      query.set(text);
      goTo(0);
    },
    move: (by: 1 | -1) => {
      if (count() > 0) goTo(((current() ?? 0) + by + count()) % count());
    },
    close: () => {
      open.set(false);
      quiet.set(false);
      query.set("");
    },
    marksFor: (section: number): FindMarks | null => {
      if (query().trim() === "") return null;
      const here = place()?.section === section;
      return {
        query: query(),
        current: here ? place()!.index : null,
        step: here ? step() : 0,
        matchColor: quiet() ? "transparent" : token("page-find-match"),
        currentColor: quiet() ? "transparent" : token("page-find-current"),
      };
    },
  };
}
