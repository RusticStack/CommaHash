import type { NativeWordPage } from "commahash-native";
import { effect, signal, untracked, View } from "nsh";
import { Button, Dialog, Field, Select, Switch } from "../../ui";
import { marginsFrom, orient, PAPERS, paperOf } from "./pageSetup";

/** The paper, its margins, and what every page repeats. */
export function WordPageSetup(props: {
  open: boolean;
  page: NativeWordPage;
  onClose: () => void;
  onApply: (page: NativeWordPage) => void;
}) {
  const page = signal(untracked(() => props.page));
  const margins = signal({ top: "", bottom: "", left: "", right: "" });
  const inCentimeters = (points: number) => String(Math.round((points / 72) * 254) / 100);
  effect(() => {
    if (!props.open) return;
    const now = props.page;
    page.set(now);
    margins.set({
      top: inCentimeters(now.marginTop),
      bottom: inCentimeters(now.marginBottom),
      left: inCentimeters(now.marginLeft),
      right: inCentimeters(now.marginRight),
    });
  });
  const read = () => marginsFrom(margins(), page());
  const isLandscape = () => page().widthPt > page().heightPt;
  const change = (next: Partial<NativeWordPage>) => page.update((now) => ({ ...now, ...next }));
  const margin = (side: "top" | "bottom" | "left" | "right", label: string) => (
    <View class="flex-1">
      <Field label={label} value={margins()[side]} onChange={(value) => margins.update((now) => ({ ...now, [side]: value }))} size="sm" />
    </View>
  );

  return (
    <Dialog
      open={props.open}
      onOpenChange={(open) => !open && props.onClose()}
      title="Page setup"
      testID="word-page-setup"
      footer={
        <>
          <Button variant="ghost" label="Cancel" onPress={props.onClose} />
          <Button
            variant="primary"
            label="Apply"
            disabled={!read().margins}
            onPress={() => {
              const { margins: checked } = read();
              if (checked) props.onApply({ ...page(), ...checked });
            }}
          />
        </>
      }
    >
      <View class="gap-4">
        <View class="flex-row gap-2">
          <Select
            class="flex-1"
            size="md"
            accessibilityLabel="Paper size"
            items={[...PAPERS.map(({ name }) => ({ value: name, label: name })), ...(paperOf(page()) ? [] : [{ value: "", label: "Custom" }])]}
            value={paperOf(page())?.name ?? ""}
            onChange={(name) => {
              const paper = PAPERS.find((one) => one.name === name);
              if (paper) change(orient(paper, isLandscape()));
            }}
          />
          <Select
            class="flex-1"
            size="md"
            accessibilityLabel="Orientation"
            items={[{ value: "portrait", label: "Portrait" }, { value: "landscape", label: "Landscape" }]}
            value={isLandscape() ? "landscape" : "portrait"}
            onChange={(way) => change(orient(page(), way === "landscape"))}
          />
        </View>
        <View class="flex-row gap-2">
          {margin("top", "Top (cm)")}
          {margin("bottom", "Bottom (cm)")}
          {margin("left", "Left (cm)")}
          {margin("right", "Right (cm)")}
        </View>
        <Field label="Header" value={page().headerText} onChange={(headerText) => change({ headerText })} size="sm" error={null} />
        <Field label="Footer" value={page().footerText} onChange={(footerText) => change({ footerText })} size="sm" error={read().error} />
        <Switch checked={page().pageNumbers} label="Page numbers" onChange={(pageNumbers) => change({ pageNumbers })} />
      </View>
    </Dialog>
  );
}
