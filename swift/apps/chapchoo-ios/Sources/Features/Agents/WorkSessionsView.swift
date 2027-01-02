import Foundation
import SwiftUI

private typealias Session = Chapchoo_Computers_WorkSessionRow
private typealias TimelineItem = Chapchoo_Computers_WorkSessionTimelineItem

struct WorkSessionLinks: View {
  let active: ActiveClient
  let task: Chapchoo_Computers_AgentTaskRequest
  @State private var sessions: [Session] = []
  @State private var coordination: [Chapchoo_Computers_WorkSessionCoordinationEvent] = []

  var body: some View {
    Group {
      if !sessions.isEmpty {
        Text("Work Sessions").font(.headline)
        ForEach(sessions, id: \.sessionID) { session in
          NavigationLink {
            WorkSessionView(active: active, task: task, session: session)
          } label: {
            HStack(spacing: ChapchooMetrics.mediumSpacing) {
              Image(systemName: "terminal").font(.system(size: 20))
                .accessibilityHidden(true)
              VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
                Text(session.title).font(.subheadline.weight(.semibold))
                HStack(spacing: ChapchooMetrics.smallSpacing) {
                  Text(verbatim: "Codex")
                  Text(verbatim: "·").accessibilityHidden(true)
                  Text(workSessionStatus(session))
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
              }
              Spacer(minLength: 0)
              Image(systemName: "chevron.forward").font(.caption).accessibilityHidden(true)
            }
            .frame(minHeight: ChapchooMetrics.touchTarget)
            .contentShape(.rect)
          }
        }
      }
      if !coordination.isEmpty {
        DisclosureGroup("Recent Coordination") {
          VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
            ForEach(coordination, id: \.eventID) { event in
              VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
                Text(workCoordinationLabel(event.kind)).font(.subheadline.weight(.semibold))
                Text(event.sessionTitle).font(.footnote).foregroundStyle(.secondary)
                Text(
                  Date(timeIntervalSince1970: Double(event.occurredAtMs) / 1000),
                  format: .dateTime.month().day().hour().minute()
                )
                .font(.caption).foregroundStyle(.secondary)
              }
            }
          }.padding(.vertical, ChapchooMetrics.smallSpacing)
        }
      }
    }
    .task(id: task.taskID) {
      await refresh()
      for await _ in active.changes.updates(.agent(task.agentID)) { await refresh() }
    }
  }

  private func refresh() async {
    if let result = try? await active.listWorkSessions(task), !Task.isCancelled {
      sessions = result.sessions
      coordination = result.coordination
    }
  }
}

private func workCoordinationLabel(_ kind: String) -> LocalizedStringKey {
  switch kind {
  case "PROGRESS": "Progress Reported"
  case "QUESTION": "Question Received"
  case "RESULT": "Result Reported"
  case "FAILURE": "Failure Reported"
  case "OWNER_INSTRUCTION": "Owner Instruction Received"
  default: "Recent Coordination"
  }
}

private struct WorkSessionView: View {
  let active: ActiveClient
  let task: Chapchoo_Computers_AgentTaskRequest
  let session: Session
  @State private var current: Session?
  @State private var items: [TimelineItem] = []
  @State private var nextBefore: Int64?
  @State private var loaded = false
  @State private var reading = false
  @State private var refreshNeeded = false
  @State private var error: String?
  @State private var draft = ""
  @State private var request: (id: String, text: String)?
  @State private var performing = false
  @State private var confirmStop = false
  @State private var confirmAll = false
  @State private var allStopRequest: String?
  @State private var resendConfirmation: TimelineItem?
  @State private var resendRequests: [String: String] = [:]

  private var scope: Chapchoo_Computers_WorkSessionOwnerScope {
    var scope = Chapchoo_Computers_WorkSessionOwnerScope()
    scope.task = task
    scope.sessionID = session.sessionID
    return scope
  }

  var body: some View {
    WorkSessionApprovals(active: active, agentID: task.agentID, sessionID: session.sessionID) {
      approvals, select in
      sessionContent(approvals: approvals, select: select)
    }
  }

  private func sessionContent(
    approvals: [WorkSessionApproval], select: @escaping (WorkSessionApproval) -> Void
  ) -> some View {
    ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      ChapchooStack(gap: .group) {
        Text(workSessionStatus(current ?? session)).font(.footnote).foregroundStyle(
          .secondary)
        if !loaded && error == nil {
          ProgressView().frame(maxWidth: .infinity)
        }
        if let error {
          ChapchooRetryNotice(message: error) { Task { await read() } }
        }
        if let nextBefore {
          Button("Earlier Work Session Events") { Task { await read(before: nextBefore) } }
            .disabled(reading)
        }
        ForEach(items, id: \.ordinal) { item in
          WorkSessionEvent(active: active, scope: scope, item: item)
          if item.hasResendInstructionID {
            Button("Resend Instruction") { resendConfirmation = item }
              .buttonStyle(.bordered)
              .disabled(performing)
          }
        }
        ForEach(approvals) { request in
          WorkSessionApprovalButton(request: request) { select(request) }
        }
      }
    }
    .safeAreaInset(edge: .bottom) {
      if (current ?? session).canInstruct {
        HStack(alignment: .bottom, spacing: ChapchooMetrics.mediumSpacing) {
          TextField("Message Codex", text: $draft, axis: .vertical)
            .textFieldStyle(.roundedBorder).lineLimit(1...4)
          Button {
            Task { await send() }
          } label: {
            Image(systemName: "arrow.up")
              .frame(minWidth: ChapchooMetrics.touchTarget, minHeight: ChapchooMetrics.touchTarget)
          }
          .accessibilityLabel("Send")
          .buttonStyle(.borderedProminent)
          .disabled(performing || draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .padding(ChapchooTheme.contentPadding)
        .background(.bar)
      }
    }
    .navigationTitle(session.title)
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      ToolbarItem(placement: .primaryAction) {
        Menu {
          if (current ?? session).canStop {
            Button("Stop Work Session", systemImage: "stop", role: .destructive) {
              confirmStop = true
            }
          }
          Button("Stop All Work", systemImage: "stop.circle", role: .destructive) {
            confirmAll = true
          }
        } label: {
          Image(systemName: "ellipsis.circle").accessibilityLabel("Work Session Actions")
        }
        .disabled(performing)
      }
    }
    .confirmationDialog(
      "Stop this work session?", isPresented: $confirmStop, titleVisibility: .visible
    ) {
      Button("Stop Work Session", role: .destructive) { Task { await stop() } }
    }
    .confirmationDialog(
      "Stop the main conversation and active work sessions?", isPresented: $confirmAll,
      titleVisibility: .visible
    ) {
      Button("Stop All Work", role: .destructive) { Task { await stop(all: true) } }
    }
    .task(id: session.sessionID) {
      await read()
      for await _ in active.changes.updates(.agent(task.agentID)) { await read() }
    }
    .alert(
      "Resend Instruction",
      isPresented: Binding(
        get: { resendConfirmation != nil },
        set: { if !$0 { resendConfirmation = nil } }
      ),
      presenting: resendConfirmation
    ) { item in
      Button("Resend Instruction") { Task { await resend(item) } }
      Button("Cancel", role: .cancel) {}
    } message: { _ in
      Text("Codex may already have received this instruction. Resending can repeat its effects.")
    }
  }

  private func read(before: Int64? = nil) async {
    guard !reading else {
      if before == nil { refreshNeeded = true }
      return
    }
    reading = true
    defer {
      reading = false
      if refreshNeeded {
        refreshNeeded = false
        Task { await read() }
      }
    }
    var query = Chapchoo_Computers_WorkSessionTimelineRequest()
    query.scope = scope
    query.limit = 24
    if let before { query.before = before }
    do {
      let page = try await active.workSessionHistory(query)
      try Task.checkCancellation()
      var merged = Dictionary(uniqueKeysWithValues: items.map { ($0.ordinal, $0) })
      for item in page.items { merged[item.ordinal] = item }
      if before == nil, let latest = items.last?.ordinal {
        var gap = page.hasNextBefore ? page.nextBefore : nil
        while let cursor = gap, cursor - 1 > latest {
          query.before = cursor
          let earlier = try await active.workSessionHistory(query)
          try Task.checkCancellation()
          for item in earlier.items { merged[item.ordinal] = item }
          gap = earlier.hasNextBefore && earlier.nextBefore < cursor ? earlier.nextBefore : nil
        }
      }
      if page.hasSession { current = page.session }
      items = merged.values.sorted { $0.ordinal < $1.ordinal }
      if !loaded || before != nil { nextBefore = page.hasNextBefore ? page.nextBefore : nil }
      loaded = true
      error = nil
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  private func resend(_ item: TimelineItem) async {
    guard item.hasResendInstructionID, item.hasInstructionText, !performing else { return }
    let original = item.resendInstructionID
    let requestID = resendRequests[original] ?? UUID().uuidString
    resendRequests[original] = requestID
    performing = true
    defer { performing = false }
    var input = Chapchoo_Computers_WorkSessionOwnerInstruction()
    input.scope = scope
    input.requestID = requestID
    input.text = item.instructionText
    input.replacesInstructionID = original
    do {
      _ = try await active.instructWorkSession(input)
      resendRequests.removeValue(forKey: original)
      if let index = items.firstIndex(where: { $0.resendInstructionID == original }) {
        items[index].clearResendInstructionID()
      }
      await read()
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  private func send() async {
    let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !text.isEmpty, !performing else { return }
    performing = true
    defer { performing = false }
    let pending = request.flatMap { $0.text == text ? $0 : nil } ?? (UUID().uuidString, text)
    request = pending
    var input = Chapchoo_Computers_WorkSessionOwnerInstruction()
    input.scope = scope
    input.requestID = pending.0
    input.text = text
    do {
      _ = try await active.instructWorkSession(input)
      if draft.trimmingCharacters(in: .whitespacesAndNewlines) == text { draft = "" }
      request = nil
      await read()
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  private func stop(all: Bool = false) async {
    guard !performing else { return }
    performing = true
    defer { performing = false }
    var input = Chapchoo_Computers_WorkSessionOwnerStop()
    input.scope = scope
    let latest = current ?? session
    if latest.hasGeneration { input.generation = latest.generation }
    do {
      if all {
        let id = allStopRequest ?? UUID().uuidString
        allStopRequest = id
        var allInput = Chapchoo_Conversations_OwnerAllStopRequest()
        allInput.agentID = task.agentID
        allInput.requestID = id
        try await active.stopAllAgentWork(allInput)
        allStopRequest = nil
      } else {
        try await active.stopWorkSession(input)
      }
      await read()
    } catch {
      self.error = ClientModel.message(error)
    }
  }
}

private struct WorkSessionEvent: View {
  let active: ActiveClient
  let scope: Chapchoo_Computers_WorkSessionOwnerScope
  let item: TimelineItem
  @State private var expandedFields: [String: Data] = [:]
  @State private var loading = false
  @State private var failed = false

  private struct TextPart: Decodable { let text: String }

  private var message: String {
    if item.hasInstructionText { return item.instructionText }
    let decoder = JSONDecoder()
    return field("CONTENT").split(separator: "\n").compactMap { line in
      let data = Data(line.utf8)
      return (try? decoder.decode(TextPart.self, from: data).text)
        ?? (try? decoder.decode(String.self, from: data))
    }.joined()
  }

  var body: some View {
    let tool = item.kind == "TOOL" || item.kind == "PLAN"
    let truncated = item.fields.filter {
      $0.totalBytes > Int64($0.body.count) && expandedFields[$0.name] == nil
    }
    if tool || !message.isEmpty || !truncated.isEmpty {
      VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
        if tool {
          DisclosureGroup(
            field("TITLE").isEmpty ? String(localized: "Codex Activity") : field("TITLE")
          ) {
            let output = ["TOOL_OUTPUT", "LOCATIONS", "DESCRIPTION"].map(field).first {
              !$0.isEmpty
            }
            Text(verbatim: output ?? message).font(.footnote.monospaced()).textSelection(.enabled)
          }
        } else {
          HStack {
            Text(author).font(.caption.weight(.semibold))
            if item.hasInstructionState {
              Text(workSessionStatus(item.instructionState)).font(.caption).foregroundStyle(
                .secondary)
            }
          }
          MarkdownContent(source: message).frame(maxWidth: .infinity, alignment: .leading)
        }
        if !truncated.isEmpty {
          Button(failed ? "Try Again" : "Show Full Item") { Task { await expand(truncated) } }
            .disabled(loading)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      .padding(ChapchooTheme.contentPadding)
      .chapchooCard()
    }
  }

  private var author: LocalizedStringKey {
    switch item.kind {
    case "OWNER": "You"
    case "ASSIGNMENT", "AGENT": "Main Agent"
    default: "Codex"
    }
  }

  private func field(_ name: String) -> String {
    let data = expandedFields[name] ?? item.fields.first { $0.name == name }?.body ?? Data()
    return String(decoding: data, as: UTF8.self)
  }

  private func expand(_ fields: [Chapchoo_Computers_WorkSessionTimelineField]) async {
    guard !loading else { return }
    loading = true
    failed = false
    defer { loading = false }
    do {
      for field in fields {
        var body = field.body
        while Int64(body.count) < field.totalBytes {
          guard let offset = UInt32(exactly: body.count) else {
            throw ClientFailure.invalidResponse
          }
          var query = Chapchoo_Computers_WorkSessionTimelineMore()
          query.scope = scope
          query.ordinal = item.ordinal
          query.field = field.name
          query.offset = offset
          let result = try await active.readWorkSessionField(query)
          guard !result.body.isEmpty else { throw ClientFailure.invalidResponse }
          body.append(result.body)
        }
        expandedFields[field.name] = body
      }
    } catch is CancellationError {
      return
    } catch {
      failed = true
    }
  }
}

private func workSessionStatus(_ session: Session) -> LocalizedStringKey {
  if session.awaitingApproval { return "Waiting for Approval" }
  return workSessionStatus(session.state)
}

private func workSessionStatus(_ state: String) -> LocalizedStringKey {
  switch state {
  case "QUEUED": "Queued"
  case "RESERVED": "Preparing"
  case "STARTING": "Starting"
  case "RUNNING", "ACTIVE": "Running"
  case "WAITING_APPROVAL": "Approval Required"
  case "STOPPING": "Stopping"
  case "STOPPED": "Stopped"
  case "ENDED", "COMPLETED", "FINISHED": "Completed"
  case "FAILED": "Failed"
  case "INTERRUPTED": "Interrupted"
  case "PENDING": "Pending"
  case "POSSIBLE": "Sending"
  case "DELIVERED": "Delivered"
  case "UNCERTAIN": "Delivery Unconfirmed"
  default: "Work Session"
  }
}

struct WorkSessionApproval: Identifiable {
  let wire: Chapchoo_Computers_WorkSessionLiveApproval
  let question: LiveChatQuestion
  var id: String { wire.generation + ":" + wire.responder }
}

struct WorkSessionApprovalButton: View {
  let request: WorkSessionApproval
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      Label {
        VStack(alignment: .leading) {
          Text("Respond to Request").font(.subheadline.weight(.semibold))
          Text(request.wire.title).font(.footnote).foregroundStyle(.secondary)
        }
      } icon: {
        Image(systemName: "questionmark.bubble")
      }
    }
    .buttonStyle(.bordered)
  }
}

struct WorkSessionApprovals<Content: View>: View {
  let active: ActiveClient
  let agentID: String
  var sessionID: String?
  var notificationID: String?
  var notificationResolved: ((Bool) -> Void)?
  @ViewBuilder var content:
    ([WorkSessionApproval], @escaping (WorkSessionApproval) -> Void) -> Content
  @State private var openedNotification: String?
  @State private var requests: [WorkSessionApproval] = []
  @State private var selected: WorkSessionApproval?
  @State private var busy = false
  @State private var failure: String?

  var body: some View {
    content(requests) { request in
      failure = nil
      selected = request
    }
    .sheet(item: $selected) { request in
      ChatQuestionView(
        question: request.question, busy: busy, failure: failure,
        canRespond: requests.contains { $0.id == request.id },
        assignment: request.wire.title
      ) { answer in
        Task { await submit(answer, to: request) }
      }
    }
    .task(id: notificationID) {
      guard let notificationID, openedNotification != notificationID else { return }
      await refresh()
      guard !Task.isCancelled else { return }
      openNotification()
      if openedNotification != notificationID {
        openedNotification = notificationID
        notificationResolved?(false)
      }
    }
    .task(id: agentID) {
      await refresh()
      for await _ in active.changes.updates(.agent(agentID)) {
        await refresh()
      }
    }
  }

  private func refresh() async {
    var input = Chapchoo_Computers_AgentRequest()
    input.agentID = agentID
    guard let result = try? await active.workSessionApprovals(input), !Task.isCancelled else {
      return
    }
    requests = result.requests.compactMap { request in
      guard sessionID == nil || request.scope.sessionID == sessionID,
        let content = try? decodeLiveQuestion(request.kind, bytes: request.question, session: nil)
      else { return nil }
      return WorkSessionApproval(
        wire: request,
        question: LiveChatQuestion(
          token: request.responder, content: content, target: .init(), conversationID: ""))
    }
  }

  private func openNotification() {
    guard let notificationID, openedNotification != notificationID,
      let request = requests.first(where: { $0.wire.notificationID == notificationID })
    else { return }
    openedNotification = notificationID
    failure = nil
    selected = request
    notificationResolved?(true)
  }

  private func submit(_ answer: Chapchoo_Conversations_TypedAnswer, to request: WorkSessionApproval)
    async
  {
    guard !busy else { return }
    var input = Chapchoo_Computers_WorkSessionOwnerAnswer()
    input.scope = request.wire.scope
    input.generation = request.wire.generation
    input.responder = request.wire.responder
    input.answer = answer
    busy = true
    defer { busy = false }
    do {
      try await active.answerWorkSession(input)
      requests.removeAll { $0.id == request.id }
      selected = nil
    } catch {
      failure = ClientModel.message(error)
      await refresh()
    }
  }
}

struct WorkSessionLimitForm: View {
  let active: ActiveClient
  let agentID: String
  @State private var setting: Chapchoo_Computers_WorkSessionLimitStatus?
  @State private var value = ""
  @State private var saving = false
  @State private var error: String?

  var body: some View {
    Group {
      if let setting {
        DisclosureGroup("Maximum Active Work Sessions") {
          VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
            TextField("Maximum Active Work Sessions", text: $value).keyboardType(.numberPad)
              .textFieldStyle(.roundedBorder)
            HStack {
              Button("Save") {
                if let limit = UInt32(value), limit > 0 { Task { await save(limit) } }
              }
              .buttonStyle(.borderedProminent)
              .disabled(saving || (UInt32(value) ?? 0) == 0 || UInt32(value) == setting.limit)
              if !setting.isDefaultLimit {
                Button("Use Default") { Task { await save(nil) } }
                  .buttonStyle(.bordered)
                  .disabled(saving)
              }
            }
            if let error { Text(error).font(.footnote).foregroundStyle(.secondary) }
          }
        }.padding(.vertical, ChapchooMetrics.mediumSpacing)
      }
    }
    .task(id: agentID) {
      var request = Chapchoo_Computers_AgentRequest()
      request.agentID = agentID
      if let current = try? await active.getWorkSessionLimit(request), !Task.isCancelled {
        setting = current
        value = String(current.limit)
      }
    }
  }

  private func save(_ limit: UInt32?) async {
    guard !saving else { return }
    saving = true
    error = nil
    defer { saving = false }
    var request = Chapchoo_Computers_WorkSessionOwnerLimit()
    request.agentID = agentID
    if let limit { request.limit = limit }
    do {
      let current = try await active.setWorkSessionLimit(request)
      setting = current
      value = String(current.limit)
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }
}
