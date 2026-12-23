import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import type { GithubLook } from "./checks";
import { given, type Graph } from "./graph";
import type { Project } from "./types";
import type { Note } from "./watch";
import type { Work } from "./work";

interface Made { p: Project; look: GithubLook | null; work: Work | null; graph: Graph }

/** The graph of each of these projects. Only those with something new are worked out again; until then the last one stays. */
export function useGraphs(projects: Project[], notes: Record<string, Note>, work: Work | null): { graphs: Record<string, Graph>; error: string | null } {
  const [made, setMade] = useState<Record<string, Made>>({});
  const [error, setError] = useState<string | null>(null);
  const last = useRef(made);
  last.current = made;
  useEffect(() => {
    let current = true;
    const due = projects.flatMap((p) => {
      const look = notes[p.path]?.github ?? null, m = last.current[p.path];
      return m && m.p === p && m.look === look && m.work === work ? [] : [{ p, look }];
    });
    if (!due.length) return;
    api.graphs(due.map((d) => given(d.p, d.look, work))).then(
      (graphs) => {
        if (!current) return;
        setMade((was) => ({ ...was, ...Object.fromEntries(due.map((d, i) => [d.p.path, { ...d, work, graph: graphs[i] }])) }));
        setError(null);
      },
      (e) => {
        if (!current) return;
        // counts from before would look like counts of what is known now
        setMade({});
        setError(String((e as Error)?.message ?? e));
      },
    );
    return () => { current = false; };
  }, [projects, notes, work]);
  return { graphs: Object.fromEntries(Object.entries(made).map(([path, m]) => [path, m.graph])), error };
}
