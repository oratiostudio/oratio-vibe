import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { errorText, UNLOCK } from "../lib/board";
import { useShareChanges } from "../lib/sharePrivate";
import { useNoteChanges } from "../lib/guidance";

/** Exactly what a session gets that is started without a hand-off: the app adds the owner's open notes and the project brief to `task`, and `check`, the acceptance check of its item, where that may leave. Read only once it is opened. */
export function PromptPreview({ path, task, check, useGh, masked, label = "Preview exactly what the agent receives" }: { path: string; task: string; check?: string; useGh: boolean; masked: boolean; label?: string }) {
  const [open, setOpen] = useState(false);
  const [shown, setShown] = useState<{ prompt: string } | string | null>(null);
  const share = useShareChanges();
  const notes = useNoteChanges();
  useEffect(() => {
    setShown(null);
    if (!open || masked) return;
    let live = true;
    api.previewPrompt(path, task, useGh, check).then((r) => live && setShown(r), (e) => live && setShown(String((e as Error)?.message ?? e)));
    return () => { live = false; };
  }, [open, masked, path, task, check, useGh, share, notes]);
  return (
    <details className="starter promptpreview" onToggle={(e) => setOpen((e.currentTarget as HTMLDetailsElement).open)}>
      <summary>{label}</summary>
      <PromptText shown={shown} masked={masked} />
    </details>
  );
}

export function PromptText({ shown, masked }: { shown: { prompt: string } | string | null; masked: boolean }) {
  if (masked) return <p className="muted small">🔒 {UNLOCK} to see what the agent receives. Starting it still sends the real text.</p>;
  if (shown === null) return <p className="muted small" role="status">Reading…</p>;
  if (typeof shown === "string") return <p className="muted small" role="alert">{errorText(shown, masked)}</p>;
  return (
    <>
      <p className="muted small">The prompt it starts with. It is made again from the project's files and your open notes when you start, with an id of its own for the pull request.</p>
      <pre className="starterbox" tabIndex={0}>{shown.prompt}</pre>
    </>
  );
}
