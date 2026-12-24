import {
  createRichEditor,
  defineExtension,
  RichEditorPlugin,
  StarterKit,
  TableKit,
  type RichEditorSession,
  type RichExtension,
  type RichNodeJSON,
} from "nsh/base";
import { findPlugin } from "../editor/sessionFind";

/**
 * What a paragraph of a Word document says besides its text. Lengths are in points; what is not set comes from the
 * paragraph's style. `src` names the paragraph of the file it came from: saving copies one that did not change as it is.
 */
export interface WordParagraphAttrs {
  textAlign?: string | null;
  styleId?: string | null;
  indentLeft?: number | null;
  indentFirst?: number | null;
  spaceBefore?: number | null;
  spaceAfter?: number | null;
  lineHeight?: number | null;
  pageBreakBefore?: boolean | null;
  /** The number the file gives a heading, only to show. */
  number?: string | null;
  src?: number | null;
}

const unset = (...names: string[]) => Object.fromEntries(names.map((name) => [name, { default: null }]));

/** The settings of the file that the editor's own nodes do not know. */
const WordAttributes = defineExtension({
  name: "wordAttributes",
  addGlobalAttributes: () => [
    {
      types: ["paragraph", "heading"],
      attributes: unset(
        "styleId",
        "indentLeft",
        "indentFirst",
        "spaceBefore",
        "spaceAfter",
        "lineHeight",
        "pageBreakBefore",
        "number",
        "src",
      ),
    },
    { types: ["table"], attributes: unset("src", "styleId") },
    { types: ["tableRow"], attributes: unset("height") },
    { types: ["tableCell", "tableHeader"], attributes: unset("background") },
    { types: ["image"], attributes: unset("embedId") },
  ],
});

/** A page break the user or the file put between two paragraphs. */
export const PageBreak = defineExtension({
  name: "pageBreak",
  node: { group: "block", atom: true, attrs: { src: { default: null } } },
});

/** What the file has and the editor cannot edit (a text box, an equation, a field). It moves and goes as one piece. */
const kept = (name: string, isInline: boolean) =>
  defineExtension({
    name,
    node: {
      group: isInline ? "inline" : "block",
      inline: isInline,
      atom: true,
      attrs: { id: { default: "" }, label: { default: "" }, text: { default: "" } },
    },
  });
export const KeptBlock = kept("docxBlock", false);
export const KeptInline = kept("docxInline", true);

/** The extensions a Word document is edited with. `views` draws the nodes that are not text. */
function wordExtensions(views: RichExtension[] = []): RichExtension[] {
  const replaced = new Set(views.map((view) => view.name));
  const own = [PageBreak, KeptBlock, KeptInline];
  return [
    StarterKit.configure({
      heading: { levels: [1, 2, 3, 4, 5, 6] },
      image: { inline: true },
      textAlign: { types: ["paragraph", "heading"] },
      // The file says what is in it: nothing is added to its end or typed for the user.
      trailingNode: false,
      typography: false,
    }),
    TableKit.configure({ table: { resizable: true } }),
    WordAttributes,
    ...own.filter((extension) => !replaced.has(extension.name)),
    ...views,
  ];
}

/** The key the looks of the paragraphs are drawn with (`setDecorations`). */
export const WORD_LOOK = "wordLook";

/** An editor for the text of a Word document, as `WordDocument.content()` gives it. */
export function createWordSession(content: string, views?: RichExtension[]): RichEditorSession {
  return createRichEditor({
    extensions: wordExtensions(views),
    plugins: [new RichEditorPlugin(WORD_LOOK), findPlugin()],
    content: JSON.parse(content) as RichNodeJSON,
    editable: true,
  });
}
