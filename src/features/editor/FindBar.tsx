import { effect, keymap, signal, Text, View, type InputRef, type JSX } from "nsh";
import { dialogOpen } from "../../store";
import { Button, IconButton, Input } from "../../ui";
import type { SessionFind } from "./sessionFind";

/** Runs `find` on Ctrl+F while `showing()`: a view of a tab stays mounted while another one covers it. */
export function bindFindKey(showing: () => boolean, find: () => void): void {
  effect(() => {
    if (!showing()) return;
    // The Live editor binds every Ctrl and Cmd key while it has the focus.
    return keymap.bind("mod+f", () => !dialogOpen() && find(), { overFocused: true });
  });
}

/** The bar that finds text in the view under it. It has the focus when it opens. */
export function FindBar(props: {
  /** Whether its view is the one the user works in: the others keep their bar open, and its keys are not for them. */
  showing: () => boolean;
  query: string;
  onQueryChange: (query: string) => void;
  placeholder: string;
  count: number;
  /** Which match the user is at, from 0, or null before the first step to one. */
  current?: number | null;
  onNext: () => void;
  onPrevious: () => void;
  onClose: () => void;
  ref?: (input: InputRef) => void;
  /** More controls, after the arrows. */
  children?: JSX.Element;
}) {
  const keys: [string, () => void][] = [
    ["escape", () => props.onClose()],
    ["f3", () => props.onNext()],
    ["shift+f3", () => props.onPrevious()],
    ["shift+enter", () => props.onPrevious()],
  ];
  effect(() => {
    if (!props.showing()) return;
    const unbind = keys.map(([key, run]) => keymap.bind(key, run, { when: "always" }));
    return () => unbind.forEach((stop) => stop());
  });

  return (
    <View class="mx-4 mb-2 flex-row flex-wrap items-center gap-2 rounded-(--radius) bg-card/85 px-3 py-2">
      <Input
        ref={(input) => props.ref?.(input)}
        variant="soft"
        value={props.query}
        onChange={props.onQueryChange}
        onSubmit={props.onNext}
        leadingIcon="search"
        placeholder={props.placeholder}
        accessibilityLabel="Find text"
        size="xs"
        autoFocus
        autoCorrect={false}
        class="w-52"
      />
      <IconButton
        icon="arrowUp"
        size="xs"
        accessibilityLabel="Previous match"
        tooltip={`Previous match (${keymap.label("shift+f3")})`}
        disabled={props.count === 0}
        onPress={props.onPrevious}
      />
      <IconButton
        icon="arrowDown"
        size="xs"
        accessibilityLabel="Next match"
        tooltip={`Next match (${keymap.label("f3")})`}
        disabled={props.count === 0}
        onPress={props.onNext}
      />
      {props.children}
      <Text class="font-mono text-xs tabular-nums text-muted-foreground">
        {props.current != null && props.count > 0
          ? `${props.current + 1} / ${props.count}`
          : props.query.trim()
            ? `${props.count} ${props.count === 1 ? "match" : "matches"}`
            : ""}
      </Text>
      <IconButton icon="x" size="xs" accessibilityLabel="Close find bar" onPress={props.onClose} />
    </View>
  );
}

/** What a `FindBar` has for replacing. */
export function ReplaceControls(props: {
  disabled: boolean;
  onReplace: (text: string) => void;
  onReplaceAll: (text: string) => void;
}) {
  const text = signal("");
  return (
    <>
      <Input
        variant="soft"
        value={text()}
        onChange={text.set}
        placeholder="Replace with…"
        accessibilityLabel="Replace text"
        size="xs"
        class="w-44"
      />
      <Button variant="secondary" size="xs" label="Replace" disabled={props.disabled} onPress={() => props.onReplace(text())} />
      <Button variant="secondary" size="xs" label="All" disabled={props.disabled} onPress={() => props.onReplaceAll(text())} />
    </>
  );
}

/** The bar for a rich editor's `createSessionFind`. */
export function SessionFindBar(props: { find: SessionFind; showing: () => boolean; placeholder: string }) {
  return (
    <If when={props.find.isOpen()}>
      <FindBar
        ref={(input) => props.find.takeInput(input)}
        showing={props.showing}
        query={props.find.query()}
        onQueryChange={(query) => props.find.setQuery(query)}
        placeholder={props.placeholder}
        count={props.find.count()}
        current={props.find.current()}
        onNext={() => props.find.step(1)}
        onPrevious={() => props.find.step(-1)}
        onClose={() => props.find.close()}
      >
        <ReplaceControls
          disabled={props.find.count() === 0}
          onReplace={(text) => props.find.replace(text)}
          onReplaceAll={(text) => props.find.replaceAll(text)}
        />
      </FindBar>
    </If>
  );
}
