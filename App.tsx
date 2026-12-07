import { List, mount, Text, UrlScheme, View } from "nsh";
import { Window } from "nsh/desktop";
import { createPanel, parentPath, type Job } from "./src/panel";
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
import { selectTheme } from "./src/ui/vendor/theme";
import { shadcn } from "./src/ui/vendor/theme/themes/shadcn";

selectTheme(shadcn);
const panel = createPanel();
UrlScheme.on("open", ({ url }) => {
  panel.open(url);
  Window.get("main")?.focus();
});

function TransferRow(props: { job: Job }) {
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
        <Text class="line-clamp-1 text-sm text-foreground">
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
      <Text class="text-xs text-muted-foreground">{props.job.state}</Text>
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

function Panel() {
  const ready = () => !!panel.directory() && !panel.loading();
  const path = () => panel.directory()?.path ?? "";
  const entries = () => panel.directory()?.entries ?? [];
  return (
    <View class="flex-1 bg-background">
      <View class="flex-row items-center gap-2 border-b border-border px-4 py-3">
        <Icon icon={FolderOpen} size={19} tint={colors.info} />
        <Text class="flex-1 text-base font-semibold text-foreground">
          文件浏览器
        </Text>
        <Icon icon={Globe} size={13} tint={colors.mutedForeground} />
        <Text class="line-clamp-1 text-xs text-muted-foreground">
          {panel.pane()?.server || (panel.pane() ? "本机 Rex" : "未连接")}
        </Text>
      </View>
      <View class="flex-row items-center gap-1 px-3 py-2">
        <Button
          size="sm"
          variant="ghost"
          icon={ArrowUp}
          disabled={!ready() || panel.picking()}
          onPress={() => void panel.upload(false)}
        >
          上传
        </Button>
        <IconButton
          icon={Folder}
          accessibilityLabel="上传文件夹"
          disabled={!ready() || panel.picking()}
          onPress={() => void panel.upload(true)}
        />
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
          icon={ArrowUp}
          accessibilityLabel="上一级目录"
          disabled={!ready() || parentPath(path()) === path()}
          onPress={() => panel.browse(parentPath(path()))}
        />
        <IconButton
          icon={RotateCcw}
          accessibilityLabel="刷新目录"
          disabled={!panel.pane() || panel.loading()}
          onPress={() => (ready() ? panel.browse(path()) : panel.retry())}
        />
      </View>
      <View class="border-y border-border bg-muted px-4 py-2">
        <Text class="line-clamp-2 text-xs text-muted-foreground">
          {path() || "当前终端目录"}
        </Text>
      </View>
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
                <Text class="text-base font-semibold text-foreground">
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
              empty={() => (
                <View class="p-4">
                  <Text class="text-sm text-muted-foreground">此目录为空</Text>
                </View>
              )}
            >
              {(item) => (
                <FileRow
                  entry={item()}
                  selected={panel.selected()?.name === item().name}
                  select={() => panel.selected.set(item())}
                  enter={() => panel.enter(item())}
                />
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
        <Text class="flex-1 text-sm font-semibold text-foreground">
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
        {(job) => <TransferRow job={job()} />}
      </List>
      <View class="flex-row items-center gap-2 border-t border-border px-3 py-1">
        <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
        <Text class="line-clamp-1 flex-1 text-xs text-muted-foreground">
          {panel.downloads() || "系统下载目录"}
        </Text>
      </View>
    </View>
  );
}

mount(() => (
  <Window
    id="main"
    title="RCP UI"
    defaultSize={{ width: 410, height: 620 }}
    minSize={{ width: 332, height: 440 }}
    restoreBounds
  >
    {Panel}
  </Window>
));
