// A tooltip: the parts first. Everything it paints is private; a shortcut and a rich bubble's rows
// are props (`shortcut`, `title`, `TooltipRow`), not looks an app reaches for.
// Derived from NSH examples/nsh-gallery-ui (Apache-2.0, © Longbridge); modified. See NOTICE.

import type { JSX, StyleProp, TextStyle, ViewProps, ViewStyle } from "nsh";
import { context, split, View } from "nsh";
import {
  Tooltip as BaseTooltip,
  type OpenChangeReason,
  type TooltipProps as BaseTooltipProps,
} from "nsh/base";

import { alpha, font, surface, surfaceBorderWidth } from "../theme";
import { Button, type ButtonProps } from "./button";
import { createOpenState, createSlot, type OpenState, type Slot } from "./lib/state";
import { AsText, joinClass } from "./lib/utils";

/** Why a tooltip closed (`onOpenChange`'s `reason`): `nsh/base`'s `OpenChangeReason`, under this part's name. */
export type TooltipOpenChangeReason = OpenChangeReason;

/**
 * The root: it owns whether the hint shows, and the trigger and content slots. `nsh/base` takes a
 * tooltip as the host element's `tooltip` prop, so the root renders one host view around its
 * trigger; `TooltipContent` can also be used on its own as `tooltip={<TooltipContent>…</TooltipContent>}`.
 */
export type TooltipProps = {
  /** Shown (controlled); leave it out and the root keeps the state (`defaultOpen`). */
  open?: boolean | null;
  defaultOpen?: boolean;
  /** The side of the trigger it goes on (default `top`).
   * @default "top"
   */
  placement?: BaseTooltipProps["placement"];
  /** How it lines up with the trigger (default `center`).
   * @default "center"
   */
  align?: BaseTooltipProps["align"];
  /** The gap between the trigger and the hint (default 4).
   * @default 4
   */
  offset?: number;
  /** The distance it keeps from the edges of the safe area (default 4).
   * @default 4
   */
  margin?: number;
  /** Milliseconds the pointer rests on the trigger before it shows (default 500).
   * @default 500
   */
  delay?: number;
  /** No tooltip: it neither shows nor asks to. */
  disabled?: boolean;
  /**
   * The view the hint hangs on, around the trigger. It lays out like the element it holds — as
   * wide as its column or its content would make it — because upstream hangs the tooltip on the
   * element itself and adds no host: a button in a column fills it, in a row it takes its label's
   * width. Give this a `flex`, an `alignSelf` or a width where the trigger should not follow that
   * (`{ flex: 1 }` for a button that spans a phone's page).
   */
  style?: StyleProp<ViewStyle>;
  /** Tailwind classes on the host view around the trigger. */
  class?: string;
  /** Tailwind classes toggled on that host. */
  classList?: Record<string, boolean | null | undefined>;
  children?: JSX.Element;
  onOpenChange?: (event: { open: boolean; reason: TooltipOpenChangeReason }) => void;
  onOpen?: () => void;
  onClose?: () => void;
};

/**
 * The host that shows the hint: a string is a `Button`'s label, anything else the element itself.
 * An element child keeps its own look and press, so the button props (`variant`, `size`, `icon`,
 * `busy`, `disabled`, `expanded`) do not reach it; `class`, `classList`, `style`, `testID` and the
 * accessibility props land on whichever node the child is.
 */
export type TooltipTriggerProps = Omit<ButtonProps, "children"> & {
  children?: string | JSX.Element;
};

/**
 * The hint's bubble. Every prop of `nsh/base`'s Tooltip passes through; `class` goes over
 * `tooltipLook`'s. In composition the root's open state, placement, delay and events win unless
 * set here; alone, it is the host's `tooltip={<TooltipContent>…</TooltipContent>}`.
 */
export type TooltipContentProps = Omit<BaseTooltipProps, "children"> & {
  /** More than a line: a column with more padding. */
  rich?: boolean;
  /** A shortcut shown muted beside the label (under it in `rich`). */
  shortcut?: string;
  /** A heading above the content, in `rich`'s column. */
  title?: string;
  /** A string is the label in the bubble's text; anything else (a `rich` bubble's rows) is drawn as given. */
  children?: string | JSX.Element;
};

/** A row of a `rich` bubble: a leading avatar or icon, its label, and a muted note after it. */
export type TooltipRowProps = Omit<ViewProps, "children"> & {
  /** The row's label: a string is drawn in the bubble's text, anything else as given. */
  children?: string | JSX.Element;
  /** An avatar or an icon before the label. */
  leading?: JSX.Element;
  /** Muted text after the label: a time, a count, a shortcut. */
  note?: string;
};

/** The root of a tooltip's parts. */
export function Tooltip(props: TooltipProps) {
  const state = createOpenState<OpenChangeReason>(props);
  const trigger = createSlot<JSX.Element>();
  const content = createSlot<TooltipContentProps>();
  return (
    <TooltipContext.Provider
      value={{
        ...state,
        trigger,
        content,
        get placement() {
          return props.placement;
        },
        get align() {
          return props.align;
        },
        get offset() {
          return props.offset;
        },
        get margin() {
          return props.margin;
        },
        get delay() {
          return props.delay;
        },
        get disabled() {
          return props.disabled;
        },
        get style() {
          return props.style;
        },
        get onOpen() {
          return props.onOpen;
        },
        get onClose() {
          return props.onClose;
        },
      }}
    >
      {/* No gap of its own: this view only hosts the hint, the children lay out as they would. */}
      <View
        class={joinClass(undefined, props.class)}
        classList={props.classList}
        style={[{ gap: 0 }, props.style ?? null]}
      >
        {props.children}
        {() => <TooltipAnchor />}
      </View>
    </TooltipContext.Provider>
  );
}

/** What the pointer rests on: a `Button` for a string, else the element as it is. */
export function TooltipTrigger(props: TooltipTriggerProps) {
  const ctx = useTooltip();
  // The trigger is an element, as an app hands one to `nsh/base` (a `tooltip` on the view, the
  // shape upstream's demos use): built once, here, and placed by the anchor without building it
  // again on every layout. The kind is read once, here — it picks the host, and never changes; a
  // string child is read where it is drawn (the `Button`'s own read, through the spread's getter,
  // so a child that reads a signal stays live), and an element is handed as it is.
  const kids = props.children;
  ctx.trigger.set(
    typeof kids === "string" ? (
      <Button {...props} variant={props.variant ?? "secondary"} disabled={props.disabled} />
    ) : (
      (kids ?? <View />)
    ),
  );
  return null;
}

/** The bubble. Inside `Tooltip` it feeds the root's host; alone it is the host's `tooltip`. */
export function TooltipContent(props: TooltipContentProps) {
  const ctx = TooltipContext();
  if (!ctx) return <Bubble {...props} />;
  ctx.content.set(props);
  return null;
}

/**
 * A one-line bubble for an element's `tooltip` prop, outside the parts:
 * `tooltip={tooltipBubble("Match case")}`. The prop takes an element, never a string (a string floats
 * as bare text). Unlike `TooltipContent`, it never feeds an enclosing `Tooltip`, so a component
 * can name its own icon controls inside an app's tooltip.
 */
export function tooltipBubble(label: string, options?: { shortcut?: string }): JSX.Element {
  return <Bubble shortcut={options?.shortcut}>{label}</Bubble>;
}

/** A row inside a `rich` bubble, after the title: an avatar or an icon, the label, and a note. */
export function TooltipRow(props: TooltipRowProps) {
  const [, rest] = split(props, ["children", "leading", "note", "class", "classList", "style"]);
  return (
    <View
      {...rest}
      class={joinClass("flex-row items-center gap-2", props.class)}
      style={props.style ?? null}
    >
      {props.leading}
      <AsText style={[tooltipLabel(), { flex: 1, minWidth: 0 }]}>{props.children}</AsText>
      {props.note !== undefined ? <AsText style={tooltipNote()}>{props.note}</AsText> : null}
    </View>
  );
}

// Private helpers

/** Options of `tooltipLook`. */
interface TooltipLookOptions {
  /** More than a line (a title, a list): 10 points of padding, its rows 8 apart, larger corners. */
  rich?: boolean;
}

/**
 * A tooltip's bubble (`class` and `style`, on the view inside `nsh/base`'s `Tooltip`):
 * the theme's inverse surface (`surface("inverse")`), its face, shadow, edge and backdrop blur.
 * One line: a row 8 points apart, 8 by 4 points of padding,
 * the theme's control corners (`radius-md`); `rich`: a column, 10 points of padding, the
 * theme's container corners (`radius-lg`).
 * Its text takes `tooltipLabel()`, its heading `tooltipTitle()`, a shortcut or a note `tooltipNote()`.
 */
function tooltipLook(o?: TooltipLookOptions) {
  return {
    class: o?.rich
      ? "gap-2 rounded-(--radius-lg) p-2.5"
      : "flex-row items-center gap-2 rounded-(--radius-md) px-2 py-1",
    style: {
      get backgroundColor() {
        return surface("inverse").style.backgroundColor;
      },
      get boxShadow() {
        return surface("inverse").style.boxShadow ?? "none";
      },
      get borderColor() {
        return surface("inverse").style.borderColor;
      },
      get borderWidth() {
        const edge = surface("inverse").style.borderColor;
        return surfaceBorderWidth(typeof edge === "string" ? edge : undefined);
      },
      get backdropFilter() {
        return (surface("inverse").style as { backdropFilter?: string }).backdropFilter;
      },
      get glassEffect() {
        return surface("inverse").style.glassEffect;
      },
    } satisfies ViewStyle,
  };
}

/** The bubble's text (`detail`'s size, 12 over 16 with a pointer): the inverse surface's ink. */
function tooltipLabel(): TextStyle {
  return {
    fontSize: font.size("detail"),
    lineHeight: font.lineHeight("detail"),
    color: surface("inverse").ink,
  };
}

/** A `rich` bubble's heading: the label's type, a step heavier (`title`'s weight, 600). */
function tooltipTitle(): TextStyle {
  return { ...tooltipLabel(), fontWeight: font.weight("title") };
}

/**
 * The bubble's quieter text, for a shortcut or a note: the label's type in 72% of its ink, so the
 * label stays the one the eye lands on.
 */
function tooltipNote(): TextStyle {
  return { ...tooltipLabel(), color: alpha(surface("inverse").ink, noteInk) };
}

/** A shortcut's and a note's ink: the inverse ink at 72%. */
const noteInk = 0.72;

type TooltipContextValue = OpenState & {
  trigger: Slot<JSX.Element>;
  content: Slot<TooltipContentProps>;
  placement?: BaseTooltipProps["placement"];
  align?: BaseTooltipProps["align"];
  offset?: number;
  margin?: number;
  delay?: number;
  disabled?: boolean;
  style?: StyleProp<ViewStyle>;
  onOpen?: () => void;
  onClose?: () => void;
};

const TooltipContext = context<TooltipContextValue | null>(null);

function useTooltip() {
  const ctx = TooltipContext();
  if (!ctx) throw new Error("Tooltip parts must be used within <Tooltip>");
  return ctx;
}

/**
 * The bubble itself: `tooltipLook`'s classes, then a `rich` heading, the label (a string is the
 * bubble's text), a shortcut muted after it, and the children (`rich`'s rows) as they are.
 */
function Bubble(props: TooltipContentProps) {
  const [, rest] = split(props, ["children", "rich", "shortcut", "title", "class"]);
  const look = tooltipLook({ rich: props.rich });
  return (
    <BaseTooltip
      {...rest}
      class={joinClass(look.class, props.class)}
      style={[look.style, props.style ?? null]}
    >
      {props.title !== undefined ? <AsText style={tooltipTitle()}>{props.title}</AsText> : null}
      <AsText style={tooltipLabel()}>{props.children}</AsText>
      {props.shortcut !== undefined ? (
        <AsText style={tooltipNote()}>{props.shortcut}</AsText>
      ) : null}
    </BaseTooltip>
  );
}

/**
 * The host view the base tooltip is on, around the trigger, once the parts have registered. It
 * gives the trigger the room it would have had without a host (no width of its own, no
 * `alignSelf`): `nsh/base` takes a tooltip as an element's prop, and upstream hangs it on the
 * element, so the shell must not move or resize what it wraps.
 */
function TooltipAnchor() {
  const ctx = TooltipContext();
  if (!ctx) return null;
  const trigger = ctx.trigger.get();
  if (!trigger) return null;
  const content = ctx.content.get();
  if (!content) return trigger;
  return <View tooltip={<AnchorBubble content={content} ctx={ctx} />}>{trigger}</View>;
}

function AnchorBubble(props: { content: TooltipContentProps; ctx: TooltipContextValue }) {
  return (
    <Bubble
      {...props.content}
      open={props.ctx.open()}
      placement={props.content.placement ?? props.ctx.placement}
      align={props.content.align ?? props.ctx.align}
      offset={props.content.offset ?? props.ctx.offset}
      margin={props.content.margin ?? props.ctx.margin}
      delay={props.content.delay ?? props.ctx.delay}
      disabled={props.content.disabled ?? props.ctx.disabled}
      onOpenChange={(event) => {
        props.ctx.setOpen(event.open, event.reason);
        props.content.onOpenChange?.(event);
      }}
      onOpen={props.content.onOpen ?? props.ctx.onOpen}
      onClose={props.content.onClose ?? props.ctx.onClose}
    >
      {props.content.children}
    </Bubble>
  );
}
