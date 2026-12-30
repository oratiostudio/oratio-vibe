import { Button, Label } from "@primer/react";
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { isPrivate } from "../lib/org";
import { unansweredText, type Survey } from "../lib/survey";
import type { Project } from "../lib/types";
import { SurveyDialog } from "./Survey";

/** Opens the survey at the next open question, from wherever it is flagged. The caller renders `dialog` where it outlives the flag. */
export function useQuestions(hidePrivate: boolean, onSaved: (path: string) => void) {
  const [asking, setAsking] = useState<{ p: Project; survey: Survey } | null>(null);
  // a ref: the dialog can close from a callback made before the save
  const saved = useRef(false);
  const [failed, setFailed] = useState<string | null>(null);
  const masked = !!asking && hidePrivate && isPrivate(asking.p);
  const shut = () => { setAsking(null); if (asking && saved.current) { saved.current = false; onSaved(asking.p.path); } };
  // Hide private also closes what is open
  useEffect(() => { if (masked) shut(); }, [masked]); // eslint-disable-line react-hooks/exhaustive-deps
  const ask = (p: Project) => {
    setFailed(null);
    api.survey(p).then((survey) => setAsking({ p, survey }), () => setFailed(p.path));
  };
  const dialog = asking && !masked && <SurveyDialog p={asking.p} survey={asking.survey} onSaved={(survey) => { saved.current = true; setAsking((a) => a && { ...a, survey }); }} onClose={shut} />;
  return { ask, failed, dialog };
}

/** "3 questions unanswered", and the way to the next one. Nothing when none is open. */
export function Unanswered({ p, masked, failed, onAsk }: { p: Project; masked: boolean; failed: string | null; onAsk: (p: Project) => void }) {
  if (!p.unanswered) return null;
  return (
    <>
      <Label variant="secondary"><span aria-hidden="true">?&nbsp;</span>{unansweredText(p.unanswered, masked)}</Label>
      {!masked && <Button className="act" aria-label={`Answer the next question about ${p.name}`} onClick={() => onAsk(p)}>Answer the next one</Button>}
      {failed === p.path && <span className="muted small" role="alert">⚠ Your saved answers could not be read.</span>}
    </>
  );
}
