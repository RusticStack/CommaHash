import { Text, View, type JSX } from "nsh";
import { defineExtension, type RichExtension, type RichNodeViewProps } from "nsh/base";
import { Icon } from "../../ui";

const ring = (props: RichNodeViewProps) => (props.selected ? "outline-2 outline-page-primary" : "");

function PageBreakView(props: RichNodeViewProps) {
  return (
    <View accessibilityLabel="Page break" class={`flex-row items-center gap-2 rounded-(--radius-sm) py-1 ${ring(props)}`}>
      <View class="h-px flex-1 bg-page-border" />
      <Text class="text-xs text-page-muted-foreground">Page break</Text>
      <View class="h-px flex-1 bg-page-border" />
    </View>
  );
}

/** What the file has and the editor cannot change: it says what it is, and stays in the file as it was. */
function KeptBlockView(props: RichNodeViewProps) {
  return (
    <View
      accessibilityLabel={`${props.node.attrs.label}, kept as it is`}
      class={`my-1 flex-row items-start gap-2 rounded-(--radius) border border-page-border bg-page-card px-3 py-2 ${ring(props)}`}
    >
      <Icon name="layers" size="sm" tone="page-muted-foreground" />
      <View class="min-w-0 flex-1 gap-0.5">
        <Text class="text-xs font-medium text-page-muted-foreground">{String(props.node.attrs.label)}</Text>
        <If when={props.node.attrs.text}>
          {(text) => <Text class="text-sm text-page-foreground">{String(text())}</Text>}
        </If>
      </View>
    </View>
  );
}

function KeptInlineView(props: RichNodeViewProps) {
  return (
    <View
      accessibilityLabel={`${props.node.attrs.label}, kept as it is`}
      class={`rounded-(--radius-sm) bg-page-muted px-1 ${ring(props)}`}
    >
      <Text class="text-sm text-page-foreground">{String(props.node.attrs.text || props.node.attrs.label)}</Text>
    </View>
  );
}

const kept = (name: string, isInline: boolean, view: (props: RichNodeViewProps) => JSX.Element) =>
  defineExtension({
    name,
    node: {
      group: isInline ? "inline" : "block",
      inline: isInline,
      atom: true,
      attrs: { id: { default: "" }, label: { default: "" }, text: { default: "" } },
    },
    addNodeView: () => view,
  });

/** How the parts of a Word document that are not text are drawn. */
export const wordNodeViews: RichExtension[] = [
  defineExtension({
    name: "pageBreak",
    node: { group: "block", atom: true, attrs: { src: { default: null } } },
    addNodeView: () => PageBreakView,
  }),
  kept("docxBlock", false, KeptBlockView),
  kept("docxInline", true, KeptInlineView),
];
