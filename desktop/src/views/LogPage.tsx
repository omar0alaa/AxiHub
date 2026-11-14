import { FileDown } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { errorMessage, type LogLevel } from "../api/contract";
import { filterLogs, type LogFilter } from "../lib/logs";
import { formatClock } from "../lib/format";
import { useApi, useHub, useHubContext } from "../state/hub";
import { Button, ICON_STROKE, Segmented } from "../ui/primitives";
import { useToast } from "../ui/Toasts";

const LEVEL_LABEL: Record<LogLevel, string> = { debug: "Debug", info: "Info", warn: "Warning", error: "Error" };

export function LogPage() {
  const api = useApi();
  const { store } = useHubContext();
  const toast = useToast();
  const logs = useHub((s) => s.logs);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<LogFilter>("info");
  const [exporting, setExporting] = useState(false);
  const listRef = useRef<HTMLOListElement>(null);
  const stick = useRef(true);
  const shown = filterLogs(logs, filter);

  // What the hub logged before this view opened (including while it started) comes from the core's buffer.
  useEffect(() => {
    let live = true;
    store
      .loadLogHistory()
      .catch((err) => toast({ title: "Could not load the earlier log", text: errorMessage(err), tone: "error" }))
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, [store, toast]);

  // Follow new lines while the list is scrolled to the bottom; stay put when the user scrolls up.
  useLayoutEffect(() => {
    const el = listRef.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [shown.length]);

  useEffect(() => {
    const el = listRef.current;
    if (!el) return;
    const onScroll = () => {
      stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
    };
    el.addEventListener("scroll", onScroll);
    return () => el.removeEventListener("scroll", onScroll);
  }, []);

  const exportLogs = async () => {
    setExporting(true);
    try {
      const path = await api.export_logs();
      toast({ title: "Logs exported", text: path });
    } catch (err) {
      toast({ title: "Could not export the logs", text: errorMessage(err), tone: "error" });
    } finally {
      setExporting(false);
    }
  };

  return (
    <article className="page log-page" aria-labelledby="log-title">
      <header className="page-head page-head--row">
        <div>
          <h1 className="page-head__title" id="log-title">
            Activity log
          </h1>
          <p className="page-head__text">Everything the hub has logged since it started, up to the last 5000 lines. Export writes the log to a file.</p>
        </div>
      </header>
      <div className="log-toolbar">
        <Segmented<LogFilter>
          label="Show"
          value={filter}
          onChange={setFilter}
          options={[
            { value: "all", label: "Everything" },
            { value: "info", label: "Info" },
            { value: "warn", label: "Warnings" },
            { value: "error", label: "Errors" },
          ]}
        />
        <Button size="sm" busy={exporting} onClick={exportLogs} icon={<FileDown strokeWidth={ICON_STROKE} aria-hidden="true" />}>
          Export
        </Button>
      </div>

      {shown.length === 0 ? (
        <div className="log-empty" role="status">
          {loading && logs.length === 0 ? "Loading the log…" : logs.length === 0 ? "Nothing logged yet." : "Nothing at this level. Choose Everything to see all lines."}
        </div>
      ) : (
        <ol className="log selectable" ref={listRef} aria-label="Log lines" tabIndex={0}>
          {shown.map((line, i) => (
            <li key={`${line.time}-${i}`} className="log__line" data-level={line.level}>
              <time className="log__time num" dateTime={new Date(line.time).toISOString()}>
                {formatClock(line.time, true)}
              </time>
              <span className="log__level">{LEVEL_LABEL[line.level]}</span>
              <span className="log__msg">{line.message}</span>
            </li>
          ))}
        </ol>
      )}
    </article>
  );
}
