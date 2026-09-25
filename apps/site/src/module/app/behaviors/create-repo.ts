// Creating a repository with POST /api/v1/repos, from the /new page and from the "New
// repository" dialog. Both forms follow one convention: inputs carry the request's field names
// (`owner`, `name`, `description`, `visibility`, `default_branch`, `init_readme`), each field's
// error goes in `[data-err-for="<field>"]`, and anything that is not about one field goes in
// `[data-err-form]`. The server is the authority on every rule; the name check here only saves a
// round trip, and repeats the server's rule word for word.
import { api, LorxApiError, unwrap } from "@/lib/api";
import { repoPath } from "@/lib/paths";

const NAME_RULE = "Use 1 to 100 letters, digits, '.', '-' or '_' (not '.', '..', or ending in '.git').";
const FIELDS = ["owner", "name", "description", "visibility", "default_branch", "init_readme"] as const;

/** The server's name rule (lorx-server, api/repos.rs `name_error`). */
export function nameError(name: string): string | null {
  const ok = /^[A-Za-z0-9._-]{1,100}$/.test(name) && name !== "." && name !== ".." && !name.toLowerCase().endsWith(".git");
  return ok ? null : NAME_RULE;
}

type Field = (typeof FIELDS)[number];

function control(form: HTMLFormElement, field: Field): HTMLInputElement | HTMLSelectElement | null {
  return form.querySelector<HTMLInputElement | HTMLSelectElement>(`[name="${field}"]:not([type="radio"])`) ?? form.querySelector<HTMLInputElement>(`[name="${field}"]`);
}

function showErrors(form: HTMLFormElement, fields: Record<string, string>, general = "") {
  form.querySelectorAll<HTMLElement>("[data-err-for]").forEach((el) => {
    const msg = fields[el.dataset.errFor!] ?? "";
    el.textContent = msg;
    el.hidden = !msg;
  });
  for (const f of FIELDS) {
    const c = control(form, f);
    if (!c) continue;
    if (fields[f]) c.setAttribute("aria-invalid", "true");
    else c.removeAttribute("aria-invalid");
  }
  // A field error the form has no place for (a future field) still reaches the person.
  const unplaced = Object.entries(fields)
    .filter(([k]) => !form.querySelector(`[data-err-for="${k}"]`))
    .map(([, v]) => v);
  const box = form.querySelector<HTMLElement>("[data-err-form]");
  const text = [general, ...unplaced].filter(Boolean).join(" ");
  if (box) {
    box.textContent = text;
    box.hidden = !text;
  }
  const first = FIELDS.find((f) => fields[f]);
  if (first) control(form, first)?.focus();
}

function read(form: HTMLFormElement) {
  const data = new FormData(form);
  const str = (k: string) => String(data.get(k) ?? "").trim();
  return {
    owner: str("owner") || null,
    name: str("name"),
    description: str("description"),
    visibility: str("visibility") || "public",
    default_branch: str("default_branch") || null,
    init_readme: data.get("init_readme") === "on",
  };
}

/**
 * Wires a create-repository form. On success the browser goes to the new repository's page.
 * Returns nothing to clean up: the listener lives on the form, which goes with the page.
 */
export function wireCreateRepoForm(form: HTMLFormElement, toast: (m: string) => void) {
  const submit = form.querySelector<HTMLButtonElement>('button[type="submit"], button:not([type])');
  form.addEventListener("submit", async (e) => {
    e.preventDefault();
    const body = read(form);
    const local = nameError(body.name);
    if (local) return showErrors(form, { name: local });
    showErrors(form, {});
    if (submit) {
      submit.disabled = true;
      submit.dataset.label ??= submit.textContent ?? "";
      submit.textContent = "Creating…";
    }
    try {
      const repo = unwrap(await api().POST("/api/v1/repos", { body }));
      toast(`Created ${repo.full_name}.`);
      location.assign(repoPath(repo.owner.username, repo.name));
      return;
    } catch (err) {
      if (err instanceof LorxApiError) {
        if (err.code === "validation_failed") showErrors(form, err.fields);
        else if (err.code === "conflict") showErrors(form, { name: err.message });
        else if (err.status === 401) showErrors(form, {}, "Your session has ended. Sign in again, then create the repository.");
        else showErrors(form, {}, `${err.message}${err.requestId ? ` (${err.requestId})` : ""}`);
      } else {
        showErrors(form, {}, "Couldn't reach Lorx. Check your connection and try again.");
      }
    }
    if (submit) {
      submit.disabled = false;
      submit.textContent = submit.dataset.label ?? "Create repository";
    }
  });
  // Typing in a field clears its error.
  form.addEventListener("input", (e) => {
    const t = e.target as HTMLInputElement;
    if (!t.name) return;
    t.removeAttribute("aria-invalid");
    const el = form.querySelector<HTMLElement>(`[data-err-for="${t.name}"]`);
    if (el) el.hidden = true;
  });
}
