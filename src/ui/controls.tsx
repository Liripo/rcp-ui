import { t } from "nsh/i18n";
import { Text, View, type PressEvent, type ViewRef } from "nsh";
import { Checkbox, Progress } from "nsh/base";
import type { Entry } from "rcp-native";
import { colors, focusRing } from "./vendor/theme";
import { fileAppearance, filePalette, linkIcon } from "./file-icons";
import { Check, Icon } from "./vendor/ui/lib/icons";
import { fileSize } from "./file-size";
import { tooltipBubble } from "./tooltip";

export { Button, IconButton } from "./vendor/ui/button";
export {
  ArrowUp,
  ArrowDown,
  CircleCheck,
  CircleX,
  Clock,
  Folder,
  FolderOpen,
  Globe,
  Icon,
  RotateCcw,
  X,
} from "./vendor/ui/lib/icons";
export { colors };

export function CheckboxOption(props: { label: string; checked: boolean; change: (checked: boolean) => void }) {
  return (
    <Checkbox
      class="min-h-6 flex-row items-center gap-2 rounded-sm"
      accessibilityLabel={props.label}
      checked={props.checked}
      onChange={({ checked }) => props.change(checked)}
      hoverStyle={{ backgroundColor: colors.muted }}
      activeStyle={{ backgroundColor: colors.accent }}
      focusVisibleStyle={focusRing()}
      indicatorClass="size-4 items-center justify-center rounded border border-muted-foreground"
      indicatorStyle={props.checked ? { backgroundColor: colors.primary, borderColor: colors.primary } : undefined}
      indicator={props.checked ? <Icon icon={Check} size={12} tint={colors.primaryForeground} /> : undefined}
    >
      <Text class="min-w-0 flex-1 text-xs text-foreground">{props.label}</Text>
    </Checkbox>
  );
}

export function TransferProgressBar(props: { label: string; value: number }) {
  return (
    <Progress
      accessibilityLabel={props.label}
      value={props.value}
      trackClass="h-1 w-full overflow-hidden rounded-full bg-accent"
      indicatorClass="h-full rounded-full bg-ring"
    />
  );
}

export function FileGlyph(props: { name: string; file: boolean }) {
  const appearance = () => fileAppearance(props.name, props.file);
  return (
    <Icon
      icon={appearance().icon}
      size={17}
      tint={filePalette()[appearance().tone]}
    />
  );
}

export function FileRow(props: {
  entry: Entry;
  selected: boolean;
  disabled?: boolean;
  select: (event: PressEvent) => void;
  enter: () => void;
  focus?: () => void;
  blur?: () => void;
  accessibilityLabel?: string;
}) {
  let row: ViewRef | undefined;
  return (
    <View class="flex-row items-center px-2" style={{ height: 34 }}>
      <View
        role="button"
        focusable
        disabled={props.disabled}
        ref={(value) => { row = value; }}
        accessibilityLabel={props.accessibilityLabel ?? props.entry.name}
        tooltip={tooltipBubble(props.accessibilityLabel ?? props.entry.name)}
        accessibilityDescription={t(fileAppearance(props.entry.name, props.entry.file).label)}
        accessibilityState={{ selected: props.selected }}
        onFocus={props.focus}
        onBlur={props.blur}
        onPress={(event) => {
          row?.focus();
          props.select(event);
          const { shift, control, platform, alt } = event.modifiers;
          if (!shift && !control && !platform && !alt
            && (event.clickCount === 2 || event.clickCount === 0)) props.enter();
        }}
        class="flex-1 flex-row items-center gap-2 rounded-md px-2"
        style={{
          height: 30,
          backgroundColor: props.selected
            ? filePalette().selection
            : colors.background,
        }}
        hoverStyle={{ backgroundColor: colors.muted }}
        activeStyle={{ opacity: 0.72 }}
        focusVisibleStyle={{ borderWidth: 1, borderColor: colors.ring }}
      >
        <FileGlyph name={props.entry.name} file={props.entry.file} />
        <Text class="line-clamp-1 flex-1 text-sm text-foreground">
          {props.entry.name}
        </Text>
        <If when={props.entry.symlink}>
          <Icon icon={linkIcon} size={12} tint={colors.mutedForeground} />
        </If>
        <Text class="text-xs text-muted-foreground" style={{ width: 74, textAlign: "right" }}>
          {props.entry.file ? fileSize(props.entry.size) : "—"}
        </Text>
      </View>
    </View>
  );
}
