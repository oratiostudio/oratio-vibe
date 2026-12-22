import type { Project } from "./types";

/** What the card says about the manifest draft, from the manifest the scan found. The app never writes the manifest. */
export function manifestNote(p: Pick<Project, "manifest">, masked = false): string {
  const m = p.manifest;
  if (!m || m.state === "absent") return "This project has no project file. The draft below is built from what the scan found; read it, edit it and commit it yourself.";
  if (m.state === "invalid") return `The current project file was not used${masked ? "" : ` (${m.value})`}. The draft below is a fresh start; replace the file yourself.`;
  return "This project already has a valid project file. The draft below is only for comparison; the app does not change the file.";
}

/** The message after a click on "Add to AGENTS.md". */
export function appendedMessage(rel: string, name: string): string {
  return `Added the section to ${rel} in ${name}. Read it, then commit it.`;
}
