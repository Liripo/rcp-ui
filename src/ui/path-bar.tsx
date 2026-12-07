import { cleanup, effect, signal, Text, View, windowSize } from "nsh";
import { Rex, type Directory, type Pane } from "rcp-native";
import { directorySegments } from "../panel";
import { Button, colors, Folder, Icon } from "./controls";
import { tooltipBubble } from "./tooltip";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "./vendor/ui/menu";

type PathBarProps = {
  pane: Pane | null;
  directory: Directory | null;
  disabled: boolean;
  browse: (path: string) => void;
};
type Listing =
  | { kind: "loading" }
  | { kind: "ready"; directory: Directory }
  | { kind: "error"; message: string };

function DirectoryCrumb(props: PathBarProps & { segment: ReturnType<typeof directorySegments>[number] }) {
  const open = signal(false);
  const listing = signal<Listing>({ kind: "loading" });
  let revision = 0;
  effect(() => {
    props.pane;
    props.directory;
    revision++;
    open.set(false);
  });
  cleanup(() => { revision++; });

  async function load() {
    const pane = props.pane, current = props.directory, path = props.segment.path;
    if (!pane || !current) return;
    const request = ++revision;
    listing.set({ kind: "loading" });
    try {
      const directory = path === current.path ? current : await Rex.list(pane, path);
      if (request === revision) listing.set({ kind: "ready", directory });
    } catch (error) {
      if (request === revision)
        listing.set({ kind: "error", message: error instanceof Error ? error.message : String(error) });
    }
  }
  const snapshot = () => {
    const state = listing();
    return state.kind === "ready" ? state.directory : null;
  };
  const error = () => {
    const state = listing();
    return state.kind === "error" ? state.message : "";
  };
  const childPath = (name: string) => {
    const path = props.segment.path;
    const separator = path.includes("\\") ? "\\" : "/";
    return path.replace(/[\\/]+$/, "") + separator + name;
  };
  return (
    <Menu
      open={open()}
      onOpenChange={(event) => {
        open.set(event.open);
        if (event.open) void load();
        else revision++;
      }}
    >
      <MenuTrigger>
        <Button
          size="sm"
          variant="ghost"
          accessibilityLabel={`展开 ${props.segment.path} 的子目录`}
          tooltip={tooltipBubble(props.segment.path)}
          disabled={props.disabled}
          style={{ height: 26, paddingHorizontal: 4, borderWidth: 0 }}
        >
          <Text class="line-clamp-1 text-xs text-muted-foreground" style={{ maxWidth: Math.max(40, Math.min(180, windowSize().width - 48)) }}>
            {props.segment.name}
          </Text>
        </Button>
      </MenuTrigger>
      <MenuContent popupStyle={{ minWidth: 0, width: Math.min(300, windowSize().width - 24) }}>
        <If when={listing().kind === "loading"}>
          <MenuItem disabled>正在读取目录…</MenuItem>
        </If>
        <If when={error()}>
          {(message) => (
            <>
              <MenuItem disabled><Text class="line-clamp-3 text-xs text-muted-foreground">{message()}</Text></MenuItem>
              <MenuItem closeOnSelect={false} onSelect={() => void load()}>重试</MenuItem>
            </>
          )}
        </If>
        <If when={snapshot()}>
          {(directory) => (
            <>
              <If when={!directory().entries.some(entry => !entry.file)}>
                <MenuItem disabled>没有子目录</MenuItem>
              </If>
              <Each of={directory().entries.filter(entry => !entry.file)} key={entry => entry.name}>
                {(entry) => (
                  <MenuItem
                    accessibilityLabel={`跳转到 ${childPath(entry().name)}`}
                    tooltip={tooltipBubble(entry().name)}
                    onSelect={() => props.browse(childPath(entry().name))}
                  >
                    <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
                    <Text class="line-clamp-1 flex-1 text-xs text-foreground">{entry().name}</Text>
                  </MenuItem>
                )}
              </Each>
              <If when={directory().truncated}>
                <MenuItem disabled>仅显示部分结果</MenuItem>
              </If>
            </>
          )}
        </If>
      </MenuContent>
    </Menu>
  );
}

export function PathBar(props: PathBarProps) {
  return (
    <View class="flex-row flex-wrap items-center border-y border-border bg-muted px-3 py-1" style={{ minHeight: 36 }}>
      <If when={props.directory} else={<Text class="text-xs text-muted-foreground">当前终端目录</Text>}>
        <Each of={directorySegments(props.directory?.path ?? "")} key={segment => segment.path}>
          {(segment, index) => (
            <View class="flex-row items-center">
              <If when={index() > 1}>
                <Text class="text-xs text-muted-foreground">{props.directory?.path.includes("\\") ? "\\" : "/"}</Text>
              </If>
              <DirectoryCrumb {...props} segment={segment()} />
            </View>
          )}
        </Each>
      </If>
    </View>
  );
}
