import { Text, View, type ViewRef } from "nsh";
import type { Entry } from "rcp-native";
import { colors } from "./vendor/theme";
import { fileAppearance, filePalette, linkIcon } from "./file-icons";
import { Icon } from "./vendor/ui/lib/icons";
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
  select: () => void;
  enter: () => void;
  accessibilityLabel?: string;
}) {
  let row: ViewRef | undefined;
  return (
    <View class="flex-row items-center px-2" style={{ height: 34 }}>
      <View
        role="button"
        focusable
        ref={(value) => { row = value; }}
        accessibilityLabel={props.accessibilityLabel ?? props.entry.name}
        tooltip={tooltipBubble(props.accessibilityLabel ?? props.entry.name)}
        accessibilityDescription={fileAppearance(props.entry.name, props.entry.file).label}
        accessibilityState={{ selected: props.selected }}
        onPress={(event) => {
          row?.focus();
          props.select();
          if (event.clickCount === 2 || event.clickCount === 0) props.enter();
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
