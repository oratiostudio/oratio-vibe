import { STEPS, type Graph } from "../lib/graph";
import { isPrivate } from "../lib/org";
import { dependsOn, projectName, stripOf } from "../lib/strip";
import type { LinkReport, Project } from "../lib/types";
import type { Note } from "../lib/watch";
import type { Work } from "../lib/work";

/** One line per project of a group: the pieces of work on each step, and the projects of the group it depends on. */
export function GroupGraph({ projects, graphs, notes, work, links, hidePrivate, onOpen }: {
  /** The group's projects that are in this scan. */ projects: Project[]; graphs: Record<string, Graph>; notes: Record<string, Note>; work: Work | null;
  links: LinkReport; hidePrivate: boolean; onOpen: (path: string) => void;
}) {
  if (!projects.length) return null;
  const paths = projects.map((p) => p.path);
  return (
    <div className="gstrip">
      <table>
        <caption className="muted small">Pieces of work on each step of the project's graph</caption>
        <thead>
          <tr><th scope="col">Project</th>{STEPS.map((s) => <th key={s.id} scope="col" className="num">{s.label}</th>)}<th scope="col" className="num">Step not known</th><th scope="col">Depends on</th></tr>
        </thead>
        <tbody>
          {projects.map((p) => {
            const s = stripOf(p, graphs[p.path], notes[p.path], work, hidePrivate && isPrivate(p));
            const on = dependsOn(links, p.path, paths);
            return (
              <tr key={p.path}>
                <th scope="row">
                  <button type="button" className="linkbtn" onClick={() => onOpen(p.path)}>{projectName(p, hidePrivate)}</button>
                  {s.notes.map((n) => <span key={n} className="muted small gnote">{n}</span>)}
                </th>
                {STEPS.map((x) => <Count key={x.id} n={s.counts[x.id]} />)}
                <Count n={s.nowhere} />
                <td>{on.length === 0 ? <span className="muted">Nothing in this group</span> : on.map((d) => <span key={d.path} className="gdep">{projectName(projects.find((q) => q.path === d.path), hidePrivate)} <span className="muted small">({d.how})</span></span>)}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

const Count = ({ n }: { n: number | null }) => <td className="num">{n === null ? <span className="muted small">not known</span> : n === 0 ? <span className="muted">0</span> : <b>{n}</b>}</td>;
