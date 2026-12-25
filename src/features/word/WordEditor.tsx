import { cleanup, effect, keymap, openUrl, Picker, signal, Text, untracked, View, type JSX } from "nsh";
import {
  chain,
  command,
  extendMarkRange,
  insertContent,
  redo,
  setLink,
  undo,
  type RichEditorPastedFiles,
  type RichEditorRef,
} from "nsh/base";
import { activeTabId, onReveal, openDroppedFiles, setFileDragOver, tabTitle } from "../../store";
import { Button, IconButton, modalOpen, Popover } from "../../ui";
import { bindFindKey, SessionFindBar } from "../editor/FindBar";
import { InsertLinkDialog } from "../editor/ImageDialogs";
import { createSessionFind } from "../editor/sessionFind";
import { textRuns } from "./docWalk";
import { insertPictures, pastedPictures, pictureOfBytes, pictureOfFile } from "./insertPictures";
import type { OpenWord } from "./openWord";
import { WordPages } from "./WordPages";
import { WordPageSetup } from "./WordPageSetup";
import { WordToolbar } from "./WordToolbar";

const ZOOMS = [0.5, 0.75, 1, 1.25, 1.5, 2];
const WORDS = /[\p{L}\p{N}][\p{L}\p{N}\p{M}'’-]*/gu;

/** A Word document: its toolbar, its pages, and a line about them. */
export function WordEditor(props: {
  tabId: string;
  open: OpenWord;
  /** What the app adds to the end of the toolbar. */
  trailing?: JSX.Element;
}) {
  // The document of a tab is another one only in another `WordEditor`.
  const open = untracked(() => props.open);
  const { session, page, zoom, styles, styleList, notes } = open;
  const showing = () => activeTabId() === props.tabId;
  const revision = signal(session.revision);
  const place = signal<{ current: number; total: number } | null>({ current: 1, total: 1 });
  const words = signal(0);
  const isSettingUp = signal(false);
  const isLinking = signal(false);
  let editor: RichEditorRef | undefined;
  let closed = false;

  const countWords = () => words.set(session.textBetween().match(WORDS)?.length ?? 0);
  countWords();
  let counting: ReturnType<typeof setTimeout> | null = null;
  const stops = [
    session.on("revision", (now) => revision.set(now.revision)),
    session.on("update", () => {
      if (counting) clearTimeout(counting);
      counting = setTimeout(countWords, 300);
    }),
  ];
  cleanup(() => {
    closed = true;
    if (counting) clearTimeout(counting);
    for (const stop of stops) stop();
  });

  const find = createSessionFind(session, { lines: textRuns, editor: () => editor });
  bindFindKey(showing, find.open);
  // The editor has no size before its first layout.
  onReveal(props.tabId, showing, (where) => setTimeout(() => !closed && find.goTo(where), 0));

  // While the editor has the focus it takes these keys itself. A press on the toolbar leaves the focus elsewhere.
  effect(() => {
    if (!showing()) return;
    const step = (made: typeof undo) => () => {
      if (!untracked(modalOpen)) session.run(made());
    };
    const unbind = [
      keymap.bind("mod+z", step(undo), { when: "notEditing" }),
      keymap.bind("mod+y", step(redo), { when: "notEditing" }),
      keymap.bind("mod+shift+z", step(redo), { when: "notEditing" }),
    ];
    return () => unbind.forEach((stop) => stop());
  });

  const putPictures = async (pictures: Parameters<typeof insertPictures>[2]) => {
    await insertPictures(session, untracked(page), pictures, () => closed);
    if (!closed) editor?.focus();
  };
  const pickPicture = async () => {
    const picked = await Picker.pickImages({ multiple: true });
    await putPictures(
      await Promise.all(picked.map(async ({ file }) => pictureOfBytes(file.name, new Uint8Array(await file.arrayBuffer())))),
    );
  };
  const takeFiles = (uris: string[]) => openDroppedFiles(uris, (images) => putPictures(images.map(pictureOfFile)));
  /** A copy from Word or Excel brings a picture of its text along: the text is what was meant. */
  const takePaste = (paste: RichEditorPastedFiles) => {
    const { uris, text, html } = paste;
    if (uris.length === 0 && text.trim()) {
      if (!session.pasteHTML(html)) session.pasteText(text);
      return;
    }
    void putPictures(pastedPictures(paste));
    if (uris.length > 0) void takeFiles(uris);
  };

  const linkHere = () => (session.getAttributes("link") as { href?: string } | null)?.href;
  const applyLink = ({ href, label }: { href: string; label?: string }) => {
    const { anchor, head } = session.selection;
    if (session.isActive("link")) session.run(chain([extendMarkRange("link"), setLink({ href })]));
    else if (label || anchor === head) {
      session.run(insertContent({ type: "text", text: label || href, marks: [{ type: "link", attrs: { href } }] }));
    } else session.run(setLink({ href }));
    editor?.focus();
  };

  const stepZoom = (direction: 1 | -1) => {
    const at = ZOOMS.indexOf(untracked(zoom));
    zoom.set(ZOOMS[Math.min(ZOOMS.length - 1, Math.max(0, at + direction))]);
  };

  return (
    <View
      testID="word-editor"
      class="min-h-0 flex-1 bg-background"
      onFileDrop={(event) => {
        setFileDragOver(false);
        if (event.uris.length > 0) void takeFiles(event.uris);
      }}
    >
      <WordToolbar
        session={session}
        revision={revision()}
        styles={styles}
        styleList={styleList}
        onFocusEditor={() => editor?.focus()}
        onPageSetup={() => isSettingUp.set(true)}
        onInsertPicture={() => void pickPicture()}
        onInsertLink={() => isLinking.set(true)}
        isFinding={find.isOpen()}
        onFind={(on) => (on ? find.open() : find.close())}
        trailing={props.trailing}
      />
      <SessionFindBar find={find} showing={showing} placeholder="Find in document…" />
      <WordPages
        ref={(ref) => (editor = ref)}
        session={session}
        styles={styles}
        numbers={props.open.headingNumbers()}
        page={page()}
        zoom={zoom()}
        title={tabTitle(props.tabId)}
        onPageChange={place.set}
        onPasteFiles={takePaste}
      />
      <View class="h-8 flex-row items-center gap-3 px-3">
        <If when={place()}>
          {(at) => (
            <Text class="text-xs text-muted-foreground">
              Page {at().current} of {at().total}
            </Text>
          )}
        </If>
        <Text class="text-xs text-muted-foreground">
          {words()} {words() === 1 ? "word" : "words"}
        </Text>
        <If when={notes.length > 0}>
          <Popover
            placement="top"
            trigger={<Button variant="ghost" size="xs" icon="info" label="Not shown here" accessibilityLabel="What this file has that is not shown" />}
          >
            <View class="max-w-80 gap-1.5">
              <Each of={notes} key={(note: string) => note}>
                {(note) => <Text class="text-xs text-popover-foreground">{note()}</Text>}
              </Each>
            </View>
          </Popover>
        </If>
        <If when={(void revision(), linkHere())}>
          {(href) => (
            <Button
              variant="ghost"
              size="xs"
              icon="externalLink"
              accessibilityLabel={`Open ${href()}`}
              onPress={() => void openUrl(href())}
              class="min-w-0 shrink"
            >
              <Text class="min-w-0 shrink truncate text-xs text-muted-foreground">{href()}</Text>
            </Button>
          )}
        </If>
        <View class="flex-1" />
        <IconButton icon="zoomOut" size="xs" accessibilityLabel="Zoom out" tooltip="Zoom out" disabled={zoom() === ZOOMS[0]} onPress={() => stepZoom(-1)} />
        <Text class="w-10 text-center text-xs text-muted-foreground">{Math.round(zoom() * 100)}%</Text>
        <IconButton icon="zoomIn" size="xs" accessibilityLabel="Zoom in" tooltip="Zoom in" disabled={zoom() === ZOOMS[ZOOMS.length - 1]} onPress={() => stepZoom(1)} />
      </View>
      <WordPageSetup
        open={isSettingUp()}
        page={page()}
        onClose={() => isSettingUp.set(false)}
        onApply={(next) => {
          open.setPage(next);
          isSettingUp.set(false);
        }}
      />
      <If when={isLinking()}>
        <InsertLinkDialog isOffice open={isLinking()} initialHref={linkHere()} onOpenChange={isLinking.set} onInsert={applyLink} />
      </If>
    </View>
  );
}
