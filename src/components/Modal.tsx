import { useEffect, useLayoutEffect, useRef, type KeyboardEvent, type MouseEvent, type ReactNode } from "react";
import { XIcon } from "@primer/octicons-react";
import { focusLost, trapIndex } from "../lib/board";

const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';

/**
 * A modal dialog over the page. Focus moves in and stays in; Esc, the close button and a click on the backdrop close it;
 * the page behind does not scroll; focus goes back to `returnTo()` or to what had it before.
 */
export function Modal({ label, onClose, returnTo, contentKey, tools, children }: {
  label: string; onClose: () => void; returnTo?: () => HTMLElement | null; /** Changes when the content is replaced. */ contentKey: string; tools?: ReactNode; children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const downOnBackdrop = useRef(false);
  const back = useRef(returnTo);
  back.current = returnTo;

  useLayoutEffect(() => {
    const d = ref.current!;
    const opener = document.activeElement as HTMLElement | null;
    const root = document.documentElement;
    const overflow = root.style.overflow;
    root.style.overflow = "hidden";
    d.showModal();
    return () => {
      root.style.overflow = overflow;
      d.close();
      const target = back.current?.() ?? opener;
      if (target?.isConnected) target.focus();
    };
  }, []);

  // New content: start at its top, and keep focus inside when the control that was used is gone or disabled.
  useEffect(() => {
    if (body.current) body.current.scrollTop = 0;
    const d = ref.current;
    if (d && focusLost(d, document.activeElement)) d.focus();
  }, [contentKey]);

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); onClose(); return; }
    if (e.key !== "Tab") return;
    const all = [...ref.current!.querySelectorAll<HTMLElement>(FOCUSABLE)];
    const to = trapIndex(all.length, all.indexOf(document.activeElement as HTMLElement), e.shiftKey);
    if (to !== null) { e.preventDefault(); all[to].focus(); }
  };
  // The dialog has no padding, so a click that lands on it (not on its content) is on the backdrop.
  const onClick = (e: MouseEvent) => { if (downOnBackdrop.current && e.target === ref.current) onClose(); };

  return (
    <dialog
      ref={ref} className="detail" aria-label={label} tabIndex={-1} onKeyDown={onKeyDown} onClick={onClick}
      onMouseDown={(e) => { downOnBackdrop.current = e.target === ref.current; }}
      onCancel={(e) => { e.preventDefault(); onClose(); }}
      // A late `close` event for a dialog that has been shown again is not a close.
      onClose={() => { if (ref.current && !ref.current.open) onClose(); }}
    >
      <div className="dbox">
        <div className="dbar">
          {tools}
          <span className="spacer" />
          <button type="button" className="act" onClick={onClose} aria-label="Close details"><XIcon aria-hidden /> Close</button>
        </div>
        <div className="dbody" ref={body}>{children}</div>
      </div>
    </dialog>
  );
}
