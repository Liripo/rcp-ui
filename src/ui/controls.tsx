import { Text, View } from "nsh";
import { Button as BaseButton } from "nsh/base";
import type { Entry } from "rcp-native";
import { colors } from "./vendor/theme";
import { fileAppearance, filePalette, linkIcon } from "./file-icons";
import { IconButton } from "./vendor/ui/button";
import { ChevronRight, Icon } from "./vendor/ui/lib/icons";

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
}) {
  return (
    <View class="flex-row items-center px-2" style={{ height: 34 }}>
      <BaseButton
        accessibilityLabel={props.entry.name}
        selected={props.selected}
        onPress={props.select}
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
        <Text class="text-xs text-muted-foreground">
          {fileAppearance(props.entry.name, props.entry.file).label}
          {props.entry.symlink ? "链接" : ""}
        </Text>
      </BaseButton>
      <If when={!props.entry.file} else={<View style={{ width: 24 }} />}>
        <IconButton
          size="sm"
          icon={ChevronRight}
          accessibilityLabel={`打开 ${props.entry.name}`}
          onPress={props.enter}
        />
      </If>
    </View>
  );
}
