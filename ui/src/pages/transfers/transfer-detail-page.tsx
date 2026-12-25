import { useLocation, useNavigate, useParams } from "react-router";
import { Button } from "../../components/common/button/button";
import { ErrorState } from "../../components/common/feedback/error-state";
import { Skeleton } from "../../components/common/feedback/skeleton";
import { AppIcon } from "../../components/common/icon/app-icon";
import { Slide } from "../../components/common/motion/slide";
import { SpeedGraph } from "../../components/history/speed-graph";
import { IssueList } from "../../components/transfers/issue-list";
import { TransferProgressPanel } from "../../components/transfers/transfer-progress-panel";
import { WaitingForDeviceCard } from "../../components/transfers/waiting-for-device-card";
import { useSpaceKey } from "../../hooks/common/use-space-key";
import { useTransferDetail } from "../../hooks/transfers/use-transfer-detail";
import { canPause, canResume, isActive } from "../../interfaces/enums/transfers/transfer-enums";
import { messageFor } from "../../services/feedback";
import { historyService } from "../../services/history/history-service";
import { useHistoryStore } from "../../stores/history/history-store";
import { useTransfersStore } from "../../stores/transfers/transfers-store";
import { formatBytes } from "../../utilities/common/format-bytes";
import { limitShares, sideWords } from "../../utilities/history/speed-graph";
import { isFromDevice } from "../../utilities/transfers/ends";
import { bottleneckWords, formatDuration, pausingOf, sourcesName, statusWords } from "../../utilities/transfers/transfer-words";
import { nameList } from "../../utilities/transfers/what-fits";

/** One transfer live, then its report (copyhare-docs: ui/pages/transfers/transfer-detail.md). */
export function TransferDetailPage() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const parent = useLocation().pathname.startsWith("/history") ? { to: "/history", label: "History" } : { to: "/transfers", label: "Transfers" };
  const { detail, error, progress, samples } = useTransferDetail(id);
  const { queue, pause, resume, cancel, openSheet } = useTransfersStore();
  const current = progress?.status ?? detail?.job.status;
  const pausing = pausingOf(current, queue.find((j) => j.id === id), progress);
  const pausable = current !== undefined && canPause(current) && !pausing;
  const spaceAction = pausable ? pause : current && canResume(current) ? resume : undefined;
  useSpaceKey(detail && spaceAction ? () => void spaceAction(detail.job) : undefined);
  if (error) return <ErrorState message={error.code === "TRANSFER_NOT_FOUND" ? "This transfer no longer exists." : messageFor(error)} />;
  if (!detail) return <Skeleton className="mx-auto h-64 w-full max-w-xl rounded-lg" />;

  const { job, report } = detail;
  const status = progress?.status ?? job.status;
  const device = job.deviceName ?? "the device";
  const fromDevice = isFromDevice(job.sources);
  const errorCode = progress?.errorCode ?? job.errorCode;
  const ended = !isActive(status);
  const name = sourcesName(job.sources);
  const limit = report && limitShares([], report.limits, report.durationMs)[0];
  const limitSentence = limit ? `${sideWords(limit.side, device)} was the limit for ${limit.percent}% of the time.` : report && bottleneckWords(report.bottleneck);
  const copyAgain = () => openSheet({ sources: job.sources, destination: job.destination, mode: job.mode });
  const remove = async () => {
    if (!(await historyService.remove(job, name))) return;
    await useHistoryStore.getState().reload();
    void navigate("/history");
  };
  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-6">
      <Button variant="ghost" className="-ml-3 self-start" onClick={() => void navigate(parent.to)}>
        <AppIcon name="back" size={16} /> {parent.label}
      </Button>
      <Slide className="flex flex-col gap-1">
        <p className="eyebrow">
          {job.mode === "move" ? "Move" : "Copy"} · {job.code}
        </p>
        <h1 className="font-display text-[34px] font-bold leading-tight">{name}</h1>
        <p className="text-muted">
          {fromDevice ? "From" : "To"} {device} · <span className="font-mono text-[13px]">{job.destination.path}</span>
        </p>
      </Slide>

      <p role="status" className="text-center font-medium">
        {pausing ? `Pausing. ${pausing.detail}` : statusWords(status, job.mode, device, fromDevice)}
      </p>
      {status === "waitingForDevice" && <WaitingForDeviceCard device={device} mode={job.mode} silent={(progress?.errorCode ?? job.errorCode) === "DEVICE_NOT_ANSWERING"} />}
      {errorCode && !isActive(status) && status !== "cancelled" && <p className="text-center text-error">{messageFor({ code: errorCode })}</p>}
      {errorCode && status === "paused" && <p className="text-center text-warning">{messageFor({ code: errorCode })}</p>}

      <TransferProgressPanel job={job} progress={isActive(status) ? progress : undefined} />

      <div className="flex justify-center gap-3">
        {pausing?.long && <Button onClick={() => void pause(job, true)}>Pause now</Button>}
        {pausable && (
          <Button onClick={() => void pause(job)}>
            <AppIcon name="pause" size={16} /> Pause
          </Button>
        )}
        {canResume(status) && (
          <Button variant="primary" autoFocus onClick={() => void resume(job)}>
            <AppIcon name="play" size={16} /> Resume
          </Button>
        )}
        {!ended && <Button onClick={() => void cancel(job)}>Cancel</Button>}
        {ended && (
          <>
            <Button onClick={copyAgain}>
              <AppIcon name="retry" size={16} /> {job.mode === "move" ? "Move again" : "Copy again"}
            </Button>
            {report && <Button onClick={() => void historyService.saveReport(job)}>Save report</Button>}
            <Button variant="ghost" label="Remove from history" onClick={() => void remove()}>
              <AppIcon name="delete" size={16} />
            </Button>
          </>
        )}
      </div>

      {status !== "queued" && (
        <section aria-label="Speed" className="sheet flex flex-col gap-3 rounded-lg p-5">
          <h2 className="eyebrow">Speed</h2>
          <SpeedGraph samples={samples} average={report?.averageSpeed ?? progress?.averageSpeed ?? 0} device={device} limits={report?.limits} durationMs={report?.durationMs} live={!ended} />
          {ended && limitSentence && <p className="text-[14px]">{limitSentence}</p>}
        </section>
      )}

      {report && ended && (
        <section aria-label="Report" className="sheet flex flex-col gap-3 rounded-lg p-5">
          <h2 className="eyebrow">Report</h2>
          <dl className="grid grid-cols-2 gap-x-4 gap-y-1 text-[14px]">
            <dt className="text-muted">{fromDevice ? "Received" : "Sent"}</dt>
            <dd className="tabular-nums">
              {report.sentFiles.toLocaleString()} files · {formatBytes(report.sentBytes)}
            </dd>
            {report.alreadyThereFiles > 0 && (
              <>
                <dt className="text-muted">Already there</dt>
                <dd className="tabular-nums">{report.alreadyThereFiles.toLocaleString()} files</dd>
              </>
            )}
            <dt className="text-muted">Time</dt>
            <dd className="tabular-nums">{formatDuration(report.durationMs / 1000) || "—"}</dd>
            <dt className="text-muted">Average speed</dt>
            <dd className="tabular-nums">{formatBytes(report.averageSpeed)}/s</dd>
            <dt className="text-muted">Fastest</dt>
            <dd className="tabular-nums">{formatBytes(report.peakSpeed)}/s</dd>
            <dt className="text-muted">Files per second</dt>
            <dd className="tabular-nums">{report.filesPerSecond.toFixed(1)}</dd>
            <dt className="text-muted">Checked</dt>
            <dd>{report.verifyMode === "hash" ? "The content of every file" : "The size of every file"}</dd>
            {job.leftOut.length > 0 && (
              <>
                <dt className="text-muted">You left out</dt>
                <dd title={job.leftOut.join("\n")}>{nameList(job.leftOut)}</dd>
              </>
            )}
            {report.resumes > 0 && (
              <>
                <dt className="text-muted">Resumed</dt>
                <dd className="tabular-nums">{report.resumes === 1 ? "Once" : `${report.resumes} times`}</dd>
              </>
            )}
            {report.mode === "move" && (
              <>
                <dt className="text-muted">Originals removed</dt>
                <dd className="tabular-nums">{report.removedOriginals.toLocaleString()}</dd>
                <dt className="text-muted">Originals kept</dt>
                <dd className="tabular-nums">{report.keptOriginals.toLocaleString()}</dd>
              </>
            )}
          </dl>
          <IssueList issues={report.issues} more={report.moreIssues} />
        </section>
      )}
    </div>
  );
}
