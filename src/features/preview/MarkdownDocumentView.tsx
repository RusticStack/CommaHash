import type { NativeTaskPress } from "commahash-native";
import fs from "fs/promises";
import {
  computed,
  effect,
  Image,
  keymap,
  List,
  openUrl,
  resource,
  Scroll,
  signal,
  Text,
  token,
  View,
  type InputRef,
  type ListRef,
  type ScrollRef,
  type ViewRef,
} from "nsh";
import {
  TextView,
  type TextViewCustomNode,
  type TextViewProps,
  type TextViewImage,
} from "nsh/base";
import path from "path";
import { classifyDocument, isImageFile, isInsideFolder, resolveImageSource } from "../../lib/files";
import {
  markMatches,
  parseNote,
  tasksOf,
  wikilinkParts,
  type CalloutData,
  type FindMarks,
  type FoundData,
  type MatchData,
} from "../../lib/noteDocument";
import { extractFrontmatter, parseYamlProperties, resolveCalloutSpec } from "../../lib/obsidian";
import {
  activeTabId,
  findNote,
  onReveal,
  openNoteLink,
  openWikilink,
  tabContent,
  tabDocStats,
  tabKind,
  tabMarkdownDoc,
  tabPath,
  tabViewMode,
  toggleMarkdownTabTask,
  vaultAssetIndex,
  vaultRoot,
} from "../../store";
import { noteTextStyle, settings, TEXT_WIDTH_PT } from "../../settings";
import { Badge, Button, Icon, showToast, Surface, Toggle, type ColorToken } from "../../ui";
import { motionClass } from "../../ui/motion";
import { bindFindKey, FindBar } from "../editor/FindBar";
import { DocumentModeControls, isCompactPane } from "../shell/DocumentWorkspace";
import { CALLOUT_LOOK } from "./calloutLook";
import { createNoteFind } from "./noteFind";

/** How the note around a callout or component shows links, images and Obsidian's marks: the text within does the same. */
type NoteRendering = Pick<TextViewProps, "renderCustom" | "renderImage" | "onLinkPress">;

/** What stands inside a line looks the same in the note and in its callouts. */
const INLINE_CLASSES = {
  code: "rounded-(--radius-sm) bg-page-code px-1.5 py-0.5 font-mono text-xs text-page-foreground",
  link: "text-page-primary underline cursor-pointer",
  // The document gives the color: a highlight's or a found match's.
  highlight: "rounded-(--radius-sm) text-page-highlight-foreground",
};

function ObsidianCalloutView(props: { node: TextViewCustomNode; compact?: boolean; rendering: NoteRendering }) {
  const rawType = () => props.node.attributes?.type ?? "note";
  const foldAttr = () => props.node.attributes?.fold ?? "";
  const isFoldable = () => foldAttr() === "-" || foldAttr() === "+";
  const found = () => props.node.data as CalloutData | undefined;
  const collapsed = signal(props.node.attributes?.fold === "-" && !found()?.holdsCurrent);
  const spec = () => resolveCalloutSpec(rawType());
  const title = () => props.node.attributes?.label || spec().label;
  const tone = () => spec().tone;
  const titleClass = () => `text-xs font-semibold ${CALLOUT_LOOK[tone()].title}`;

  return (
    <View
      class={`rounded-(--radius-lg) ${CALLOUT_LOOK[tone()].box} ${
        props.compact ? "px-3.5 py-2.5" : "px-4 py-3.5"
      } gap-2`}
    >
      <View class="flex-row items-center justify-between gap-2">
        <View class="flex-row items-center gap-2">
          <Icon
            name={spec().icon}
            size="sm"
            tone={`page-${spec().accentToken}` as ColorToken}
          />
          <If when={found()?.title} else={<Text class={titleClass()}>{title()}</Text>}>
            {(marked) => (
              <TextView
                {...props.rendering}
                document={{ blocks: [{ type: "paragraph", content: marked() }] }}
                classes={{ ...INLINE_CLASSES, paragraph: titleClass() }}
              />
            )}
          </If>
        </View>
        <If when={isFoldable()}>
          <Button
            variant="page"
            size="xs"
            accessibilityLabel={collapsed() ? `Expand ${title()}` : `Collapse ${title()}`}
            onPress={() => collapsed.update((v) => !v)}
          >
            <Icon
              name="chevronRight"
              size="xs"
              tone="page-muted-foreground"
              class={`${motionClass.chevron} ${collapsed() ? "" : "rotate-90"}`}
            />
          </Button>
        </If>
      </View>
      <If when={!collapsed() && (props.node.children?.length ?? 0) > 0}>
        <TextView
          {...props.rendering}
          document={{ blocks: props.node.children ?? [] }}
          classes={INLINE_CLASSES}
          class="gap-1.5 text-sm leading-6 text-page-foreground/90"
        />
      </If>
    </View>
  );
}

function FrontmatterCard(props: { yaml: string; compact?: boolean }) {
  const properties = () => parseYamlProperties(props.yaml);
  return (
    <If when={properties().length > 0}>
      <Surface variant="page" class={props.compact ? "p-3 gap-2" : "px-4 py-3.5 gap-2.5"}>
        <View class="flex-row items-center gap-1.5">
          <Icon name="tags" size="xs" tone="page-muted-foreground" />
          <Text class="text-xs font-medium text-page-muted-foreground">Properties</Text>
        </View>
        <View class="gap-2">
          <Each of={properties()} key={(p) => p.key}>
            {(prop) => (
              <View class="flex-row items-center gap-3">
                <Text class="w-24 truncate font-mono text-xs text-page-muted-foreground/85">
                  {prop().key}
                </Text>
                <View class="flex-row flex-1 flex-wrap items-center gap-1.5">
                  <If
                    when={Array.isArray(prop().value)}
                    else={<Text class="text-xs text-page-foreground">{String(prop().value)}</Text>}
                  >
                    <Each of={prop().value as string[]} key={(v) => v}>
                      {(v) => (
                        <Badge
                          onPage
                          label={prop().key === "tags" ? `#${v()}` : v()}
                          tone={prop().key === "tags" ? "primary" : "neutral"}
                        />
                      )}
                    </Each>
                  </If>
                </View>
              </View>
            )}
          </Each>
        </View>
      </Surface>
    </If>
  );
}

const IMAGE_MAX_WIDTH = 640;

/** An image in its own proportions, as wide as the note asks. */
function NoteImage(props: { src: string; alt: string; width?: number; most?: number }) {
  const natural = resource(
    () => props.src,
    (src) => Image.getSize(src).catch(() => null),
  );
  const box = () => {
    const size = natural();
    const width = Math.min(props.most ?? IMAGE_MAX_WIDTH, IMAGE_MAX_WIDTH, props.width ?? size?.width ?? 520);
    return { width, aspectRatio: size?.width && size.height ? size.width / size.height : 16 / 9 };
  };
  return (
    <Image
      src={props.src}
      accessibilityLabel={props.alt}
      style={box()}
      class="max-w-full rounded-(--radius-lg) bg-page-card/70 object-contain"
    />
  );
}

/** The width that `|300` or `|300x200` behind an image's name asks for. */
const askedWidth = (hint: string | undefined) => parseInt(hint ?? "", 10) || undefined;

function ObsidianEmbedView(props: { rawInner: string; docPath: string | null; embedded?: boolean; textWidth?: number }) {
  const parts = () => props.rawInner.split("|");
  const target = () => (parts()[0] ?? "").split("#")[0].trim();

  const isImg = () => isImageFile(target());

  const notePath = () => {
    if (isImg()) return null;
    return findNote(target(), props.docPath);
  };

  const embeddedNote = resource(notePath, async (p) => {
    const { body } = extractFrontmatter(await fs.readFile(p, "utf8"));
    return body.slice(0, 1200);
  });

  if (isImg()) {
    const uri = () => resolveImageSource(target(), props.docPath, vaultRoot(props.docPath), vaultAssetIndex(props.docPath));
    return (
      <View class="my-3 gap-1.5">
        <NoteImage src={uri()} alt={target()} width={askedWidth(parts()[1])} most={props.textWidth} />
        <Text class="text-xs text-page-muted-foreground/80">{target()}</Text>
      </View>
    );
  }

  // Notes can embed each other: only the first one is shown.
  if (props.embedded) return <Text class="text-sm text-page-muted-foreground">{target()}</Text>;

  return (
    <Surface variant="page" class="my-2 p-3.5 gap-2">
      <View class="flex-row items-center justify-between gap-2">
        <View class="flex-row items-center gap-2">
          <Icon name="bookOpen" size="xs" tone="page-primary" />
          <Text class="text-xs font-medium text-page-foreground">{target()}</Text>
        </View>
        <Button
          variant="page"
          size="xs"
          label="Open note"
          onPress={() => void openWikilink(target(), props.docPath)}
        />
      </View>
      <If
        when={embeddedNote()}
        else={
          <Text class="text-xs text-page-muted-foreground">
            {notePath() ? "Loading embedded note…" : `Embedded note “${target()}” not found in vault.`}
          </Text>
        }
      >
        {(text) => (
          <MarkdownContent
            source={text()}
            docPath={notePath()}
            isMdx={classifyDocument(notePath() ?? "") === "mdx"}
            compact
            embedded
          />
        )}
      </If>
    </Surface>
  );
}

const MATCH_CLASS = { match: "bg-page-find-match", current: "bg-page-find-current" };

/** The background of a link, tag or expression: `usual`, or that of the match in it. */
function backgroundOf(node: TextViewCustomNode, usual: string): string {
  const found = (node.data as MatchData | undefined)?.match;
  return found ? MATCH_CLASS[found] : usual;
}

/** Unified Markdown / MDX / Obsidian renderer used by Reading view and A4 Page Preview. */
export function MarkdownContent(props: {
  source: string;
  docPath: string | null;
  isMdx?: boolean;
  compact?: boolean;
  includeFrontmatter?: boolean;
  /** It is shown inside another note. */
  embedded?: boolean;
  /** How wide the text is, where that is fixed. No image is wider. */
  textWidth?: number;
  onToggleTask?: (press: NativeTaskPress) => void;
  /** The text to mark. */
  marks?: FindMarks | null;
  /** The current match is shown: `place` is the view to bring into sight. */
  onFound?: (place: ViewRef, found: FoundData) => void;
}) {
  const parsed = computed(() =>
    parseNote(props.source, props.isMdx ?? false, token("page-highlight"), props.includeFrontmatter !== false),
  );
  const document = computed(() => (props.marks ? markMatches(parsed(), props.marks) : parsed()));

  const renderCustom = (node: TextViewCustomNode) => {
    switch (node.name) {
      case "frontmatter":
        return props.includeFrontmatter === false ? (
          <View />
        ) : (
          <FrontmatterCard yaml={node.text ?? ""} compact={props.compact} />
        );
      case "callout":
        return <ObsidianCalloutView node={node} compact={props.compact} rendering={rendering} />;
      case "pagebreak":
        return (
          <View class="my-4 flex-row items-center gap-3">
            <View class="h-px flex-1 bg-page-border/50" />
            <Text class="font-mono text-xs text-page-muted-foreground">Page break</Text>
            <View class="h-px flex-1 bg-page-border/50" />
          </View>
        );
      case "embed": {
        const inner = node.attributes?.["1"] ?? node.text ?? "";
        return <ObsidianEmbedView rawInner={inner} docPath={props.docPath} embedded={props.embedded} textWidth={props.textWidth} />;
      }
      case "wikilink": {
        const { target, label } = wikilinkParts(node);
        const resolved = findNote(target.split("#")[0].trim(), props.docPath) !== null;
        return (
          <Button
            variant="page"
            size="xs"
            onPress={() => void openWikilink(target, props.docPath)}
            class={`inline-flex rounded-(--radius-sm) ${backgroundOf(node, "bg-page-wikilink-bg")} px-1.5 py-0 align-middle`}
          >
            <Text
              class={`text-sm font-medium ${resolved ? "text-page-wikilink" : "text-page-muted-foreground"}`}
            >
              {label}
            </Text>
          </Button>
        );
      }
      case "found": {
        const code = node.children;
        return (
          <View ref={(place) => props.onFound?.(place, node.data as FoundData)} class={code ? "" : "inline-flex size-0"}>
            <If when={code}>{(blocks) => <TextView {...look()} {...rendering} document={{ blocks: blocks() }} />}</If>
          </View>
        );
      }
      case "matchedCode":
        return (
          <Text
            class={`rounded-(--radius-sm) ${backgroundOf(node, "bg-page-code")} px-1.5 py-0.5 font-mono text-xs text-page-foreground`}
          >
            {node.text}
          </Text>
        );
      case "obsTag": {
        const tag = node.attributes?.["1"] ?? "";
        return (
          <View class={`ml-1 inline-flex rounded-(--radius-sm) ${backgroundOf(node, "bg-page-accent")} px-1.5 py-0.5 align-middle`}>
            <Text class="text-xs font-medium text-page-accent-foreground">#{tag}</Text>
          </View>
        );
      }
      case "expression":
        return (
          <Text
            class={`rounded-(--radius-sm) ${backgroundOf(node, "bg-page-code")} px-1.5 py-0.5 font-mono text-xs text-page-primary`}
          >
            {`{${node.text ?? ""}}`}
          </Text>
        );
      default:
        return (
          <Surface variant="page" class="my-2 p-3.5 gap-2">
            <View class="flex-row items-center gap-1.5">
              <Badge onPage label={`<${node.name} />`} tone="example" mono />
            </View>
            <If when={(node.children?.length ?? 0) > 0}>
              <TextView
                {...rendering}
                document={{ blocks: node.children ?? [] }}
                class="gap-1.5 text-sm leading-6 text-page-foreground"
              />
            </If>
          </Surface>
        );
    }
  };

  const renderImage = (image: TextViewImage) => {
    const resolved = resolveImageSource(image.src, props.docPath, vaultRoot(props.docPath), vaultAssetIndex(props.docPath));
    const altParts = (image.alt ?? "").split("|");
    const altText = altParts[0] || "Embedded image";
    const width = typeof image.width === "number" ? image.width : askedWidth(altParts[1]);
    return (
      <View class="my-3 gap-1.5">
        <NoteImage src={resolved} alt={altText} width={width} most={props.textWidth} />
        <If when={altText && altText !== "Embedded image"}>
          <Text class="text-xs text-page-muted-foreground/80">{altText}</Text>
        </If>
      </View>
    );
  };

  const rendering: NoteRendering = {
    renderCustom,
    renderImage,
    onLinkPress: ({ url }) => {
      if (/^https?:|^mailto:/i.test(url)) {
        void openUrl(url).catch(() => {});
      } else {
        void openNoteLink(props.docPath, url);
      }
    },
  };

  const look = (): Pick<TextViewProps, "classes" | "styles" | "codeBlockActions" | "selectable"> => ({
    selectable: true,
    styles: props.compact
      ? undefined
      : {
          paragraph: noteTextStyle(),
          heading1: noteTextStyle(1),
          heading2: noteTextStyle(2),
          heading3: noteTextStyle(3),
          heading4: noteTextStyle(4),
        },
    codeBlockActions: [{ id: "copy", label: "Copy code" }],
    classes: {
      heading: "font-semibold text-page-foreground tracking-tight",
      heading1: props.compact ? "text-xl leading-7 mt-3 first:mt-0" : "mt-6 first:mt-0",
      heading2: props.compact ? "text-base leading-6 mt-3" : "mt-6",
      heading3: props.compact ? "text-sm leading-5 mt-2" : "mt-4",
      paragraph: props.compact ? "text-sm leading-6 text-page-foreground" : "text-page-foreground",
      blockquote: "rounded-(--radius-lg) border-0 bg-page-card/80 py-3 px-4 text-page-muted-foreground",
      codeBlock: "rounded-(--radius-lg) bg-code-bg overflow-hidden",
      // Syntax colors follow the app's appearance, and so does the block behind them.
      codeBlockCode: "p-4 font-mono text-xs leading-6 text-foreground",
      ...INLINE_CLASSES,
      tableGrid: "rounded-(--radius-lg) bg-page-card/35 overflow-hidden",
      tableHead: "bg-page-card/85",
      tableHeaderCell: "px-3.5 py-2.5 text-xs font-medium text-page-muted-foreground",
      tableCell: "px-3.5 py-2.5 text-xs text-page-foreground tabular-nums",
      taskMarker: "rounded-(--radius-sm) border border-page-input bg-page-card",
      taskMarkerChecked: "rounded-(--radius-sm) border border-page-primary bg-page-primary text-page-primary-foreground",
      rule: "my-4 border-t border-page-border/50",
    },
  });

  return (
    <TextView
      {...look()}
      {...rendering}
      document={document()}
      onTaskPress={({ index, checked }) =>
        props.onToggleTask?.({ shown: tasksOf(parsed()).map((task) => task.text), index, checked, firstLine: 0 })
      }
      class={
        props.compact
          ? "gap-2.5 text-sm leading-6 text-page-foreground"
          : "gap-4 text-base leading-7 text-page-foreground"
      }
    />
  );
}

const VIRTUAL_READING_THRESHOLD = 12_000;
/** The room above the note (`pt-6`), and a line of code in it (`leading-6`). */
const PAGE_TOP = 24;
const CODE_LINE_HEIGHT = 24;

interface ReadingChunkStub {
  key: string;
  index: number;
}

/**
 * Calm continuous Reading view for Markdown and MDX documents with a single lightweight top bar.
 * Automatically virtualizes large documents (> 12 KB) via cached native Rust `MarkdownDoc`
 * section chunks so 80 KB–2 MB+ Obsidian notes never marshal off-screen sections into QuickJS.
 */
export function MarkdownReadingView(props: { tabId: string }) {
  const folderHint = computed(() => {
    const p = tabPath(props.tabId);
    const root = vaultRoot(p);
    if (!p || !root) return null;
    if (isInsideFolder(root, p)) {
      const rel = path.dirname(p.slice(root.length).replace(/^[\\/]+/, ""));
      return rel && rel !== "." ? rel : null;
    }
    return null;
  });

  const readMeta = computed(() => {
    const stats = tabDocStats(props.tabId);
    const dir = folderHint();
    const min = `${stats.readingMinutes} min read`;
    return dir ? `${dir} · ${min}` : min;
  });

  const useVirtualized = computed(() => tabMarkdownDoc(props.tabId).len > VIRTUAL_READING_THRESHOLD);

  const chunkStubs = computed<ReadingChunkStub[]>(() => {
    if (!useVirtualized()) return [];
    const count = tabMarkdownDoc(props.tabId).readingChunkCount(3200);
    const stubs = new Array<ReadingChunkStub>(count);
    for (let i = 0; i < count; i++) {
      stubs[i] = { key: `sec-${i}`, index: i };
    }
    return stubs;
  });

  const isMdx = () => tabKind(props.tabId) === "mdx";

  const toggleTask = (press: NativeTaskPress) => {
    if (toggleMarkdownTabTask(props.tabId, press)) return;
    showToast("The checkbox was not changed", {
      description: "Its place in the note is not certain. Change it in Live or Source.",
      tone: "warning",
    });
  };

  /* ── Find ── */

  const find = createNoteFind({
    count: () => (useVirtualized() ? chunkStubs().length : 1),
    sourceAt: (index) =>
      useVirtualized()
        ? (tabMarkdownDoc(props.tabId).readingChunkAt(3200, index)?.markdown ?? "")
        : tabContent(props.tabId),
    isMdx,
  });
  let findInput: InputRef | undefined;
  let scroller: ScrollRef | undefined;
  let list: ListRef | undefined;
  let page: ViewRef | undefined;
  let shownStep = 0;

  const openFind = () => {
    if (find.quiet()) find.close();
    find.open.set(true);
    findInput?.focus();
  };
  const showing = () => activeTabId() === props.tabId && tabViewMode(props.tabId) === "reading";
  bindFindKey(showing, openFind);
  onReveal(props.tabId, showing, find.goToText);

  /** Scrolls until the current match is in sight. `jump` puts a place in the section, in points, at the top of the view. */
  const showMatch = async (
    place: ViewRef,
    found: FoundData,
    section: ViewRef | undefined,
    jump: (top: number) => void,
  ) => {
    // A section that scrolls back into view is made again: only a new step moves the reader.
    if (found.step === shownStep) return;
    shownStep = found.step;
    const [at, start, view] = await Promise.all([place.measure(), section?.measure(), (list ?? scroller)?.measure()]);
    if (!at || !start || !view) return;
    const top = at.pagePosition.y + found.line * CODE_LINE_HEIGHT;
    const height = view.bounds.size.height;
    const inView = top - view.pagePosition.y;
    if (inView < height * 0.1 || inView > height * 0.85) jump(top - start.pagePosition.y - height * 0.35);
  };

  // A section out of view has not been made yet: go there, and it shows its match itself.
  effect(() => {
    const place = find.place();
    const step = find.step();
    if (!place || !useVirtualized()) return;
    const timer = setTimeout(() => {
      if (step !== shownStep) list?.scrollToIndex({ index: place.section, animated: false });
    }, 40);
    return () => clearTimeout(timer);
  });

  return (
    <View class="flex-1 min-h-0 bg-background">
      {/* Quiet top context bar (never repeats the filename from the tab) */}
      <View class="h-10 flex-row items-center justify-between gap-2 px-4">
        <View class="min-w-0 flex-1 flex-row items-center gap-2">
          <Toggle
            pressed={find.open() && !find.quiet()}
            onChange={(on) => (on ? openFind() : find.close())}
            icon="search"
            label="Find"
            size="xs"
            accessibilityLabel="Find in note"
            tooltip={`Find (${keymap.label("mod+f")})`}
          />
          <If when={!isCompactPane(props.tabId)}>
            <Text class="min-w-0 shrink truncate text-xs text-muted-foreground/80">{readMeta()}</Text>
          </If>
        </View>
        <DocumentModeControls tabId={props.tabId} />
      </View>

      <If when={find.open() && !find.quiet()}>
        <FindBar
          ref={(input) => (findInput = input)}
          showing={showing}
          query={find.query()}
          onQueryChange={find.setQuery}
          placeholder="Find in note…"
          count={find.count()}
          current={find.current()}
          onNext={() => find.move(1)}
          onPrevious={() => find.move(-1)}
          onClose={find.close}
        />
      </If>

      <If
        when={useVirtualized()}
        else={
          <Scroll
            ref={(ref) => {
              scroller = ref;
              list = undefined;
            }}
            class="flex-1 min-h-0 bg-page"
            contentClass="px-8 pt-6 pb-28"
          >
            <View ref={(ref) => (page = ref)} style={{ maxWidth: TEXT_WIDTH_PT[settings().textWidth] ?? undefined }} class="mx-auto w-full">
              <MarkdownContent
                source={tabContent(props.tabId)}
                docPath={tabPath(props.tabId)}
                isMdx={isMdx()}
                includeFrontmatter
                marks={find.marksFor(0)}
                onFound={(place, found) =>
                  void showMatch(place, found, page, (top) =>
                    scroller?.scrollTo({ y: Math.max(0, top + PAGE_TOP), animated: false }),
                  )
                }
                onToggleTask={toggleTask}
              />
            </View>
          </Scroll>
        }
      >
        <List
          ref={(ref) => (list = ref)}
          each={chunkStubs()}
          keyExtractor={(c: ReadingChunkStub) => c.key}
          estimatedItemSize={420}
          class="flex-1 min-h-0 bg-page"
          contentClass="px-8 pt-6 pb-28 gap-4"
        >
          {(stub) => {
            const chunk = () => tabMarkdownDoc(props.tabId).readingChunkAt(3200, stub().index);
            let section: ViewRef | undefined;
            return (
              <View ref={(ref) => (section = ref)} style={{ maxWidth: TEXT_WIDTH_PT[settings().textWidth] ?? undefined }} class="mx-auto w-full">
                <MarkdownContent
                  source={chunk()?.markdown ?? ""}
                  docPath={tabPath(props.tabId)}
                  isMdx={isMdx()}
                  includeFrontmatter={chunk()?.hasFrontmatter ?? false}
                  marks={find.marksFor(stub().index)}
                  onFound={(place, found) =>
                    void showMatch(place, found, section, (top) =>
                      list?.scrollToIndex({ index: stub().index, viewOffset: -top, animated: false }),
                    )
                  }
                  onToggleTask={(press) =>
                    toggleTask({ ...press, firstLine: chunk()?.firstLine ?? 0, endLine: chunk()?.endLine })
                  }
                />
              </View>
            );
          }}
        </List>
      </If>
    </View>
  );
}
