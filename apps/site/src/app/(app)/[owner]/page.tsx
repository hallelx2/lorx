// /{owner}: an account and its repositories, as the viewer may see them (public ones, plus
// private ones on your own page). Open to signed-out visitors, like the repositories it lists;
// an account that does not exist is a 404.
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { currentUser } from "@/lib/session.server";
import { byActivity } from "@/module/app/server/nav";
import { cardsOf } from "@/module/app/server/repo-cards";
import { listAccountRepos } from "@/module/app/server/repos";
import { getActivity, getContributions } from "@/module/app/server/activity";
import { ProfileView } from "@/module/app/views/ProfileView";

type Params = { params: Promise<{ owner: string }> };

/** The segment as typed; a stray `%` must not turn a 404 into a 500. */
function decode(seg: string): string {
  try {
    return decodeURIComponent(seg);
  } catch {
    return seg;
  }
}

export async function generateMetadata({ params }: Params): Promise<Metadata> {
  const { owner } = await params;
  return { title: `${decode(owner)} · Lorx` };
}

export default async function Page({ params }: Params) {
  const owner = decode((await params).owner);
  const [me, listed] = await Promise.all([currentUser(), listAccountRepos(owner)]);
  if (!listed) notFound();
  const [cards, contributions, activity] = await Promise.all([cardsOf(byActivity(listed)), getContributions(owner), getActivity(owner, 20)]);
  const isMe = !!me && me.username.toLowerCase() === owner.toLowerCase();
  // Account names are case-insensitive; show the account's own spelling where a repository has it.
  const username = listed[0]?.owner.username ?? (isMe ? me!.username : owner);
  return (
    <ProfileView
      username={username}
      name={isMe ? me!.name : null}
      isMe={isMe}
      cards={cards}
      contributions={contributions}
      activity={activity}
      now={Date.now()}
    />
  );
}
