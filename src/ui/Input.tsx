import { signal, Text, View, type InputRef, type TextStyle, type ViewRef } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { Icon, type IconName } from "./Icon";
import type { ControlSize } from "./Button";

const INPUT_SIZE: Record<ControlSize, string> = {
  xs: "min-h-6 px-2 text-xs rounded-(--radius-sm)",
  sm: "min-h-7 px-2.5 text-xs rounded-(--radius)",
  md: "min-h-8 px-3 text-sm rounded-(--radius)",
  lg: "min-h-9 px-3 text-sm rounded-(--radius)",
};

export interface InputProps {
  /** Controlled text value. */
  value: string;
  /** Change callback receiving the new string. */
  onChange: (value: string) => void;
  /** Optional submit callback (Enter key). */
  onSubmit?: () => void;
  /** Placeholder example hint (never a substitute for a visible label). */
  placeholder?: string;
  /** Accessible name for screen readers. */
  accessibilityLabel: string;
  /** Element describing help or validation text. */
  accessibilityDescribedBy?: ViewRef | null;
  /** Unified control size scale. */
  size?: ControlSize;
  /**
   * `soft`: a borderless inset surface for quiet inline filters. `page`: on the document page, which has its own
   * colors. `cell`: in the place of a table's cell, which it fills.
   */
  variant?: "default" | "soft" | "page" | "cell";
  /** Whether Return leaves the focus where it is, for what `onSubmit` does next. */
  keepsFocus?: boolean;
  onFocus?: () => void;
  onBlur?: () => void;
  /** Leading icon inside the input box. */
  leadingIcon?: IconName;
  /** Whether the value is currently invalid. */
  invalid?: boolean;
  /** Disabled state. */
  disabled?: boolean;
  /** Read-only state. */
  readOnly?: boolean;
  /** Multiline textarea mode. */
  multiline?: boolean;
  /** Focus immediately when mounted (e.g. search bar). */
  autoFocus?: boolean;
  /** Whether the system checks and corrects the spelling (default true). */
  autoCorrect?: boolean;
  /** Monospace font for paths / code inputs. */
  mono?: boolean;
  /** Optional test ID. */
  testID?: string;
  /** Ref handle for programmatic focus. */
  ref?: InputRef | ((node: InputRef) => void);
  /** Layout classes (w-*, flex-1). */
  class?: string;
}

/** Styled text input wrapping `nsh/base`'s Input. */
export function Input(props: InputProps) {
  const size = () => props.size ?? "md";
  const soft = () => props.variant === "soft";
  return (
    <View
      class={`flex-row items-center gap-2 border transition-colors duration-100 focus-within:border-ring/70 ${
        props.invalid
          ? "border-destructive bg-background"
          : soft()
            ? "border-transparent bg-muted/65 focus-within:bg-background"
            : props.variant === "page"
              ? "border-page-input bg-page"
              : props.variant === "cell"
                ? "border-transparent bg-page"
                : "border-input/80 bg-card/65 focus-within:bg-background"
      } ${props.disabled ? "opacity-50" : ""} ${
        props.multiline
          ? "min-h-20 items-start py-2 px-3 rounded-(--radius)"
          : props.variant === "cell"
            ? "flex-1 px-[13px]"
            : INPUT_SIZE[size()]
      } ${props.class ?? ""}`}
    >
      <If when={props.leadingIcon}>
        {(name) => <Icon name={name()} size="sm" tone="muted-foreground" />}
      </If>
      <BaseInput
        ref={props.ref}
        value={props.value}
        onChange={({ value }) => props.onChange(value)}
        onSubmit={() => props.onSubmit?.()}
        submitBehavior={props.keepsFocus ? "submit" : undefined}
        onFocus={() => props.onFocus?.()}
        onBlur={() => props.onBlur?.()}
        placeholder={props.placeholder}
        accessibilityLabel={props.accessibilityLabel}
        accessibilityState={{ invalid: !!props.invalid }}
        accessibilityDescribedBy={props.accessibilityDescribedBy ?? null}
        multiline={props.multiline}
        disabled={props.disabled}
        readonly={props.readOnly}
        autoFocus={props.autoFocus}
        autoCorrect={props.autoCorrect}
        testID={props.testID}
        class={`flex-1 min-w-0 ${
          props.variant === "page" || props.variant === "cell"
            ? "text-page-foreground placeholder:text-page-muted-foreground"
            : "text-foreground placeholder:text-muted-foreground"
        } ${
          props.mono ? "font-mono text-xs" : size() === "xs" || size() === "sm" ? "text-xs" : "text-sm"
        }`}
      />
    </View>
  );
}

/**
 * The field a spreadsheet types into. It lies over the selected cell all the time, so that a key goes straight into it,
 * and is only seen while the cell is edited. It has the look of the cell and no other.
 */
export function CellField(props: {
  value: string;
  onChange: (value: string) => void;
  onSelectionChange: (selection: { start: number; end: number }) => void;
  /** How high its lines are together. */
  onHeightChange: (height: number) => void;
  onFocus: () => void;
  onBlur: () => void;
  shown: boolean;
  accessibilityLabel: string;
  testID?: string;
  ref: (node: InputRef) => void;
  /** The look of the cell, which is data of the file. */
  look: TextStyle;
  background?: string;
}) {
  return (
    <View
      class={`flex-1 bg-page outline-2 outline-page-primary ${props.shown ? "opacity-100 shadow-md" : "pointer-events-none opacity-0"}`}
      style={props.background ? { backgroundColor: props.background } : undefined}
    >
      <BaseInput
        ref={props.ref}
        value={props.value}
        onChange={({ value }) => props.onChange(value)}
        onSelectionChange={({ start, end }) => props.onSelectionChange({ start, end })}
        onContentSizeChange={({ size }) => props.onHeightChange(size.height)}
        onFocus={() => props.onFocus()}
        onBlur={() => props.onBlur()}
        accessibilityLabel={props.accessibilityLabel}
        multiline
        autoCorrect={false}
        testID={props.testID}
        style={props.look}
        class="flex-1 px-[3px] text-page-foreground"
      />
    </View>
  );
}

/** The field of a formula bar: one line high, and higher while what is typed has more. */
export function FormulaField(props: {
  value: string;
  onChange: (value: string) => void;
  onSelectionChange: (selection: { start: number; end: number }) => void;
  onFocus: () => void;
  onBlur: () => void;
  accessibilityLabel: string;
  testID?: string;
  ref: (node: InputRef) => void;
}) {
  const height = signal(0);
  return (
    <View class="min-w-0 flex-1 rounded-(--radius) border border-transparent bg-muted/65 px-2.5 py-1 transition-colors duration-100 focus-within:border-ring/70 focus-within:bg-background">
      <BaseInput
        ref={props.ref}
        value={props.value}
        onChange={({ value }) => props.onChange(value)}
        onSelectionChange={({ start, end }) => props.onSelectionChange({ start, end })}
        onContentSizeChange={({ size }) => height.set(size.height)}
        onFocus={() => props.onFocus()}
        onBlur={() => props.onBlur()}
        accessibilityLabel={props.accessibilityLabel}
        multiline
        autoCorrect={false}
        testID={props.testID}
        style={{ height: Math.min(80, Math.max(18, height())) }}
        class="text-xs text-foreground"
      />
    </View>
  );
}

export interface TextareaProps extends Omit<InputProps, "multiline" | "leadingIcon"> {}

/** Styled multiline textarea wrapping `src/ui/Input`. */
export function Textarea(props: TextareaProps) {
  return (
    <Input
      value={props.value}
      onChange={props.onChange}
      onSubmit={props.onSubmit}
      placeholder={props.placeholder}
      accessibilityLabel={props.accessibilityLabel}
      accessibilityDescribedBy={props.accessibilityDescribedBy}
      size={props.size}
      invalid={props.invalid}
      disabled={props.disabled}
      readOnly={props.readOnly}
      autoFocus={props.autoFocus}
      mono={props.mono}
      testID={props.testID}
      ref={props.ref}
      class={props.class}
      multiline
    />
  );
}

export interface FieldProps {
  /** Visible label above the field (also used as accessibilityLabel). */
  label: string;
  /** Controlled text value. */
  value: string;
  /** Change handler. */
  onChange: (value: string) => void;
  /** Optional submit handler. */
  onSubmit?: () => void;
  /** Validation error message (shown in destructive tone). */
  error?: string | null;
  /** Optional helper description below the field. */
  help?: string;
  /** Example placeholder text. */
  placeholder?: string;
  /** Unified control size scale. */
  size?: ControlSize;
  /** Multiline mode. */
  multiline?: boolean;
  /** Monospace font for paths/identifiers. */
  mono?: boolean;
  /** Disabled state. */
  disabled?: boolean;
  /** Optional test ID. */
  testID?: string;
  /** Input ref callback. */
  ref?: InputRef | ((node: InputRef) => void);
  /** Layout classes. */
  class?: string;
}

/** Form field with visible label, input control, and accessible help/error line. */
export function Field(props: FieldProps) {
  const descRef = signal<ViewRef>();
  const message = () => props.error ?? props.help;
  return (
    <View class={`gap-1.5 ${props.class ?? ""}`}>
      <Text class="text-xs font-medium text-foreground">{props.label}</Text>
      <Input
        ref={props.ref}
        value={props.value}
        onChange={props.onChange}
        onSubmit={props.onSubmit}
        placeholder={props.placeholder}
        accessibilityLabel={props.label}
        accessibilityDescribedBy={message() ? descRef() ?? null : null}
        size={props.size ?? "md"}
        invalid={!!props.error}
        multiline={props.multiline}
        mono={props.mono}
        disabled={props.disabled}
        testID={props.testID}
      />
      <If when={message()}>
        {(msg) => (
          <Text
            ref={descRef}
            class={`text-xs ${props.error ? "text-destructive" : "text-muted-foreground"}`}
          >
            {msg()}
          </Text>
        )}
      </If>
    </View>
  );
}
