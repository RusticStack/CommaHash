import { Workbook, type NativeFormulaFunction } from "commahash-native";
import { computed, signal, untracked, type Accessor } from "nsh";
import { callAround, suggestedFunctions, typedName } from "./formulaText";
import type { OpenSheet } from "./openSheet";

let known: NativeFormulaFunction[] | null = null;
const allFunctions = () => (known ??= Workbook.formulaHelp());

/** What helps with the formula that is being typed: the functions its last word can become, or the arguments of the one it is in. */
export interface FormulaAssist {
  suggestions: Accessor<NativeFormulaFunction[]>;
  chosen: Accessor<number>;
  /** The function the caret is in, and which of its arguments. */
  call: Accessor<{ help: NativeFormulaFunction; argument: number } | null>;
  /** Moves through the suggestions. False when there are none: the arrows do what they do otherwise. */
  step: (direction: 1 | -1) => boolean;
  /** Puts a suggested function, or the chosen one, into the formula. */
  complete: (name?: string) => boolean;
}

export function createFormulaAssist(open: OpenSheet): FormulaAssist {
  const typed = computed(() => {
    const draft = open.draft();
    return draft && !draft.pointed ? typedName(draft.text, open.caret()) : null;
  });
  const suggestions = computed(() => {
    const word = typed();
    // They are values, and typed as such.
    return word && !/^(true|false)$/i.test(word.name) ? suggestedFunctions(allFunctions(), word.name) : [];
  });
  const step = signal({ word: "", index: 0 });
  const chosen = () => (step().word === typed()?.name ? Math.min(step().index, suggestions().length - 1) : 0);
  return {
    suggestions,
    chosen,
    call: computed(() => {
      const draft = open.draft();
      const at = draft && callAround(draft.text, open.caret());
      const help = at && allFunctions().find(({ name }) => name === at.name);
      return at && help ? { help, argument: at.argument } : null;
    }),
    step: (direction) =>
      untracked(() => {
        const count = suggestions().length;
        if (count === 0) return false;
        step.set({ word: typed()!.name, index: (chosen() + direction + count) % count });
        return true;
      }),
    complete: (name) =>
      untracked(() => {
        const word = typed();
        const draft = open.draft();
        const picked = name ?? suggestions()[chosen()]?.name;
        if (!word || !draft || !picked) return false;
        const start = `${draft.text.slice(0, word.start)}${picked}(`;
        open.type(start + draft.text.slice(word.start + word.name.length));
        open.caret.set(start.length);
        return true;
      }),
  };
}
