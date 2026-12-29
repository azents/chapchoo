import GRPCCore
import SwiftUI

struct IOSPushSettings: View {
  let active: ActiveClient
  @Environment(\.dismiss) private var dismiss
  @Environment(IOSPush.self) private var push

  var body: some View {
    NavigationStack {
      List {
        if push.authorization == .denied || push.authorization == .notDetermined {
          Button("Enable Notifications") { Task { await push.enable() } }
        }
        if push.choices.isEmpty {
          Text("This server has no compatible push service.")
            .foregroundStyle(ChapchooTheme.quiet)
        }
        ForEach(push.choices, id: \.id) { choice in
          Button {
            Task { await push.choose(choice, active: active) }
          } label: {
            HStack {
              Text(choice.name)
              Spacer()
              if push.binding?.choiceID == choice.id {
                Image(systemName: "checkmark").accessibilityLabel("Selected")
              }
            }
          }
          .disabled(push.changing)
        }
        if push.binding != nil {
          Button("Turn Off Notifications", role: .destructive) {
            Task { await push.unbind(active) }
          }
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
            Button("Check Delivery") { Task { await check(reply) } }
            Button("Send Again") { resend = reply }
            Button("Delete Saved Reply", role: .destructive) {
              do {
                try reply.remove()
                reloadReplies()
              } catch {
                replyError = ClientModel.message(error)
              }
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
    .task { reloadReplies() }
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

  private func check(_ reply: PendingNotificationReply, retry: Bool = false) async {
    guard !checking, reply.scope == active.scope else { return }
    checking = true
    replyError = nil
    defer { checking = false }
    do {
      let record = try await active.agent(id: reply.agentID)
      do {
        _ = try await active.findInput(reply.draft, agent: record.agent)
        try reply.remove()
      } catch InputResultFailure.notYetConfirmed {
        try await sendAgainIfRequested(reply, agent: record.agent, retry: retry)
      } catch let error as RPCError where error.code == .notFound {
        try await sendAgainIfRequested(reply, agent: record.agent, retry: retry)
      }
    } catch {
      if !Task.isCancelled { replyError = ClientModel.message(error) }
    }
    reloadReplies()
  }

  private func sendAgainIfRequested(
    _ reply: PendingNotificationReply, agent: ClientAgent, retry: Bool
  ) async throws {
    guard retry else {
      replyError = String(localized: "The server has no receipt for this saved reply.")
      return
    }
    let snapshot = try await active.chatSnapshot(agent)
    guard snapshot.capture.conversationID == reply.conversationID else {
      throw ClientFailure.invalidResponse
    }
    let next = PendingNotificationReply(
      id: UUID().uuidString, scope: reply.scope, agentID: reply.agentID,
      conversationID: reply.conversationID, text: reply.text, state: .attempted)
    try next.store()
    try reply.remove()
    _ = try await active.send(next.draft, snapshot: snapshot)
    try next.remove()
  }
}
