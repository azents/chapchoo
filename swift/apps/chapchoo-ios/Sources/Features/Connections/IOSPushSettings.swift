import SwiftUI

struct IOSPushSettings: View {
  let active: ActiveClient
  @Environment(\.dismiss) private var dismiss
  @Environment(IOSPush.self) private var push

  var body: some View {
    NavigationStack {
      List {
        if !push.hasRoute {
          Text("This server has no compatible push service.")
            .foregroundStyle(ChapchooTheme.quiet)
        } else if push.binding == nil || push.authorization == .denied
          || push.authorization == .notDetermined
        {
          Button("Enable Notifications") { Task { await push.enable(active) } }
            .buttonStyle(.borderedProminent)
            .disabled(push.changing)
        }
        if push.binding != nil {
          Button("Turn Off Notifications", role: .destructive) {
            Task { await push.unbind(active) }
          }
          .buttonStyle(.bordered)
          .disabled(push.changing)
        }
        if let error = push.error { Text(error).foregroundStyle(ChapchooTheme.quiet) }
      }
      .navigationTitle("Notifications")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { dismiss() } }
    }
  }
}

struct SavedNotificationReplies: View {
  let active: ActiveClient
  let agentID: String
  let conversationID: String
  @Environment(\.dismiss) private var dismiss
  @State private var replies: [PendingNotificationReply] = []
  @State private var resend: PendingNotificationReply?
  @State private var replyError: String?
  @State private var checking = false

  var body: some View {
    NavigationStack {
      List {
        ForEach(replies) { reply in
          VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
            Text(reply.text).lineLimit(3)
            Button("Send Again") { resend = reply }
              .disabled(reply.removalRequested == true)
            Button("Delete Saved Reply", role: .destructive) {
              Task { await remove(reply) }
            }
          }
          .disabled(checking)
        }
        if let replyError { Text(replyError).foregroundStyle(ChapchooTheme.quiet) }
      }
      .navigationTitle("Saved replies")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { dismiss() } }
    }
    .task(id: active.changes.connected) {
      reloadReplies()
      if active.changes.connected {
        for reply in replies where !Task.isCancelled {
          if reply.removalRequested == true {
            await remove(reply)
          } else {
            await check(reply)
          }
        }
      }
    }
    .confirmationDialog(
      "Send this reply again?",
      isPresented: Binding(get: { resend != nil }, set: { if !$0 { resend = nil } }),
      titleVisibility: .visible, presenting: resend
    ) { reply in
      Button("Send Again") { Task { await check(reply, retry: true) } }
    } message: { _ in
      Text("The original reply may have been sent. Sending it again could create a duplicate.")
    }
  }

  private func reloadReplies() {
    do {
      replies = try PendingNotificationReply.saved(in: active.scope)
        .filter { $0.agentID == agentID && $0.conversationID == conversationID }
    } catch {
      replyError = ClientModel.message(error)
    }
  }

  private func remove(_ reply: PendingNotificationReply) async {
    do {
      if reply.state == .prepared {
        try reply.remove()
      } else {
        var pending = reply
        pending.removalRequested = true
        try pending.store()
        guard active.changes.connected else {
          reloadReplies()
          return
        }
        let record = try await active.agent(id: pending.agentID)
        let results = try await active.closeAttempt(pending.draft.key, agent: record.agent)
        guard results.disposition == .closed || results.disposition == .delivered else { return }
        if !results.hasAcceptance, let parent = pending.parent {
          let prior = try await active.closeAttempt(parent, agent: record.agent)
          guard prior.disposition == .closed || prior.disposition == .delivered else { return }
          for older in try PendingNotificationReply.saved(in: pending.scope)
          where older.id == parent.requestID && older.agentID == pending.agentID
            && older.conversationID == pending.conversationID
          {
            try older.remove()
          }
        }
        try pending.remove()
      }
    } catch {
      if !Task.isCancelled { replyError = ClientModel.message(error) }
    }
    reloadReplies()
  }

  private func check(_ reply: PendingNotificationReply, retry: Bool = false) async {
    guard !checking, reply.scope == active.scope, reply.removalRequested != true else { return }
    checking = true
    replyError = nil
    defer { checking = false }
    do {
      let record = try await active.agent(id: reply.agentID)
      let status = try await active.readAttempt(reply.draft.key, agent: record.agent)
      if status.disposition == .closed || status.disposition == .delivered
        || (status.hasAcceptance && status.disposition != .failed)
      {
        try reply.remove()
      } else if reply.expiresAt == nil,
        try await active.savedReplyAcceptance(reply.draft, agent: record.agent) != nil
      {
        try reply.remove()
      } else if retry {
        var parent = status.hasAcceptance ? reply.draft.key : reply.parent ?? reply.draft.key
        if status.hasAcceptance { parent.operationID = status.acceptance.id }
        try await sendAgain(reply, agent: record.agent, parent: parent)
      }
    } catch {
      if !Task.isCancelled { replyError = ClientModel.message(error) }
    }
    reloadReplies()
  }

  private func sendAgain(
    _ reply: PendingNotificationReply, agent: ClientAgent, parent: InputAttemptKey
  ) async throws {
    let snapshot = try await active.chatSnapshot(agent)
    guard snapshot.capture.conversationID == reply.conversationID else {
      throw ClientFailure.invalidResponse
    }
    let next = PendingNotificationReply(
      id: UUID().uuidString, scope: reply.scope, agentID: reply.agentID,
      conversationID: reply.conversationID, text: reply.text, state: .attempted,
      snapshotID: snapshot.capture.hasSnapshotID ? snapshot.capture.snapshotID : nil,
      expiresAt: Date().addingTimeInterval(30), parent: parent)
    try next.store()
    _ = try await active.sendSavedReply(next.draft, snapshot: snapshot)
    try reply.remove()
    try next.remove()
  }
}
