import { t } from "nsh/i18n";
import { List, platform, signal, Text, View, type ViewRef } from "nsh";
import { Rex } from "rcp-native";
import { childPath, parentPath } from "./panel";
import { errorMessage, pending, type ActiveTransfer, type Job, type createTransferQueue } from "./transfers";
import { Button, CheckboxOption, colors, FileGlyph, Folder, FolderOpen, Icon, IconButton, TransferProgressBar, X } from "./ui/controls";
import { fileSize } from "./ui/file-size";
import { Info } from "./ui/vendor/ui/lib/icons";
import { Dialog, DialogContent, DialogFooter, DialogTitle } from "./ui/vendor/ui/dialog";
import { tooltipBubble } from "./ui/tooltip";

type Queue = ReturnType<typeof createTransferQueue>;

function host(job: Job) {
  return job.request.pane.server || t("panel.localRex");
}

function transferStatus(job: Job, active: ActiveTransfer | null) {
  if (active?.id !== job.id) return t(`transfer.state.${job.state}`);
  switch (active.phase) {
    case "paused": return t("transfer.paused");
    case "pausing": return t("transfer.pausing");
    case "cancelling": return t("transfer.cancelling");
    case "committing": return t("transfer.committing");
    default: return t(`transfer.state.${job.state}`);
  }
}

function activelyControlled(id: number, active: ActiveTransfer | null) {
  return active?.id === id
    && (active.phase === "running" || active.phase === "pausing" || active.phase === "paused");
}

function downloadPath(job: Job) {
  return job.state === "completed" && !job.request.upload ? job.destination ?? job.request.local : "";
}

function TransferRow(props: { job: Job; queue: Queue; details: () => void; reveal: () => void; revealError?: string }) {
  const canControl = () => activelyControlled(props.job.id, props.queue.active());
  const resumable = () => {
    const phase = props.queue.active()?.phase;
    return phase === "paused" || phase === "pausing";
  };
  const detail = () => {
    if (props.revealError) return props.revealError;
    const { destination, progress, request } = props.job;
    if (!destination && progress?.bytes != null && progress.total != null) {
      return t("transfer.byteProgress", { bytes: fileSize(progress.bytes), total: fileSize(progress.total) });
    }
    return props.job.detail || `${request.upload ? t("common.upload") : t("common.download")} · ${host(props.job)}`;
  };
  const progressPercent = () => {
    const { state, progress } = props.job;
    if (state === "running" && progress?.bytes != null && progress.total != null && progress.total > 0) {
      return (progress.bytes / progress.total) * 100;
    }
    return undefined;
  };
  const revealHint = () => t(platform.os === "windows" ? "transfer.revealExplorer" : "transfer.revealFinder");
  return (
    <View class="flex-row items-center gap-2 border-b border-border px-3 py-1.5">
      <View class="w-5 shrink-0 items-center">
        <FileGlyph name={props.job.request.name} file={!props.job.request.folder} />
      </View>
      <View class="min-w-0 flex-1 gap-0.5">
        <Text class="line-clamp-1 text-sm text-foreground" tooltip={tooltipBubble(props.job.request.name)}>
          {props.job.request.name}
        </Text>
        <Text
          class={props.revealError || props.job.state === "failed"
            ? "line-clamp-1 text-xs text-destructive" : "line-clamp-1 text-xs text-muted-foreground"}
          tooltip={tooltipBubble(detail())}
        >
          {detail()}
        </Text>
        <If when={progressPercent() !== undefined}>
          <TransferProgressBar value={progressPercent() ?? 0} label={t("transfer.progressItem", { name: props.job.request.name })} />
        </If>
      </View>
      <View class="shrink-0 flex-row items-center gap-1">
        <Text class="text-xs text-muted-foreground">{transferStatus(props.job, props.queue.active())}</Text>
        <If when={canControl()}>
          <Button size="sm" variant="ghost"
            accessibilityLabel={t(resumable() ? "transfer.resumeItem" : "transfer.pauseItem", { name: props.job.request.name })}
            onPress={() => void props.queue.togglePause(props.job.id)}>
            {resumable() ? t("transfer.resume") : t("transfer.pause")}
          </Button>
        </If>
        <If when={canControl() || props.job.state === "queued" || props.job.state === "confirming"
          || (props.job.state === "running" && props.queue.canCancelBatchItem(props.job.id))}>
          <IconButton size="sm" icon={X} accessibilityLabel={t("transfer.cancelItem", { name: props.job.request.name })}
            tooltip={tooltipBubble(t("transfer.cancel"))} onPress={() => void props.queue.cancel(props.job.id)} />
        </If>
        <If when={props.job.state === "failed"}>
          <Button size="sm" variant="ghost" accessibilityLabel={t("transfer.retryItem", { name: props.job.request.name })}
            onPress={() => props.queue.retry(props.job.id)}>
            {t("common.retry")}
          </Button>
        </If>
        <If when={!!downloadPath(props.job)}>
          <IconButton size="sm" icon={FolderOpen} accessibilityLabel={t("transfer.revealItem", { name: props.job.request.name })}
            tooltip={tooltipBubble(revealHint())} onPress={props.reveal} />
        </If>
        <IconButton size="sm" icon={Info} accessibilityLabel={t("transfer.detailsItem", { name: props.job.request.name })}
          tooltip={tooltipBubble(t("transfer.details"))} onPress={props.details} />
      </View>
    </View>
  );
}

function ConflictDialog(props: { conflict: NonNullable<ReturnType<Queue["conflict"]>>; queue: Queue }) {
  let skipButton: ViewRef | undefined;
  const request = () => props.conflict.job.request;
  const targetName = () => {
    const { local, name, upload } = request();
    if (upload) return name;
    const slash = local.lastIndexOf("/");
    const separator = local.startsWith("/") ? slash : Math.max(slash, local.lastIndexOf("\\"));
    return local.slice(separator + 1) || name;
  };
  const targetDirectory = () => request().upload
    ? `${host(props.conflict.job)} · ${request().directory}` : parentPath(request().local);
  const choose = (action: "skip" | "rename" | "overwrite") =>
    props.queue.resolveConflict(action, props.queue.applyConflictToBatch());
  return (
    <Dialog open onOpen={() => skipButton?.focus()} onOpenChange={({ open }) => { if (!open) props.queue.resolveConflict("skip"); }}>
      <DialogContent accessibilityLabel={t("transfer.conflict")} closeOnBackdropPress={false}>
        <DialogTitle>{t("transfer.destinationExists")}</DialogTitle>
        <View class="gap-2" selectable>
          <View class="min-w-0 flex-row items-center gap-3">
            <View class="size-9 shrink-0 items-center justify-center rounded-md bg-muted">
              <FileGlyph name={targetName()} file={!request().folder} />
            </View>
            <View class="min-w-0 flex-1 gap-1">
              <Text class="line-clamp-1 text-sm text-foreground" tooltip={tooltipBubble(targetName())}>{targetName()}</Text>
              <Text class="line-clamp-1 text-xs text-muted-foreground" tooltip={tooltipBubble(targetDirectory())}>
                {targetDirectory()}
              </Text>
            </View>
          </View>
          <If when={props.conflict.overwrite && request().folder}>
            <Text class="text-xs text-muted-foreground">{t("transfer.overwriteFolders")}</Text>
          </If>
          <If when={!props.conflict.overwrite}>
            <Text class="text-xs text-muted-foreground">{t("transfer.cannotOverwrite")}</Text>
          </If>
        </View>
        <DialogFooter style={{ flexDirection: "column" }}>
          <View class="gap-2 border-t border-border pt-2">
            <If when={props.conflict.moreInBatch}>
              <CheckboxOption
                label={t("transfer.applyConflictToBatch")}
                checked={props.queue.applyConflictToBatch()}
                change={props.queue.setApplyConflictToBatch}
              />
            </If>
            <View class="flex-row flex-wrap justify-end gap-2">
              <Button size="sm" variant="ghost" ref={view => { skipButton = view; }} onPress={() => choose("skip")}>
                {t("transfer.skip")}
              </Button>
              <If when={!request().upload}>
                <Button size="sm" variant="outline" onPress={() => choose("rename")}>{t("transfer.keepBoth")}</Button>
              </If>
              <If when={props.conflict.overwrite}>
                <Button size="sm" variant="destructive" onPress={() => choose("overwrite")}>{t("transfer.overwrite")}</Button>
              </If>
            </View>
          </View>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function TransferQueue(props: { queue: Queue; downloads: string }) {
  const detailsId = signal<number | null>(null);
  const revealFailure = signal<{ id: number; message: string } | null>(null);
  const details = () => props.queue.jobs().find(job => job.id === detailsId());
  let revealAttempt = 0;
  async function revealDownload(job: Job) {
    const path = downloadPath(job);
    if (!path) return;
    const attempt = ++revealAttempt;
    revealFailure.set(null);
    try {
      await Rex.revealDownload(path);
    } catch (error) {
      if (attempt === revealAttempt) revealFailure.set({ id: job.id, message: errorMessage(error) });
    }
  }
  return (
    <>
      <View class="shrink-0 flex-row items-center gap-2 border-b border-border bg-muted px-3 py-1">
        <Text class="flex-1 text-sm text-foreground">{t("transfer.title")}</Text>
        <Text class="text-xs text-muted-foreground">{props.queue.jobs().length}</Text>
        <IconButton
          size="sm" icon={X} accessibilityLabel={t("transfer.clear")} tooltip={tooltipBubble(t("transfer.clear"))}
          disabled={!props.queue.jobs().some(job => !pending(job))}
          onPress={props.queue.clearFinished}
        />
      </View>
      <List
        class="min-h-0 flex-1"
        each={props.queue.jobs()}
        keyExtractor={job => String(job.id)}
        empty={() => (
          <View class="px-3 py-3"><Text class="text-xs text-muted-foreground">{t("transfer.empty")}</Text></View>
        )}
      >
        {(job) => (
          <TransferRow
            job={job()}
            queue={props.queue}
            details={() => detailsId.set(job().id)}
            reveal={() => void revealDownload(job())}
            revealError={revealFailure()?.id === job().id ? revealFailure()?.message : undefined}
          />
        )}
      </List>
      <View class="shrink-0 flex-row items-center gap-2 border-t border-border px-3 py-1">
        <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
        <Text class="line-clamp-1 flex-1 text-xs text-muted-foreground">
          {props.downloads || t("transfer.downloadDirectory")}
        </Text>
      </View>
      <If when={details()}>
        {(job) => (
          <Dialog open onOpenChange={({ open }) => { if (!open) detailsId.set(null); }}>
            <DialogContent accessibilityLabel={t("transfer.details")}>
              <DialogTitle>{t("transfer.details")}</DialogTitle>
              <View class="gap-2" selectable>
                <Text class="text-sm text-foreground">
                  {`${job().request.upload ? t("common.upload") : t("common.download")} · ${transferStatus(job(), props.queue.active())}`}
                </Text>
                <Text class="text-sm text-foreground">
                  {`${host(job())}\n${childPath(job().request.directory, job().request.name)}`}
                </Text>
                <If when={job().destination ?? job().request.local}>
                  {(path) => (
                    <Text class="text-sm text-foreground">{t("transfer.localPath", { path: path() })}</Text>
                  )}
                </If>
                <If when={job().detail}>
                  {(detail) => <Text class="text-sm text-muted-foreground">{detail()}</Text>}
                </If>
              </View>
              <DialogFooter>
                <Button size="sm" variant="outline" onPress={() => detailsId.set(null)}>{t("common.close")}</Button>
              </DialogFooter>
            </DialogContent>
          </Dialog>
        )}
      </If>
      <If when={props.queue.conflict()}>
        {(conflict) => <ConflictDialog conflict={conflict()} queue={props.queue} />}
      </If>
    </>
  );
}
