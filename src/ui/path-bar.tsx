import { t } from "nsh/i18n";
import { cleanup, effect, keymap, Overlay, signal, Text, View, windowSize, type MouseEvent, type ViewRef } from "nsh";
import { Rex, type Directory, type Pane } from "rcp-native";
import { childPath, directorySegments } from "../panel";
import { Button, colors, Folder, Icon, IconButton } from "./controls";
import { tooltipBubble } from "./tooltip";
import { Input } from "./vendor/ui/input";
import { X } from "./vendor/ui/lib/icons";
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
          accessibilityLabel={t("path.expand", { path: props.segment.path })}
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
          <MenuItem disabled>{t("panel.loading")}</MenuItem>
        </If>
        <If when={error()}>
          {(message) => (
            <>
              <MenuItem disabled><Text class="line-clamp-3 text-xs text-muted-foreground">{message()}</Text></MenuItem>
              <MenuItem closeOnSelect={false} onSelect={() => void load()}>{t("common.retry")}</MenuItem>
            </>
          )}
        </If>
        <If when={snapshot()}>
          {(directory) => (
            <>
              <If when={!directory().entries.some(entry => !entry.file)}>
                <MenuItem disabled>{t("path.noSubfolders")}</MenuItem>
              </If>
              <Each of={directory().entries.filter(entry => !entry.file)} key={entry => entry.name}>
                {(entry) => (
                  <MenuItem
                    accessibilityLabel={t("path.navigate", { path: childPath(props.segment.path, entry().name) })}
                    tooltip={tooltipBubble(entry().name)}
                    onSelect={() => props.browse(childPath(props.segment.path, entry().name))}
                  >
                    <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
                    <Text class="line-clamp-1 flex-1 text-xs text-foreground">{entry().name}</Text>
                  </MenuItem>
                )}
              </Each>
              <If when={directory().truncated}>
                <MenuItem disabled>{t("panel.truncated")}</MenuItem>
              </If>
            </>
          )}
        </If>
      </MenuContent>
    </Menu>
  );
}

export function PathBar(props: PathBarProps & { jump: (path: string, base: string) => Promise<boolean> }) {
  const editing = signal(false);
  const draft = signal("");
  let pathBar: ViewRef | undefined;
  let basePath = "";
  let lastRelease: { x: number; y: number; at: number } | undefined;
  let editRevision = 0;
  effect(() => {
    props.pane;
    editRevision++;
    lastRelease = undefined;
    editing.set(false);
  });
  cleanup(() => { editRevision++; });

  function edit() {
    if (!props.directory || props.disabled || editing()) return;
    lastRelease = undefined;
    basePath = props.directory.path;
    draft.set(basePath);
    editing.set(true);
  }

  function closeEditor(restoreFocus = true) {
    editRevision++;
    editing.set(false);
    if (restoreFocus) setTimeout(() => pathBar?.focus(), 0);
  }

  async function jump() {
    if (props.disabled || !draft()) return;
    const revision = editRevision;
    if (await props.jump(draft(), basePath) && revision === editRevision) closeEditor();
  }

  function release(event: MouseEvent) {
    if (event.button !== "left" || props.disabled) return;
    const point = { ...event.pagePosition, at: Date.now() };
    const previous = lastRelease;
    lastRelease = point;
    if (previous && point.at - previous.at < 500
      && Math.hypot(point.x - previous.x, point.y - previous.y) <= 5) edit();
  }

  keymap.bind("mod+l", edit);
  return (
    <View
      ref={value => { pathBar = value; }}
      class="flex-row items-center border-y border-border bg-muted px-3 py-1"
      style={{ minHeight: 36 }}
      role="group"
      accessibilityLabel={t("path.bar")}
      accessibilityHint={t("path.editHint", { shortcut: keymap.label("mod+l") })}
      focusable={!!props.directory && !editing()}
    >
      <If when={editing()} else={
        <View
          testID="path-breadcrumbs"
          class="flex-1 flex-row flex-wrap items-center"
          onMouseUp={release}
          onPress={({ clickCount }) => { if (clickCount === 2) edit(); }}
          tooltip={tooltipBubble(t("path.editTooltip", { shortcut: keymap.label("mod+l") }))}
        >
          <If when={props.directory} else={<Text class="text-xs text-muted-foreground">{t("path.currentDirectory")}</Text>}>
            <Each of={directorySegments(props.directory?.path ?? "")} key={segment => segment.path}>
              {(segment, index) => (
                <View class="flex-row items-center">
                  <If when={index() > 1}>
                    <Text class="text-xs text-muted-foreground">{props.directory?.path.startsWith("/") ? "/" : "\\"}</Text>
                  </If>
                  <DirectoryCrumb {...props} segment={segment()} />
                </View>
              )}
            </Each>
          </If>
        </View>
      }>
        <Overlay
          anchor={pathBar}
          style={{ width: 0, height: 0, pointerEvents: "none" }}
          onPressOutside={() => closeEditor(false)}
          onCancel={() => closeEditor()}
        />
        <View class="flex-1">
          <Input
            accessibilityLabel={t("path.input")}
            value={draft()}
            onChange={({ value }) => draft.set(value)}
            onSubmit={() => void jump()}
            onKeyDown={({ key }) => { if (key === "Escape") closeEditor(); }}
            submitBehavior="submit"
            readonly={props.disabled}
            autoFocus
            selectTextOnFocus
          />
        </View>
        <IconButton size="sm" icon={X} accessibilityLabel={t("path.cancelEdit")}
          tooltip={tooltipBubble(t("path.cancelEdit"))} onPress={() => closeEditor()} />
      </If>
    </View>
  );
}
