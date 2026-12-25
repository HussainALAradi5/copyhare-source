import type { FileIssueDto } from "../../interfaces/dtos/transfers/transfer-dtos";
import { issueWords } from "../../utilities/transfers/transfer-words";

export interface IssueListProps {
  issues: FileIssueDto[];
  /** Issues beyond the ones kept on the report. */
  more?: number;
}

/** Shown at once; the rest stay on the report. */
const SHOWN = 300;

/** Skipped, changed, and renamed files, and in a move the originals kept, each with its reason in words. */
export function IssueList({ issues, more = 0 }: IssueListProps) {
  if (issues.length === 0) return null;
  const hidden = Math.max(0, issues.length - SHOWN) + more;
  return (
    <section aria-label="Notes" className="flex flex-col gap-2">
      <h2 className="eyebrow">Notes ({issues.length + more})</h2>
      <ul className="max-h-64 overflow-auto rounded-md border border-line text-[13px]">
        {issues.slice(0, SHOWN).map((issue) => (
          <li key={`${issue.kind}:${issue.path}`} className="flex gap-3 border-b border-line px-3 py-1.5 last:border-0">
            <span className="min-w-0 flex-1 truncate" title={issue.path}>
              {issue.path}
            </span>
            <span className="shrink-0 text-muted">{issueWords(issue)}</span>
          </li>
        ))}
      </ul>
      {hidden > 0 && <p className="text-[12px] text-muted">And {hidden} more.</p>}
    </section>
  );
}
