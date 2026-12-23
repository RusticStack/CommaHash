import { signal, View } from "nsh";

const SHORTEST_THUMB = 28;

/** The scroll bar of a view that scrolls itself. Its length stands for `content`, the thumb for `viewport`. */
export function ScrollTrack(props: {
  axis: "horizontal" | "vertical";
  offset: number;
  viewport: number;
  content: number;
  onScroll: (offset: number) => void;
  /** Where it is and how long: `absolute …`. */
  class?: string;
}) {
  const length = signal(0);
  const isDragging = signal(false);
  const isAcross = () => props.axis === "horizontal";
  const thumb = () => Math.min(length(), Math.max(SHORTEST_THUMB, (length() * props.viewport) / Math.max(1, props.content)));
  const start = () =>
    (Math.max(0, length() - thumb()) * Math.min(1, props.offset / Math.max(1, props.content - props.viewport))) || 0;

  /** Where the drag began, and what one point of it scrolls. */
  let drag = { place: 0, offset: 0, scale: 0 };

  return (
    <If when={props.content > props.viewport + 0.5}>
      <View
        class={`group ${isAcross() ? "h-3 flex-row" : "w-3"} ${props.class ?? ""}`}
        accessibilityElementsHidden
        onLayout={({ bounds }) => length.set(isAcross() ? bounds.size.width : bounds.size.height)}
        onStartShouldSetResponder={() => true}
        onResponderTerminationRequest={() => false}
        onResponderGrant={(event) => {
          const place = isAcross() ? event.locationX : event.locationY;
          const scale = (props.content - props.viewport) / Math.max(1, length() - thumb());
          let offset = props.offset;
          if (place < start() || place > start() + thumb()) {
            offset = Math.max(0, (place - thumb() / 2) * scale);
            props.onScroll(offset);
          }
          drag = { place: isAcross() ? event.pageX : event.pageY, offset, scale };
          isDragging.set(true);
          return true;
        }}
        onResponderMove={(event) =>
          props.onScroll(Math.max(0, drag.offset + ((isAcross() ? event.pageX : event.pageY) - drag.place) * drag.scale))
        }
        onResponderRelease={() => isDragging.set(false)}
        onResponderTerminate={() => isDragging.set(false)}
      >
        <View
          class={`pointer-events-none absolute rounded-(--radius-full) bg-page-muted-foreground transition-opacity duration-150 ${
            isAcross() ? "bottom-[3px] h-1.5" : "right-[3px] w-1.5"
          } ${isDragging() ? "opacity-80" : "opacity-35 group-hover:opacity-60"}`}
          style={isAcross() ? { left: start(), width: thumb() } : { top: start(), height: thumb() }}
        />
      </View>
    </If>
  );
}
