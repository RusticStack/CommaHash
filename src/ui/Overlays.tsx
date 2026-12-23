import {
  cleanup,
  effect,
  Overlay,
  platform,
  reduceMotion,
  signal,
  Text,
  View,
  type JSX,
  type ViewRef,
} from "nsh";
import {
  AlertDialog,
  Button as BaseButton,
  ContextMenu as BaseContextMenu,
  Dialog as BaseDialog,
  Menu as BaseMenu,
  MenuItem as BaseMenuItem,
  MenuSeparator as BaseMenuSeparator,
  Popover as BasePopover,
  Sheet as BaseSheet,
  Submenu as BaseSubmenu,
  Toast as BaseToast,
  ToastManager,
  ToastStack as BaseToastStack,
  Tooltip as BaseTooltip,
  type Align,
  type AlertDialogAction,
  type Placement,
  type ToastEntry,
} from "nsh/base";
import { Icon, type ColorToken, type IconName } from "./Icon";
import { motionClass } from "./motion";

/** Unified popup surface treatment shared across Menu, ContextMenu, Popover, and Select. */
export const POPUP_SURFACE_CLASS =
  "rounded-(--radius-lg) border border-border/65 bg-popover p-1.5 shadow-xl";

/** Unified MenuItem row class shared across Menu and ContextMenu. */
export const MENU_ITEM_CLASS =
  "group flex-row items-center gap-2.5 rounded-(--radius) px-2.5 py-1.5 text-sm text-popover-foreground hover:bg-muted/75 focus:bg-muted/75 active:bg-secondary disabled:opacity-40 data-destructive:text-destructive data-destructive:hover:bg-danger-soft data-destructive:focus:bg-danger-soft";

/** Tooltip bubble matching the app's unified popover tokens. */
export function Tooltip(props: { text: string; placement?: Placement }) {
  return (
    <BaseTooltip
      placement={props.placement ?? "bottom"}
      offset={6}
      startingClass={motionClass.tooltipStarting}
      endingClass={motionClass.tooltipEnding}
      class={`rounded-(--radius) border border-border/60 bg-popover px-2.5 py-1 shadow-md ${motionClass.popup}`}
    >
      <Text class="text-xs text-popover-foreground">{props.text}</Text>
    </BaseTooltip>
  );
}

export interface DialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description?: string;
  width?: "sm" | "md" | "lg";
  children: JSX.Element;
  footer?: JSX.Element;
  testID?: string;
}

const DIALOG_WIDTH = {
  sm: "w-[380px]",
  md: "w-[480px]",
  lg: "w-[580px]",
} as const;

/** Titled modal Dialog wrapping `nsh/base`'s Dialog with focus trapping and desktop/mobile backdrop rules. */
export function Dialog(props: DialogProps) {
  return (
    <BaseDialog
      open={props.open}
      onOpenChange={(e) => props.onOpenChange(e.open)}
      accessibilityLabel={props.title}
      accessibilityDescription={props.description}
      animation={reduceMotion() ? "none" : "fade"}
      backdropClass={platform.desktop ? "bg-sidebar/60" : "bg-sidebar/75"}
      testID={props.testID}
      class={`m-auto max-w-full gap-4 rounded-(--radius-lg) border border-border/65 bg-popover p-5 shadow-xl ${DIALOG_WIDTH[props.width ?? "md"]}`}
    >
      <View class="gap-1">
        <Text role="header" class="text-base font-semibold text-popover-foreground">
          {props.title}
        </Text>
        <If when={props.description}>
          {(desc) => <Text class="text-sm text-muted-foreground">{desc()}</Text>}
        </If>
      </View>
      {props.children}
      <If when={props.footer}>
        {(footer) => <View class="flex-row items-center justify-end gap-2 pt-1">{footer()}</View>}
      </If>
    </BaseDialog>
  );
}

/** Command-palette style frameless modal container wrapping `nsh/base`'s Dialog. */
export function ModalSurface(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  accessibilityLabel: string;
  width?: "md" | "lg";
  children: JSX.Element;
  testID?: string;
}) {
  return (
    <BaseDialog
      open={props.open}
      onOpenChange={(e) => props.onOpenChange(e.open)}
      accessibilityLabel={props.accessibilityLabel}
      animation={reduceMotion() ? "none" : "fade"}
      backdropClass={platform.desktop ? "bg-sidebar/60" : "bg-sidebar/75"}
      testID={props.testID}
      class={`mx-auto mt-20 max-w-full overflow-hidden rounded-(--radius-lg) border border-border/65 bg-popover shadow-xl ${
        props.width === "lg" ? "w-[620px]" : "w-[520px]"
      }`}
    >
      {props.children}
    </BaseDialog>
  );
}

export interface SheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  side?: Placement;
  children: JSX.Element;
  footer?: JSX.Element;
}

/** Edge-anchored supplementary Sheet wrapping `nsh/base`'s Sheet. */
export function Sheet(props: SheetProps) {
  return (
    <BaseSheet
      open={props.open}
      onOpenChange={(e) => props.onOpenChange(e.open)}
      side={props.side ?? "right"}
      accessibilityLabel={props.title}
      backdropClass="bg-foreground/20"
      popupClass="w-[380px] max-w-full border-l border-border bg-popover shadow-xl"
      footer={props.footer}
      footerClass="flex-row justify-end gap-2 border-t border-border px-4 py-3"
    >
      <View class="flex-1 gap-4 p-4">
        <Text role="header" class="text-base font-semibold text-popover-foreground">
          {props.title}
        </Text>
        {props.children}
      </View>
    </BaseSheet>
  );
}

export interface MenuProps {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  placement?: Placement;
  align?: Align;
  trigger: JSX.Element;
  children: JSX.Element;
}

/** Anchored dropdown Menu wrapping `nsh/base`'s Menu with unified popup surface and motion. */
export function Menu(props: MenuProps) {
  return (
    <BaseMenu
      open={props.open}
      onOpenChange={(e) => props.onOpenChange?.(e.open)}
      placement={props.placement ?? "bottom"}
      align={props.align ?? "start"}
      offset={4}
      popupClass={`min-w-48 ${POPUP_SURFACE_CLASS} ${motionClass.popup}`}
      popupStartingClass={motionClass.popupStarting}
      popupEndingClass={motionClass.popupEnding}
      backdropClass="bg-foreground/30"
      trigger={props.trigger}
    >
      {props.children}
    </BaseMenu>
  );
}

export interface MenuItemProps {
  label: string;
  icon?: IconName;
  shortcut?: string;
  checked?: boolean;
  disabled?: boolean;
  destructive?: boolean;
  onSelect: () => void;
}

/** Styled MenuItem wrapping `nsh/base`'s MenuItem. */
export function MenuItem(props: MenuItemProps) {
  return (
    <BaseMenuItem
      checked={props.checked}
      disabled={props.disabled}
      destructive={props.destructive}
      onSelect={props.onSelect}
      class={MENU_ITEM_CLASS}
      indicatorClass="size-4 items-center justify-center opacity-0 checked:opacity-100"
      indicator={<Icon name="check" size="xs" tone="primary" />}
    >
      <If when={props.icon}>
        {(name) => (
          <Icon
            name={name()}
            size="sm"
            tone={props.destructive ? "destructive" : "muted-foreground"}
          />
        )}
      </If>
      <Text class="flex-1 text-xs font-medium text-popover-foreground group-data-destructive:text-destructive">
        {props.label}
      </Text>
      <If when={props.shortcut}>
        {(sc) => <Text class="font-mono text-xs text-muted-foreground">{sc()}</Text>}
      </If>
    </BaseMenuItem>
  );
}

/** Hairline separator inside Menu / ContextMenu. */
export function MenuSeparator() {
  return <BaseMenuSeparator class="my-1 h-px bg-border" />;
}

/** Cascading Submenu wrapping `nsh/base`'s Submenu (never inline accordion). */
export function Submenu(props: {
  label: string;
  icon?: IconName;
  children: JSX.Element;
}) {
  return (
    <BaseSubmenu
      offset={4}
      trigger={
        <View class={MENU_ITEM_CLASS}>
          <If when={props.icon}>
            {(name) => <Icon name={name()} size="sm" tone="muted-foreground" />}
          </If>
          <Text class="flex-1 text-xs font-medium text-popover-foreground">{props.label}</Text>
          <Icon name="chevronRight" size="xs" tone="muted-foreground" />
        </View>
      }
      back={
        <View class={MENU_ITEM_CLASS}>
          <Icon name="chevronLeft" size="xs" tone="muted-foreground" />
          <Text class="text-xs font-medium text-popover-foreground">{props.label}</Text>
        </View>
      }
    >
      {props.children}
    </BaseSubmenu>
  );
}

/** Context menu wrapping `nsh/base`'s ContextMenu. */
export function ContextMenu(props: {
  trigger: JSX.Element;
  children: JSX.Element;
  disabled?: boolean;
}) {
  return (
    <BaseContextMenu
      disabled={props.disabled}
      offset={4}
      popupClass={`min-w-48 ${POPUP_SURFACE_CLASS} ${motionClass.popup}`}
      popupStartingClass={motionClass.popupStarting}
      popupEndingClass={motionClass.popupEnding}
      backdropClass="bg-foreground/30"
      trigger={props.trigger}
    >
      {props.children}
    </BaseContextMenu>
  );
}

/** Anchored contextual Popover wrapping `nsh/base`'s Popover. */
export function Popover(props: {
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  placement?: Placement;
  align?: Align;
  trigger: JSX.Element;
  children: JSX.Element;
  class?: string;
}) {
  return (
    <BasePopover
      open={props.open}
      onOpenChange={(e) => props.onOpenChange?.(e.open)}
      placement={props.placement ?? "bottom"}
      align={props.align ?? "start"}
      offset={6}
      popupClass={`${POPUP_SURFACE_CLASS} p-3 ${motionClass.popup} ${props.class ?? ""}`}
      popupStartingClass={motionClass.popupStarting}
      popupEndingClass={motionClass.popupEnding}
      trigger={props.trigger}
    >
      {props.children}
    </BasePopover>
  );
}

/** A popup for what is being typed in `anchor`, which keeps the keyboard focus. */
export function TypingHint(props: { anchor: ViewRef | null; testID?: string; children: JSX.Element }) {
  return (
    <Overlay
      anchor={props.anchor}
      placement="bottom"
      align="start"
      offset={6}
      margin={8}
      testID={props.testID}
      class={`max-w-96 ${POPUP_SURFACE_CLASS}`}
    >
      {props.children}
    </Overlay>
  );
}

/** One of the choices of a `TypingHint`. The arrows of the field move `selected`. */
export function SuggestionItem(props: { label: string; description: string; selected: boolean; onPress: () => void }) {
  return (
    <BaseButton
      selected={props.selected}
      accessibilityLabel={props.label}
      onPress={props.onPress}
      class={`group flex-row items-baseline gap-2 rounded-(--radius) px-2.5 py-1 hover:bg-muted/75 selected:bg-accent ${motionClass.row}`}
    >
      <Text class="font-mono text-xs font-medium text-popover-foreground group-selected:text-accent-foreground">{props.label}</Text>
      <Text class="min-w-0 flex-1 truncate text-xs text-muted-foreground">{props.description}</Text>
    </BaseButton>
  );
}

/** System AlertDialog with the app's own choices. Resolves with the chosen action's id, `null` when it closed without one. */
export async function chooseAction(options: {
  title: string;
  description?: string;
  actions: AlertDialogAction[];
}): Promise<string | null> {
  const { action } = await AlertDialog.show(options);
  return action ?? null;
}

/** System AlertDialog confirmation helper for destructive / consequential actions. */
export async function confirmAction(options: {
  title: string;
  description?: string;
  confirmLabel: string;
  destructive?: boolean;
}): Promise<boolean> {
  const action = await chooseAction({
    title: options.title,
    description: options.description,
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      {
        id: "confirm",
        label: options.confirmLabel,
        role: options.destructive ? "destructive" : "default",
      },
    ],
  });
  return action === "confirm";
}

/* ── Toast notification system backed by nsh/base ToastManager + ToastStack ── */

export type ToastTone = "info" | "success" | "warning" | "danger";

export interface ToastPayload {
  title: string;
  description?: string;
  tone: ToastTone;
}

const toastManager = new ToastManager();
const toastEntries = signal<ToastEntry[]>([]);
const toastExpanded = signal(false);
let toastCounter = 0;

function syncToasts() {
  toastEntries.set(toastManager.visible(4));
}

/** Shows a non-blocking status toast in the bottom-right corner. */
export function showToast(
  title: string,
  options?: { description?: string; tone?: ToastTone; timeout?: number },
): string {
  const id = `toast-${++toastCounter}`;
  const payload: ToastPayload = {
    title,
    description: options?.description,
    tone: options?.tone ?? "info",
  };
  toastManager.push(id, payload, { timeout: options?.timeout ?? 3600 });
  syncToasts();
  return id;
}

export function dismissToast(id: string): void {
  if (toastManager.dismiss(id)) {
    syncToasts();
  }
}

const TOAST_ICON: Record<ToastTone, IconName> = {
  info: "info",
  success: "checkCircle",
  warning: "alertTriangle",
  danger: "alertCircle",
};

const TOAST_TONE_COLOR: Record<ToastTone, ColorToken> = {
  info: "info",
  success: "success",
  warning: "warning",
  danger: "danger",
};

/** Global toast stack mounted once inside the main Window. */
export function ToastViewport() {
  effect(() => {
    const entries = toastEntries();
    if (entries.length === 0) return;
    const id = setInterval(() => {
      const res = toastManager.advance(toastExpanded());
      if (res.changed) syncToasts();
    }, 100);
    cleanup(() => clearInterval(id));
  });

  return (
    <If when={toastEntries().length > 0}>
      <Overlay class="fixed right-4 bottom-10 w-[340px]">
        <BaseToastStack
          placement="bottomRight"
          class="w-full"
          onExpandedChange={({ expanded }) => toastExpanded.set(expanded)}
          // Escape is for what the user is doing, such as typing in a cell. A toast goes by itself.
          closeOnEscape={false}
        >
          <Each of={toastEntries()} key={(e) => e.id}>
            {(entry) => {
              const payload = () => entry().value as ToastPayload;
              return (
                <BaseToast
                  transitionStatus={entry().status}
                  swipeDirection="right"
                  accessibilityLabel={
                    payload().description
                      ? `${payload().title}. ${payload().description}`
                      : payload().title
                  }
                  onDismissRequest={() => dismissToast(entry().id)}
                  startingClass="opacity-0 translate-y-2"
                  endingClass="opacity-0 translate-x-4"
                  swipingClass="transition-none"
                  class="flex-row items-start gap-2.5 rounded-(--radius-lg) border border-border bg-popover px-3.5 py-2.5 shadow-lg transition duration-150"
                >
                  <View class="pt-0.5">
                    <Icon
                      name={TOAST_ICON[payload().tone]}
                      size="sm"
                      tone={TOAST_TONE_COLOR[payload().tone]}
                    />
                  </View>
                  <View class="flex-1 min-w-0 gap-0.5">
                    <Text class="text-xs font-semibold text-popover-foreground">
                      {payload().title}
                    </Text>
                    <If when={payload().description}>
                      {(desc) => (
                        <Text class="text-xs text-muted-foreground">{desc()}</Text>
                      )}
                    </If>
                  </View>
                </BaseToast>
              );
            }}
          </Each>
        </BaseToastStack>
      </Overlay>
    </If>
  );
}
