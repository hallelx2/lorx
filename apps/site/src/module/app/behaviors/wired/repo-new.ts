// /new (views/NewRepoView.tsx): creates the repository with POST /api/v1/repos and goes to it.
import type { PageTimers } from "@/lib/wire-page";
import { wireCreateRepoForm } from "../create-repo";

export default function init(_timers: PageTimers) {
  const { $, toast } = window.LorxApp;
  const form = $<HTMLFormElement>("[data-new-repo-page]");
  if (form) wireCreateRepoForm(form, toast);
}
