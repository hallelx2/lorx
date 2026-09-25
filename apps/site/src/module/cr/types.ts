// The API shapes the change request screens read, named once.
import type { components } from "@lorx/api";

type S = components["schemas"];

export type Repo = S["RepoOut"];
export type CrSummary = S["CrSummary"];
export type CrList = S["CrList"];
export type CrDetail = S["CrDetail"];
export type CrFiles = S["CrFiles"];
export type CrCommits = S["CrCommits"];
export type Commit = S["CommitOut"];
export type DiffFile = S["DiffFile"];
export type DiffHunk = S["DiffHunk"];
export type DiffLine = S["DiffLine"];
export type Thread = S["ThreadOut"];
export type ThreadList = S["ThreadList"];
export type Comment = S["CommentOut"];
export type Review = S["ReviewOut"];
export type TimelineEntry = S["TimelineEntry"];
export type Revision = S["RevisionOut"];
export type Ref = S["RefOut"];
export type Conflicts = S["Conflicts"];
export type ConflictFile = S["ConflictFile"];
export type ResolvedFile = S["ResolvedFile"];
export type AnchorIn = S["AnchorIn"];
export type Mergeable = S["MergeableOut"];
export type Comparison = S["Comparison"];

/** The states the list filters by. `open` includes drafts, as the API counts them. */
export const LIST_STATES = ["open", "draft", "merged", "closed", "all"] as const;
export type ListState = (typeof LIST_STATES)[number];

export const SORTS = { new: "Newest", old: "Oldest", updated: "Recently updated" } as const;
export type Sort = keyof typeof SORTS;

export type MergeMethod = "merge" | "squash" | "rebase";

// Auto-merge (PUT/DELETE …/crs/{n}/auto-merge and CrDetail.auto_merge) lands with the server's
// PR #35 (HAL-1499), which is not on main yet, so @lorx/api does not have these types. They are
// written here exactly as that branch's openapi.json has them (AutoMergeOut, ArmRequest).
// TEMPORARY: once #35 merges and packages/api is regenerated, replace them with
// S["AutoMergeOut"] and S["ArmRequest"] and drop the casts in client/mutate.ts.
export type AutoMerge = {
  method: string;
  delete_branch: boolean;
  commit_title?: string | null;
  commit_message?: string | null;
  enabled_at: string;
  /** Who armed it: it merges as them. */
  enabled_by?: string | null;
};
export type ArmRequest = { method: string; delete_branch?: boolean; commit_title?: string | null; commit_message?: string | null };
