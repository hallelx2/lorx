"use client";
// Asks for the password when an action needs a fresh confirmation (`step_up_required`). Mounted
// once per CR page; `send` in ./mutate opens it and waits for the answer.
import { useEffect, useRef, useState } from "react";
import { Icon } from "@/module/app/components/Icon";
import { registerStepUp } from "./mutate";

export function StepUpDialog() {
  const ref = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const pending = useRef<((v: string | null) => void) | null>(null);
  const [wrong, setWrong] = useState(false);

  useEffect(() => {
    registerStepUp((wrongPassword) => {
      setWrong(wrongPassword);
      return new Promise((resolve) => {
        pending.current = resolve;
        if (input.current) input.current.value = "";
        ref.current?.showModal();
        input.current?.focus();
      });
    });
    return () => registerStepUp(null);
  }, []);

  const finish = (v: string | null) => {
    const r = pending.current;
    pending.current = null;
    ref.current?.close();
    r?.(v);
  };

  return (
    <dialog
      className="modal"
      ref={ref}
      aria-labelledby="stepup-h"
      // Escape closes it: that is a cancel. A close event can also arrive after a wrong password
      // closed the dialog and asking again reopened it (the event is queued); the dialog is open
      // again then, and that stale event must not cancel the new question.
      onClose={() => !ref.current?.open && pending.current && finish(null)}
    >
      <form
        method="dialog"
        onSubmit={(e) => {
          e.preventDefault();
          const v = input.current?.value ?? "";
          if (v) finish(v);
        }}
      >
        <div className="modal-h">
          <h2 id="stepup-h">Confirm it’s you</h2>
          <button type="button" className="icon-btn sm" aria-label="Close" onClick={() => finish(null)}>
            <Icon id="d-x" />
          </button>
        </div>
        <div className="modal-b">
          <p className="muted" style={{ fontSize: "14px" }}>
            This action needs your password again. Lorx remembers the confirmation for a few minutes.
          </p>
          <div className="field">
            <label htmlFor="stepup-pw">Password</label>
            <input id="stepup-pw" ref={input} className="inp" type="password" autoComplete="current-password" aria-invalid={wrong || undefined} />
            {wrong ? <span className="err-t">That password didn’t match. Try again.</span> : null}
          </div>
        </div>
        <div className="modal-f">
          <button type="button" className="btn btn-ghost btn-s" onClick={() => finish(null)}>
            Cancel
          </button>
          <button className="btn btn-dark btn-s">Confirm</button>
        </div>
      </form>
    </dialog>
  );
}
