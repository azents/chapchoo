import { MessageReadSession } from "@chapchoo/chat/containers/useMessageReader";
import type { ChatSubmission } from "@chapchoo/chat/types";
import type { ChatReadingPosition } from "@chapchoo/chat/containers/useFloatingChat";
import type { Agent, Profile } from "./desktop";

export const refreshAfter = 60_000;
export const retainOnFailure = 5 * 60_000;

export interface CachedValue<T> {
  value: T;
  checkedAt: number;
}

export interface RetainedChat {
  messages: MessageReadSession;
  position: ChatReadingPosition | undefined;
  draft: string;
  draftFiles: File[];
  taskReportId?: string;
  taskHistory?: boolean;
  submissions: ChatSubmission[];
}

export function desktopContextKey(
  installationAddress: string,
  accountId?: string,
  apiOrigin?: string,
  workspaceId?: string,
): string {
  return JSON.stringify(
    [installationAddress, accountId, apiOrigin, workspaceId].filter(
      (part) => part !== undefined,
    ),
  );
}

export class DesktopReadCache {
  readonly agents = new Map<string, CachedValue<Agent[]>>();
  private readonly generations = new Map<string, number>();
  private readonly chatGenerations = new Map<
    string,
    { context: string; agentId: string; generation: number }
  >();
  private readonly profiles = new Map<
    string,
    { read: Promise<Profile[]>; checkedAt?: number }
  >();
  private readonly chats = new Map<
    string,
    { context: string; value: RetainedChat }
  >();

  generation(context: string): number {
    const known = this.generations.get(context) ?? 0;
    this.generations.set(context, known);
    return known;
  }

  chatGeneration(context: string, agentId: string): number {
    const key = JSON.stringify([context, agentId]);
    const current = this.chatGenerations.get(key);
    if (current) return current.generation;
    this.chatGenerations.set(key, { context, agentId, generation: 0 });
    return 0;
  }

  chat(context: string, agentId: string): RetainedChat {
    const key = JSON.stringify([context, agentId]);
    const previous = this.chats.get(key);
    if (previous) this.chats.delete(key);
    previous?.value.messages.expireStale();
    const value = previous?.value ?? {
      messages: new MessageReadSession(
        {
          agentId,
          messages: [],
          window: { type: "latest" },
          through: 0n,
          renderedAt: 0,
        },
        false,
        true,
      ),
      position: undefined,
      draft: "",
      draftFiles: [],
      submissions: [],
    };
    this.chats.set(key, { context, value });
    let size = 0;
    for (const [cacheKey, entry] of [...this.chats].reverse()) {
      const bytes = entry.value.messages
        .getSnapshot()
        .region.messages.reduce(
          (bytes, message) => bytes + 2 * message.text.length,
          0,
        );
      if (
        cacheKey !== key &&
        (size + bytes > 32 * 1024 * 1024 || this.chats.size > 20)
      ) {
        this.chats.delete(cacheKey);
      } else {
        size += bytes;
      }
    }
    return value;
  }

  readProfiles(
    context: string,
    fetch: () => Promise<Profile[]>,
  ): Promise<Profile[]> {
    const previous = this.profiles.get(context);
    if (
      previous &&
      (previous.checkedAt === undefined ||
        Date.now() - previous.checkedAt < refreshAfter)
    )
      return previous.read;
    const entry: { read: Promise<Profile[]>; checkedAt?: number } = {
      read: fetch()
        .then((value) => {
          entry.checkedAt = Date.now();
          return value;
        })
        .catch((error: unknown) => {
          if (this.profiles.get(context) === entry)
            this.profiles.delete(context);
          throw error;
        }),
    };
    this.profiles.set(context, entry);
    return entry.read;
  }

  clear(prefix: string, agentId?: string): void {
    const matches = (context: string): boolean =>
      context === prefix || context.startsWith(`${prefix.slice(0, -1)},`);
    if (agentId === undefined) {
      for (const [key, generation] of this.generations) {
        if (matches(key)) this.generations.set(key, generation + 1);
      }
      for (const key of this.agents.keys()) {
        if (matches(key)) this.agents.delete(key);
      }
      for (const key of this.profiles.keys()) {
        if (matches(key)) this.profiles.delete(key);
      }
    }
    for (const [key, entry] of this.chatGenerations) {
      if (
        matches(entry.context) &&
        (agentId === undefined || entry.agentId === agentId)
      ) {
        this.chatGenerations.set(key, {
          ...entry,
          generation: entry.generation + 1,
        });
      }
    }
    for (const [key, entry] of this.chats) {
      if (
        matches(entry.context) &&
        (!agentId ||
          entry.value.messages.getSnapshot().region.agentId === agentId)
      ) {
        this.chats.delete(key);
        entry.value.draft = "";
        entry.value.submissions = [];
        entry.value.position = undefined;
        entry.value.messages.clear();
      }
    }
  }
}
