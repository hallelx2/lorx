"use client";

// A yes-or-no question before something that cannot be undone (revoking a token, removing a
// key, unlinking a sign-in method), in the design's modal.

import { useCallback, useId, useRef, useState } from "react";

type Question = { title: string; body: string; yes: string };

export function useConfirm(): [React.ReactNode, (q: Question) => Promise<boolean>] {
  const dialog = useRef<HTMLDialogElement>(null);
  const answer = useRef<((yes: boolean) => void) | null>(null);
  const [q, setQ] = useState<Question>({ title: "", body: "", yes: "" });
  const titleId = useId();

  const ask = useCallback((next: Question) => {
    setQ(next);
    dialog.current?.showModal();
    return new Promise<boolean>((resolve) => {
      answer.current = resolve;
    });
  }, []);

  const settle = (yes: boolean) => {
    const a = answer.current;
    answer.current = null;
    dialog.current?.close();
    a?.(yes);
  };

  const node = (
    <dialog className="modal" ref={dialog} onClose={() => settle(false)} aria-labelledby={titleId}>
      <div className="modal-h">
        <h2 id={titleId}>{q.title}</h2>
        <button type="button" className="icon-btn sm" aria-label="Close" onClick={() => settle(false)}>
          <svg aria-hidden="true">
            <use href="#d-x" />
          </svg>
        </button>
      </div>
      <div className="modal-b">
        <p style={{ fontSize: 14, color: "var(--ink-2)" }}>{q.body}</p>
      </div>
      <div className="modal-f">
        <button type="button" className="btn btn-ghost btn-s" onClick={() => settle(false)}>
          Cancel
        </button>
        <button type="button" className="btn btn-danger btn-s" onClick={() => settle(true)}>
          {q.yes}
        </button>
      </div>
    </dialog>
  );
  return [node, ask];
}
