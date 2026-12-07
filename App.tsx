import { cleanup, List, mount, Text, UrlScheme, View } from "nsh";
import { Application, Window } from "nsh/desktop";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogTitle,
} from "./src/ui/vendor/ui/dialog";
import { Input } from "./src/ui/vendor/ui/input";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "./src/ui/vendor/ui/menu";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from "./src/ui/vendor/ui/context-menu";
import { Rex } from "rcp-native";
import { createPanel, parentPath, type Job, type ActiveTransfer } from "./src/panel";
import {
  ArrowDown,
  ArrowUp,
  Button,
  CircleCheck,
  CircleX,
  Clock,
  colors,
  FileRow,
  FileGlyph,
  Folder,
  FolderOpen,
  Globe,
  Icon,
  IconButton,
  RotateCcw,
  X,
} from "./src/ui/controls";
import { configureTypography } from "./src/ui/typography";
import { ChevronDown, File } from "./src/ui/vendor/ui/lib/icons";
import { tooltipBubble } from "./src/ui/tooltip";
import { PathBar } from "./src/ui/path-bar";

configureTypography();

function TransferRow(props: { job: Job; control: ActiveTransfer | null; togglePause: () => void }) {
  const resumable = () => props.control?.phase === "paused" || props.control?.phase === "pausing";
  const state = () => props.control?.phase === "paused"
    ? "已暂停"
    : props.control?.phase === "pausing" ? "暂停中" : props.job.state;
  const icon = () =>
    props.job.state === "已完成"
      ? CircleCheck
      : props.job.state === "失败"
        ? CircleX
        : Clock;
  return (
    <View class="flex-row items-center gap-2 px-4 py-1">
      <FileGlyph name={props.job.name} file={!props.job.folder} />
      <View class="flex-1">
        <Text class="line-clamp-1 text-sm text-foreground" tooltip={tooltipBubble(props.job.name)}>
          {props.job.name}
        </Text>
        <View class="flex-row gap-1">
          <Text class="text-xs text-muted-foreground">
            {props.job.upload ? "上传" : "下载"}
          </Text>
          <Text class="flex-1 text-xs text-muted-foreground">
            {props.job.detail}
          </Text>
        </View>
      </View>
      <Text class="text-xs text-muted-foreground">{state()}</Text>
      <If when={props.job.state === "传输中" && props.control && props.control.phase !== "unavailable"}>
        <Button
          size="sm"
          variant="ghost"
          accessibilityLabel={`${resumable() ? "继续" : "暂停"}传输 ${props.job.name}`}
          onPress={props.togglePause}
        >
          {resumable() ? "继续" : "暂停"}
        </Button>
      </If>
      <Icon
        icon={icon()}
        size={14}
        tint={
          props.job.state === "失败"
            ? colors.destructive
            : props.job.state === "已完成"
              ? colors.success
              : colors.mutedForeground
        }
      />
    </View>
  );
}

function Panel(props: { panel: ReturnType<typeof createPanel> }) {
  const panel = props.panel;
  const ready = () => !!panel.directory() && !panel.loading();
  const path = () => panel.directory()?.path ?? "";
  const entries = () => panel.directory()?.entries ?? [];
  const parent = () => {
    const current = path();
    if (!current) return null;
    const target = parentPath(current);
    const normalized = (value: string) => value.replaceAll("\\", "/").replace(/\/+$/, "");
    return normalized(current) === normalized(target) ? null : target;
  };
  const parentHeader = (
    <If when={parent()}>
      {(target) => (
        <FileRow
          entry={{ name: "..", file: false, symlink: false, size: null }}
          accessibilityLabel="上一级目录"
          selected={false}
          select={() => panel.selected.set(null)}
          enter={() => panel.browse(target())}
        />
      )}
    </If>
  );
  return (
    <View class="flex-1 bg-background">
      <View class="flex-row items-center gap-2 border-b border-border px-4 py-3">
        <Icon icon={FolderOpen} size={19} tint={colors.info} />
        <Text class="flex-1 text-base text-foreground">
          文件浏览器
        </Text>
        <Icon icon={Globe} size={13} tint={colors.mutedForeground} />
        <Text class="line-clamp-1 text-xs text-muted-foreground">
          {panel.pane()?.server || (panel.pane() ? "本机 Rex" : "未连接")}
        </Text>
      </View>
      <View class="flex-row items-center gap-1 px-3 py-2">
        <Menu>
          <MenuTrigger>
            <Button
              size="sm"
              variant="ghost"
              icon={ArrowUp}
              disabled={!ready() || panel.picking()}
            >
              <View class="flex-row items-center gap-1">
                <Text class="text-xs text-foreground">上传</Text>
                <Icon icon={ChevronDown} size={12} tint={colors.mutedForeground} />
              </View>
            </Button>
          </MenuTrigger>
          <MenuContent popupStyle={{ minWidth: 160 }}>
            <MenuItem accessibilityLabel="上传文件" onSelect={() => void panel.upload(false)}>
              <Icon icon={File} size={14} tint={colors.mutedForeground} />
              <Text class="text-sm text-foreground">上传文件</Text>
            </MenuItem>
            <MenuItem accessibilityLabel="上传文件夹" onSelect={() => void panel.upload(true)}>
              <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
              <Text class="text-sm text-foreground">上传文件夹</Text>
            </MenuItem>
          </MenuContent>
        </Menu>
        <Button
          size="sm"
          variant="ghost"
          icon={ArrowDown}
          disabled={!ready() || !panel.selected() || panel.picking()}
          onPress={() => void panel.download()}
        >
          下载
        </Button>
        <View class="flex-1" />
        <IconButton
          icon={RotateCcw}
          accessibilityLabel="刷新目录"
          tooltip={tooltipBubble("刷新目录")}
          hoverStyle={{ backgroundColor: colors.accent, borderColor: colors.border }}
          activeStyle={{ backgroundColor: colors.muted, opacity: 0.75 }}
          disabled={!panel.pane() || panel.loading()}
          onPress={() => (ready() ? panel.browse(path()) : panel.retry())}
        />
      </View>
      <PathBar pane={panel.pane()} directory={panel.directory()} disabled={!ready()} browse={panel.browse} />
      <If when={!!panel.notice()}>
        <View class="gap-1 px-4 py-2">
          <Text class="text-sm text-destructive">{panel.notice()}</Text>
          <If when={!!panel.pane()}>
            <Button size="sm" variant="outline" onPress={panel.retry}>
              重试
            </Button>
          </If>
        </View>
      </If>
      <If
        when={panel.loading()}
        else={
          <If
            when={!!panel.directory()}
            else={
              <View class="flex-1 items-center justify-center gap-3 px-4">
                <Icon
                  icon={FolderOpen}
                  size={32}
                  tint={colors.mutedForeground}
                />
                <Text class="text-base text-foreground">
                  {panel.pane() ? "等待目录连接" : "从 Rex 打开文件"}
                </Text>
                <Text class="text-sm text-muted-foreground">
                  在终端面板按 Ctrl + Shift + J
                </Text>
                <If when={!panel.pane()}>
                  <Button
                    size="sm"
                    variant="outline"
                    busy={panel.enabling()}
                    disabled={panel.shortcutReady()}
                    onPress={() => void panel.enable()}
                  >
                    {panel.shortcutReady() ? "快捷键已启用" : "启用 Rex 快捷键"}
                  </Button>
                </If>
              </View>
            }
          >
            <List
              class="flex-1"
              each={entries()}
              keyExtractor={(e) => e.name}
              header={parentHeader}
              empty={() => (
                <View class="p-4">
                  <Text class="text-sm text-muted-foreground">此目录为空</Text>
                </View>
              )}
            >
              {(item) => (
                <ContextMenu onOpen={() => panel.selected.set(item())}>
                  <ContextMenuTrigger>
                    <FileRow
                      entry={item()}
                      selected={panel.selected()?.name === item().name}
                      select={() => panel.selected.set(item())}
                      enter={() => panel.enter(item())}
                    />
                  </ContextMenuTrigger>
                  <ContextMenuContent popupStyle={{ minWidth: 144 }}>
                    <ContextMenuItem
                      testID="download-entry"
                      accessibilityLabel="下载"
                      disabled={panel.picking()}
                      onSelect={() => void panel.download(item())}
                    >
                      <Icon icon={ArrowDown} size={14} tint={colors.mutedForeground} />
                      <Text class="text-sm text-foreground">下载</Text>
                    </ContextMenuItem>
                    <ContextMenuItem
                      accessibilityLabel="重命名"
                      disabled={panel.picking() || panel.jobs().some(
                        job => job.state === "等待中" || job.state === "传输中",
                      )}
                      onSelect={() => panel.beginRename(item())}
                    >
                      <Icon icon={File} size={14} tint={colors.mutedForeground} />
                      <Text class="text-sm text-foreground">重命名</Text>
                    </ContextMenuItem>
                  </ContextMenuContent>
                </ContextMenu>
              )}
            </List>
          </If>
        }
      >
        <View class="flex-1 items-center justify-center">
          <Text class="text-sm text-muted-foreground">正在读取目录…</Text>
        </View>
      </If>
      <View class="border-t border-border px-4 py-1">
        <Text class="text-xs text-muted-foreground">
          {panel.directory()
            ? `${entries().length} 项${panel.directory()?.truncated ? " · 仅显示部分结果" : ""}`
            : "—"}
        </Text>
      </View>
      <View class="flex-row items-center border-y border-border bg-muted px-4 py-1">
        <Text class="flex-1 text-sm text-foreground">
          文件传输
        </Text>
        <Text class="text-xs text-muted-foreground">{panel.jobs().length}</Text>
        <IconButton
          size="sm"
          icon={X}
          accessibilityLabel="清除已结束的任务"
          disabled={
            !panel
              .jobs()
              .some((job) => job.state === "已完成" || job.state === "失败")
          }
          onPress={panel.clearFinished}
        />
      </View>
      <List
        style={{ height: 100 }}
        each={panel.jobs()}
        keyExtractor={(job) => String(job.id)}
        empty={() => (
          <View class="px-4 py-3">
            <Text class="text-xs text-muted-foreground">暂无传输</Text>
          </View>
        )}
      >
        {(job) => (
          <TransferRow
            job={job()}
            control={panel.activeTransfer()?.id === job().id ? panel.activeTransfer() : null}
            togglePause={() => void panel.toggleTransferPause(job().id)}
          />
        )}
      </List>
      <View class="flex-row items-center gap-2 border-t border-border px-3 py-1">
        <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
        <Text class="line-clamp-1 flex-1 text-xs text-muted-foreground">
          {panel.downloads() || "系统下载目录"}
        </Text>
      </View>
      <If when={!!panel.renameTarget()}>
        <Dialog
          open
          onOpenChange={({ open }) => {
            if (!open) panel.cancelRename();
          }}
        >
          <DialogContent
            accessibilityLabel="重命名"
            animation="none"
            closeOnEscape={!panel.renaming()}
            closeOnBackdropPress={false}
          >
            <DialogTitle>重命名</DialogTitle>
            <Input
              accessibilityLabel="新名称"
              value={panel.renameName()}
              onChange={({ value }) => panel.renameName.set(value)}
              onSubmit={() => void panel.confirmRename()}
              readonly={panel.renaming()}
              autoFocus
              selectTextOnFocus
              invalid={!!panel.renameError()}
            />
            <If when={!!panel.renameError()}>
              <Text class="text-sm text-destructive">{panel.renameError()}</Text>
            </If>
            <DialogFooter>
              <Button
                variant="outline"
                disabled={panel.renaming()}
                onPress={panel.cancelRename}
              >
                取消
              </Button>
              <Button
                busy={panel.renaming()}
                disabled={!panel.renameName()}
                onPress={() => void panel.confirmRename()}
              >
                保存
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </If>
    </View>
  );
}

mount(() => {
  const panel = createPanel();
  const openLink = (url: string) => {
    panel.open(url);
    Window.get("main")?.focus();
  };
  const stopOpen = UrlScheme.on("open", ({ url }) => openLink(url));
  const timer = Rex.isDevelopment()
    ? setInterval(() => {
        const url = Rex.developmentLink();
        if (url) openLink(url);
      }, 150)
    : undefined;
  const stopQuit = Application.on("quit", () => {
    clearInterval(timer);
    Rex.closeDevelopment();
    Rex.disconnect();
  });
  cleanup(() => {
    clearInterval(timer);
    stopOpen();
    stopQuit();
  });
  return (
    <Window
      id="main"
      title="RCP UI"
      defaultSize={{ width: 410, height: 620 }}
      minSize={{ width: 332, height: 440 }}
      restoreBounds
    >
      {() => <Panel panel={panel} />}
    </Window>
  );
});
