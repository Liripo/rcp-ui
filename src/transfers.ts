import { signal, Storage } from "nsh";
import { Rex, type CopyProgress, type CopyResult, type Pane } from "rcp-native";

export type TransferRequest = {
  pane: Pane;
  upload: boolean;
  directory: string;
  name: string;
  folder: boolean;
  local: string;
  existing: string;
};

export const conflictPolicies = [
  { value: "ask", labelKey: "transfer.askPolicy" },
  { value: "skip", labelKey: "transfer.skipPolicy" },
  { value: "overwrite", labelKey: "transfer.overwritePolicy" },
] as const;
export type ConflictPolicy = typeof conflictPolicies[number]["value"];
type CopyPolicy = ConflictPolicy | "rename";
type ConflictAction = "skip" | "overwrite" | "rename" | "cancel";
type Batch = { policy: CopyPolicy; canGroup: boolean };
const COPY_BATCH_LIMIT = 32;
const applyConflictToBatchKey = "applyConflictToBatch";

type JobState = "queued" | "confirming" | "running" | "completed" | "failed" | "cancelled" | "skipped";
export type Job = {
  id: number;
  request: TransferRequest;
  state: JobState;
  detail: string;
  batch: Batch;
  destination?: string;
  progress?: CopyProgress;
};
type Conflict = { job: Job; overwrite: boolean; moreInBatch: boolean };

type TransferPhase = "unavailable" | "running" | "pausing" | "paused" | "cancelling" | "committing";
export type ActiveTransfer = { id: number; phase: TransferPhase };

export function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function pending(job: Job) {
  return job.state === "queued" || job.state === "confirming" || job.state === "running";
}

function batchPrefix(items: Job[], start: number) {
  const first = items[start];
  if (!first?.batch.canGroup || first.batch.policy === "rename") return [];
  const { pane, directory, upload } = first.request;
  if (upload && pane.server) return [];
  const prefix: Job[] = [];
  for (let index = start; index < items.length; index++) {
    const job = items[index];
    if (job.state !== "queued") continue;
    const request = job.request;
    if (prefix.length === COPY_BATCH_LIMIT || job.batch !== first.batch || request.pane !== pane
        || request.directory !== directory || request.upload !== upload || request.folder || request.existing) break;
    prefix.push(job);
  }
  return prefix;
}

export function createTransferQueue(onUpload: (request: TransferRequest) => void) {
  const jobs = signal<Job[]>([]);
  const active = signal<ActiveTransfer | null>(null);
  const groupInFlight = signal(new Set<number>());
  const policy = signal<ConflictPolicy>("ask");
  const applyConflictToBatch = signal(false);
  const conflict = signal<Conflict | null>(null);
  let answer: ((action: ConflictAction) => void) | undefined;
  let preferenceChanged = false;
  let conflictScopeWrite = Promise.resolve();
  let draining = false;

  void Storage.getItem("transferConflictPolicy").then((saved) => {
    const value = conflictPolicies.find(item => item.value === saved)?.value;
    if (value && !preferenceChanged) policy.set(value);
  }).catch(() => {});

  const conflictScopeReady = Storage.getItem(applyConflictToBatchKey).then(saved => {
    applyConflictToBatch.set(saved === "true");
  }).catch(() => {});

  async function selectPolicy(value: ConflictPolicy) {
    preferenceChanged = true;
    await Storage.setItem("transferConflictPolicy", value);
    policy.set(value);
  }

  function setApplyConflictToBatch(checked: boolean) {
    applyConflictToBatch.set(checked);
    conflictScopeWrite = conflictScopeWrite
      .then(() => Storage.setItem(applyConflictToBatchKey, String(checked)))
      .catch(() => {});
  }

  function updateJob(id: number, state: JobState, detail: string, result?: Pick<Job, "destination" | "progress">) {
    jobs.update(items => items.map(job => job.id === id ? {
      ...job, state, detail, destination: result?.destination, progress: result?.progress,
    } : job));
  }

  function updateJobs(group: Job[], state: JobState, detail = "") {
    const ids = new Set(group.map(job => job.id));
    jobs.update(items => items.map(job => ids.has(job.id) && job.state !== "cancelled"
      ? { ...job, state, detail, progress: undefined } : job));
  }

  function resolveConflict(action: ConflictAction, applyToBatch = false) {
    const current = conflict();
    if (!current || !answer) return;
    if (action === "overwrite" && !current.overwrite) return;
    if (action === "rename" && current.job.request.upload) return;
    if (applyToBatch && current.moreInBatch && action !== "cancel") current.job.batch.policy = action;
    const resolve = answer;
    answer = undefined;
    conflict.set(null);
    resolve(action);
  }

  async function refresh(id: number) {
    if (active()?.id !== id) return;
    let state: string;
    try {
      state = await Rex.transferState(id);
    } catch {
      state = "unavailable";
    }
    if (active()?.id !== id) return;
    const phase: TransferPhase = state === "running" || state === "pausing" || state === "paused"
      || state === "cancelling" || state === "committing" ? state : "unavailable";
    if (active()?.phase !== phase) active.set({ id, phase });
  }

  async function trackCopy<T>(id: number, transfer: () => Promise<T>) {
    active.set({ id, phase: "unavailable" });
    const timer = setInterval(() => {
      void refresh(id);
      const progress = Rex.copyProgress();
      const job = jobs().find(item => item.id === id);
      if (job?.state === "running" && progress.detail && progress.detail !== job.detail) {
        updateJob(id, "running", progress.detail, { progress });
      }
    }, 240);
    try {
      return await transfer();
    } finally {
      clearInterval(timer);
      active.set(null);
    }
  }

  async function chooseConflict(job: Job, result: CopyResult): Promise<CopyPolicy | null> {
    await conflictScopeReady;
    updateJob(job.id, "confirming", result.detail);
    const action = await new Promise<ConflictAction>((resolve) => {
      answer = resolve;
      conflict.set({
        job,
        overwrite: result.overwrite,
        moreInBatch: jobs().some(item => item.batch === job.batch && item.state === "queued"),
      });
    });
    if (action === "cancel" || action === "skip") {
      updateJob(job.id, action === "cancel" ? "cancelled" : "skipped", result.detail);
      return null;
    }
    return action;
  }

  function finishJob(job: Job, result: CopyResult | undefined, uploads: TransferRequest[], progress?: CopyProgress) {
    if (result?.state === "cancelled" || result?.state === "skipped" || result?.state === "failed") {
      updateJob(job.id, result.state, result.detail);
      return;
    }
    updateJob(job.id, "completed", result?.detail ?? progress?.detail ?? "", {
      destination: result?.destination ?? undefined,
      progress,
    });
    const { request } = job;
    if (request.upload && !uploads.some(item => item.pane === request.pane && item.directory === request.directory)) {
      uploads.push(request);
    }
  }

  async function runJob(job: Job, uploads: TransferRequest[], initial?: CopyPolicy) {
    const { id, request } = job;
    let strategy = initial ?? job.batch.policy;
    try {
      for (;;) {
        updateJob(id, "running", "");
        const result = await trackCopy(id, () => Rex.copy(
          id, request.pane, request.upload, request.local, request.directory,
          request.name, request.folder, request.existing, strategy,
        ));
        if (result?.state !== "conflict") {
          finishJob(job, result, uploads, Rex.copyProgress());
          return;
        }
        const next = await chooseConflict(job, result);
        if (next === null) return;
        strategy = next;
      }
    } catch (error) {
      updateJob(id, "failed", errorMessage(error));
    }
  }

  async function runBatch(group: Job[], uploads: TransferRequest[]) {
    const first = group[0];
    if (!first || group.length < 2) return false;
    const { pane, upload, directory } = first.request;
    const entries = group.map(({ id, request }) => ({ id, local: request.local, name: request.name }));
    updateJobs(group, "running");
    groupInFlight.set(new Set(group.map(job => job.id)));
    let results: (CopyResult | null)[];
    try {
      const copied = await trackCopy(first.id, () => Rex.copyBatch(
        first.id, pane, upload, directory, entries, first.batch.policy,
      ));
      if (copied === null) first.batch.canGroup = false;
      results = copied ?? [];
    } catch (error) {
      updateJobs(group, "failed", errorMessage(error));
      return true;
    } finally {
      groupInFlight.set(new Set());
    }
    const remaining = group.filter((_, index) => !results[index]);
    if (remaining.length) updateJobs(remaining, "queued");
    for (const [index, result] of results.entries()) {
      const job = group[index];
      if (!job) break;
      if (!result) continue;
      if (result.state === "conflict") {
        const next = await chooseConflict(job, result);
        if (next !== null) await runJob(job, uploads, next);
      } else {
        finishJob(job, result, uploads);
      }
    }
    return results.some(result => result !== null);
  }

  async function drain() {
    if (draining) return;
    draining = true;
    const uploads: TransferRequest[] = [];
    try {
      for (;;) {
        const items = jobs();
        const start = items.findIndex(item => item.state === "queued");
        const job = items[start];
        if (!job) break;
        const group = batchPrefix(items, start);
        if (group.length < 2 || !await runBatch(group, uploads)) {
          if (jobs().find(item => item.id === job.id)?.state === "queued") await runJob(job, uploads);
        }
      }
    } finally {
      draining = false;
      uploads.forEach(onUpload);
    }
  }

  function enqueue(items: { request: TransferRequest; skip?: string }[]) {
    const batch: Batch = { policy: policy(), canGroup: true };
    const added = items.map(({ request, skip }): Job => ({
      id: Rex.nextTransferId(),
      request,
      state: skip ? "skipped" : "queued",
      detail: skip ?? "",
      batch,
    }));
    jobs.update(previous => [...previous, ...added]);
    void drain();
  }

  async function togglePause(id: number) {
    const current = active();
    if (current?.id !== id) return;
    if (current.phase === "running" || current.phase === "pausing" || current.phase === "paused") {
      await Rex.setTransferPaused(id, current.phase === "running");
      await refresh(id);
    }
  }

  async function cancel(id: number) {
    const job = jobs().find(item => item.id === id);
    if (job?.state === "queued") {
      updateJob(id, "cancelled", "");
    } else if (job?.state === "confirming" && conflict()?.job.id === id) {
      resolveConflict("cancel");
    } else if (job?.state === "running") {
      const grouped = groupInFlight().has(id);
      const accepted = await Rex.cancelTransfer(id);
      if (grouped && accepted && jobs().find(item => item.id === id)?.state === "running") {
        updateJob(id, "cancelled", "");
      }
      await refresh(id);
    }
  }

  function retry(id: number) {
    const job = jobs().find(item => item.id === id);
    if (job?.state === "failed") {
      jobs.update(items => items.map(item => item === job ? {
        ...item, id: Rex.nextTransferId(), state: "queued", detail: "", batch: { policy: policy(), canGroup: true },
      } : item));
      void drain();
    }
  }

  return {
    jobs,
    active,
    canCancelBatchItem: (id: number) => groupInFlight().has(id),
    conflict,
    resolveConflict,
    applyConflictToBatch,
    setApplyConflictToBatch,
    policy,
    selectPolicy,
    enqueue,
    togglePause,
    cancel,
    retry,
    clearFinished: () => jobs.update(items => items.filter(pending)),
  };
}
