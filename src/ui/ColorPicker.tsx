import { signal, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Button, IconButton } from "./Button";
import type { IconName } from "./Icon";
import { motionClass } from "./motion";
import { Popover, Tooltip } from "./Overlays";

export interface ColorSwatch {
  /** The color itself: what the user picks is data, not a color of the app. */
  value: string;
  label: string;
}

/** An icon button that opens a small palette. */
export function ColorPicker(props: {
  icon: IconName;
  accessibilityLabel: string;
  value: string | null;
  swatches: ColorSwatch[];
  /** What going without a color is called: "Automatic", "No highlight". */
  clearLabel: string;
  testID?: string;
  onPick: (value: string | null) => void;
}) {
  const isOpen = signal(false);
  const pick = (value: string | null) => {
    isOpen.set(false);
    props.onPick(value);
  };
  return (
    <Popover
      open={isOpen()}
      onOpenChange={isOpen.set}
      class="gap-2"
      trigger={
        <IconButton
          icon={props.icon}
          selected={isOpen()}
          accessibilityLabel={props.accessibilityLabel}
          tooltip={props.accessibilityLabel}
          testID={props.testID}
        />
      }
    >
      <View class="gap-2">
        <View class="w-[164px] flex-row flex-wrap gap-1.5">
          <Each of={props.swatches} key={(swatch: ColorSwatch) => swatch.value}>
            {(swatch) => (
              <BaseButton
                accessibilityLabel={swatch().label}
                selected={props.value?.toLowerCase() === swatch().value}
                tooltip={<Tooltip text={swatch().label} />}
                onPress={() => pick(swatch().value)}
                style={{ backgroundColor: swatch().value }}
                class={`size-6 rounded-(--radius-sm) border border-border hover:border-foreground selected:outline-2 selected:outline-primary selected:outline-offset-1 focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-1 ${motionClass.iconControl}`}
              />
            )}
          </Each>
        </View>
        <Button variant="ghost" size="sm" label={props.clearLabel} onPress={() => pick(null)} />
      </View>
    </Popover>
  );
}
