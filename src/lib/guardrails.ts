// The guardrails card: how a project's default branch is protected on GitHub, in plain words. Read-only.
import type { Problem } from "./cache";

export type Answered = "yes" | "no" | "unknown";
export interface GuardAnswer { id: string; state: Answered; detail: string; /** Set where the usual steps do not fit. */ cause?: string }
export interface GuardChange { at: string; id: string; from: string; to: string }
export interface Guardrails {
  /** `ok`, or why nothing was read. */ github: string; note: string | null;
  slug: string | null; branch: string | null;
  answers: GuardAnswer[]; checks: string[];
  /** Null: not known. */ youBypass: boolean | null; admin: boolean | null;
  changes: GuardChange[]; warning: string | null;
}

interface Question { ask: string; /** What a "no" means. */ why: string; steps: string; /** The settings page, after the repository's address. */ page: string }

const RULES = "settings/rules";
const SECURITY = "settings/security_analysis";

/** In the order the core answers them. "Yes" is always the safe answer. */
export const QUESTIONS: Record<string, Question> = {
  protected: {
    ask: "Is the default branch protected?", why: "Anyone who can write to the repository, an agent included, can push to it, rewrite it or delete it.",
    steps: "Under Rules, Rulesets, add a branch ruleset for the default branch, set it to Active, and turn on “Restrict deletions” and “Block force pushes”.", page: RULES,
  },
  pullRequest: {
    ask: "Is a pull request required?", why: "Work can land without a pull request, so without a place to look at it first.",
    steps: "In a ruleset for the default branch, turn on “Require a pull request before merging”.", page: RULES,
  },
  checks: {
    ask: "Are checks required?", why: "A change can land while its tests fail, or before they ran.",
    steps: "In a ruleset for the default branch, turn on “Require status checks to pass” and add the checks that have to pass.", page: RULES,
  },
  noBypass: {
    ask: "Is nobody allowed around the rules?", why: "Someone, or an agent that uses their login, can land work without meeting the rules.",
    steps: "Open each ruleset for the default branch and empty its bypass list, or leave only who really needs it.", page: RULES,
  },
  secretScanning: {
    ask: "Does GitHub look for secrets?", why: "A key or password in the code stays unnoticed.",
    steps: "Turn on secret scanning. For a private repository GitHub may ask for a paid plan.", page: SECURITY,
  },
  pushProtection: {
    ask: "Are pushes with a secret stopped?", why: "A key is found only after it was pushed, when it has to be replaced.",
    steps: "Turn on push protection, beside secret scanning.", page: SECURITY,
  },
  dependencyAlerts: {
    ask: "Are there alerts for unsafe dependencies?", why: "A package with a known hole stays unnoticed.",
    steps: "Turn on Dependabot alerts.", page: SECURITY,
  },
};

export const STATE_MARK: Record<Answered, { glyph: string; word: string; tone: string }> = {
  yes: { glyph: "✓", word: "Yes", tone: "success" },
  no: { glyph: "✕", word: "No", tone: "danger" },
  unknown: { glyph: "?", word: "Unknown", tone: "attention" },
};

/** Said before everything else. "" when this login can not, as far as GitHub said. */
export function loginText(g: Guardrails): string {
  if (g.youBypass) return "The gh login on this computer can get around the rules. So can an agent that uses it.";
  if (g.admin) return "The gh login on this computer is an administrator here: it can change or remove the rules. So can an agent that uses it.";
  return "";
}

export function headline(g: Guardrails): string {
  const count = (s: Answered) => g.answers.filter((a) => a.state === s).length;
  const no = count("no"), unknown = count("unknown");
  if (!no && !unknown) return "All guardrails are on.";
  return [no ? `${no} of ${g.answers.length} ${no === 1 ? "is" : "are"} off` : "", unknown ? `${unknown} ${unknown === 1 ? "is" : "are"} not known` : ""].filter(Boolean).join(", ") + ".";
}

export const guardProblem = (g: Pick<Guardrails, "github">): Problem | undefined => (["notSignedIn", "rateLimited", "unreadable"].includes(g.github) ? "failed" : undefined);

const PLAN = "GitHub offers this for a private repository only on a paid plan. Upgrade, or make the repository public if it may be.";
/** What to do, and on which settings page. */
export function stepsOf(a: GuardAnswer): { steps: string; page: string } {
  const q = QUESTIONS[a.id];
  if (a.cause === "plan") return { steps: PLAN, page: q.page };
  if (a.cause === "noRules") return { steps: "First add a ruleset, as under the first question.", page: q.page };
  if (a.cause === "classic") return { steps: "In the branch protection rule, turn on “Do not allow bypassing the above settings” and empty the list of who may skip the pull request. If there are rulesets too, empty their bypass lists.", page: "settings/branches" };
  return { steps: q.steps, page: q.page };
}

/** A settings page on github.com, or null when the repository is not known. */
export const settingsUrl = (g: Guardrails, a: GuardAnswer): string | null => (g.slug && QUESTIONS[a.id] ? `https://github.com/${g.slug}/${stepsOf(a).page}` : null);
