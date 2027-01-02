import Foundation
import Observation
import SwiftUI

private typealias Session = Chapchoo_Computers_WorkSessionRow
private typealias TimelineItem = Chapchoo_Computers_WorkSessionTimelineItem

struct WorkSessionLinks: View {
  let active: ActiveClient
  let task: Chapchoo_Computers_AgentTaskRequest
  @State private var state = WorkSessionListState()

  var body: some View {
    Group {
      if !state.sessions.isEmpty {
        Text("Work Sessions").font(.headline)
        ForEach(state.sessions, id: \.sessionID) { session in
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
      if !state.coordination.isEmpty {
        DisclosureGroup("Recent Coordination") {
          VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
            ForEach(state.coordination, id: \.eventID) { event in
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
      await state.refresh(active: active, task: task)
      for await _ in active.changes.updates(.agent(task.agentID)) {
        await state.refresh(active: active, task: task)
      }
    }
  }

}

@MainActor
@Observable
private final class WorkSessionListState {
  private(set) var sessions: [Session] = []
  private(set) var coordination: [Chapchoo_Computers_WorkSessionCoordinationEvent] = []

  func refresh(active: ActiveClient, task: Chapchoo_Computers_AgentTaskRequest) async {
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
  @State private var state: WorkSessionState
  @State private var confirmStop = false
  @State private var confirmAll = false
  @State private var resendConfirmation: TimelineItem?

  init(active: ActiveClient, task: Chapchoo_Computers_AgentTaskRequest, session: Session) {
    self.active = active
    self.task = task
    self.session = session
    _state = State(initialValue: WorkSessionState(active: active, task: task, session: session))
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
    @Bindable var state = state
    return ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      ChapchooStack(gap: .group) {
        Text(workSessionStatus(state.current ?? session)).font(.footnote).foregroundStyle(
          .secondary)
        if !state.loaded && state.error == nil {
          ProgressView().frame(maxWidth: .infinity)
        }
        if let error = state.error {
          ChapchooRetryNotice(message: error) { Task { await state.read() } }
        }
        if let nextBefore = state.nextBefore {
          Button("Earlier Work Session Events") { Task { await state.read(before: nextBefore) } }
            .disabled(state.reading)
        }
        ForEach(state.items, id: \.ordinal) { item in
          let expansion = state.expansion(for: item)
          WorkSessionEvent(
            item: item, expandedFields: expansion?.fields ?? [:],
            loading: expansion?.loading == true, failed: expansion?.failed == true
          ) {
            Task { await state.expand(item) }
          }
          if item.hasResendInstructionID {
            Button("Resend Instruction") { resendConfirmation = item }
              .buttonStyle(.bordered)
              .disabled(state.performing)
          }
        }
        ForEach(approvals) { request in
          WorkSessionApprovalButton(request: request) { select(request) }
        }
      }
    }
    .safeAreaInset(edge: .bottom) {
      if (state.current ?? session).canInstruct {
        HStack(alignment: .bottom, spacing: ChapchooMetrics.mediumSpacing) {
          TextField("Message Codex", text: $state.draft, axis: .vertical)
            .textFieldStyle(.roundedBorder).lineLimit(1...4)
          Button {
            Task { await state.send() }
          } label: {
            Image(systemName: "arrow.up")
              .frame(minWidth: ChapchooMetrics.touchTarget, minHeight: ChapchooMetrics.touchTarget)
          }
          .accessibilityLabel("Send")
          .buttonStyle(.borderedProminent)
          .disabled(
            state.performing || state.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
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
          if (state.current ?? session).canStop {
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
        .disabled(state.performing)
      }
    }
    .confirmationDialog(
      "Stop this work session?", isPresented: $confirmStop, titleVisibility: .visible
    ) {
      Button("Stop Work Session", role: .destructive) { Task { await state.stop() } }
    }
    .confirmationDialog(
      "Stop the main conversation and active work sessions?", isPresented: $confirmAll,
      titleVisibility: .visible
    ) {
      Button("Stop All Work", role: .destructive) { Task { await state.stop(all: true) } }
    }
    .task(id: session.sessionID) {
      await state.read()
      for await _ in active.changes.updates(.agent(task.agentID)) { await state.read() }
    }
    .alert(
      "Resend Instruction",
      isPresented: Binding(
        get: { resendConfirmation != nil },
        set: { if !$0 { resendConfirmation = nil } }
      ),
      presenting: resendConfirmation
    ) { item in
      Button("Resend Instruction") { Task { await state.resend(item) } }
      Button("Cancel", role: .cancel) {}
    } message: { _ in
      Text("Codex may already have received this instruction. Resending can repeat its effects.")
    }
  }
}

private struct WorkSessionExpansion {
  let id: UUID
  let source: [Chapchoo_Computers_WorkSessionTimelineField]
  var fields: [String: Data] = [:]
  var loading = true
  var failed = false
}

@MainActor
@Observable
private final class WorkSessionState {
  private let active: ActiveClient
  private let task: Chapchoo_Computers_AgentTaskRequest
  private let session: Session
  private(set) var current: Session?
  private(set) var items: [TimelineItem] = []
  private(set) var nextBefore: Int64?
  private(set) var loaded = false
  private(set) var reading = false
  private var refreshNeeded = false
  private(set) var error: String?
  var draft = ""
  private var request: (id: String, text: String)?
  private(set) var performing = false
  private var allStopRequest: String?
  private var resendRequests: [String: String] = [:]
  private var expansions: [Int64: WorkSessionExpansion] = [:]

  init(active: ActiveClient, task: Chapchoo_Computers_AgentTaskRequest, session: Session) {
    self.active = active
    self.task = task
    self.session = session
  }

  private var scope: Chapchoo_Computers_WorkSessionOwnerScope {
    var scope = Chapchoo_Computers_WorkSessionOwnerScope()
    scope.task = task
    scope.sessionID = session.sessionID
    return scope
  }

  func read(before: Int64? = nil) async {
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
      for item in page.items {
        expansions.removeValue(forKey: item.ordinal)
        merged[item.ordinal] = item
      }
      if before == nil, let latest = items.last?.ordinal {
        var gap = page.hasNextBefore ? page.nextBefore : nil
        while let cursor = gap, cursor - 1 > latest {
          query.before = cursor
          let earlier = try await active.workSessionHistory(query)
          try Task.checkCancellation()
          for item in earlier.items {
            expansions.removeValue(forKey: item.ordinal)
            merged[item.ordinal] = item
          }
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

  func resend(_ item: TimelineItem) async {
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

  func send() async {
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

  func stop(all: Bool = false) async {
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
  func expansion(for item: TimelineItem) -> WorkSessionExpansion? {
    guard let entry = expansions[item.ordinal], entry.source == item.fields else { return nil }
    return entry
  }

  func expand(_ item: TimelineItem) async {
    let previous = expansion(for: item)
    guard previous?.loading != true else { return }
    let fields = item.fields.filter {
      $0.totalBytes > Int64($0.body.count) && previous?.fields[$0.name] == nil
    }
    guard !fields.isEmpty else { return }
    var expanded = WorkSessionExpansion(
      id: UUID(), source: item.fields, fields: previous?.fields ?? [:])
    expansions[item.ordinal] = expanded
    defer {
      if expansions[item.ordinal]?.id == expanded.id {
        expanded.loading = false
        expansions[item.ordinal] = expanded
      }
    }
    do {
      for field in fields {
        var body = field.body
        while Int64(body.count) < field.totalBytes {
          try Task.checkCancellation()
          guard
            expansions[item.ordinal]?.id == expanded.id,
            let offset = UInt32(exactly: body.count)
          else { throw ClientFailure.invalidResponse }
          var query = Chapchoo_Computers_WorkSessionTimelineMore()
          query.scope = scope
          query.ordinal = item.ordinal
          query.field = field.name
          query.offset = offset
          let result = try await active.readWorkSessionField(query)
          guard
            result.totalBytes == field.totalBytes, !result.body.isEmpty,
            Int64(result.body.count) <= field.totalBytes - Int64(body.count)
          else {
            throw ClientFailure.invalidResponse
          }
          body.append(result.body)
        }
        expanded.fields[field.name] = body
      }
    } catch is CancellationError {
      return
    } catch {
      expanded.failed = true
    }
  }
}

private struct WorkSessionEvent: View {
  let item: TimelineItem
  let expandedFields: [String: Data]
  let loading: Bool
  let failed: Bool
  let onExpand: () -> Void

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
          Button(failed ? "Try Again" : "Show Full Item", action: onExpand)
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
  @State private var state = WorkSessionApprovalState()

  var body: some View {
    @Bindable var state = state
    return content(state.requests, state.select)
      .sheet(item: $state.selected) { request in
        ChatQuestionView(
          question: request.question, busy: state.busy, failure: state.failure,
          canRespond: state.requests.contains { $0.id == request.id },
          assignment: request.wire.title
        ) { answer in
          Task {
            await state.submit(
              answer, to: request, active: active, agentID: agentID, sessionID: sessionID)
          }
        }
      }
      .task(id: notificationID) {
        guard let notificationID, state.openedNotification != notificationID else { return }
        await state.refresh(active: active, agentID: agentID, sessionID: sessionID)
        guard !Task.isCancelled else { return }
        if let resolved = state.openNotification(notificationID) {
          notificationResolved?(resolved)
        }
      }
      .task(id: agentID) {
        await state.refresh(active: active, agentID: agentID, sessionID: sessionID)
        for await _ in active.changes.updates(.agent(agentID)) {
          await state.refresh(active: active, agentID: agentID, sessionID: sessionID)
        }
      }
  }

}

@MainActor
@Observable
private final class WorkSessionApprovalState {
  private(set) var openedNotification: String?
  private(set) var requests: [WorkSessionApproval] = []
  var selected: WorkSessionApproval?
  private(set) var busy = false
  private(set) var failure: String?

  func refresh(active: ActiveClient, agentID: String, sessionID: String?) async {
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

  func select(_ request: WorkSessionApproval) {
    failure = nil
    selected = request
  }

  func openNotification(_ notificationID: String) -> Bool? {
    guard openedNotification != notificationID else { return nil }
    openedNotification = notificationID
    guard let request = requests.first(where: { $0.wire.notificationID == notificationID }) else {
      return false
    }
    select(request)
    return true
  }

  func submit(
    _ answer: Chapchoo_Conversations_TypedAnswer, to request: WorkSessionApproval,
    active: ActiveClient, agentID: String, sessionID: String?
  ) async {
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
      await refresh(active: active, agentID: agentID, sessionID: sessionID)
    }
  }
}

struct WorkSessionLimitForm: View {
  let active: ActiveClient
  let agentID: String
  @State private var state = WorkSessionLimitState()

  var body: some View {
    @Bindable var state = state
    return Group {
      if let setting = state.setting {
        DisclosureGroup("Maximum Active Work Sessions") {
          VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
            TextField("Maximum Active Work Sessions", text: $state.value).keyboardType(.numberPad)
              .textFieldStyle(.roundedBorder)
            HStack {
              Button("Save") {
                if let limit = UInt32(state.value), limit > 0 {
                  Task { await state.save(limit, active: active, agentID: agentID) }
                }
              }
              .buttonStyle(.borderedProminent)
              .disabled(
                state.saving || (UInt32(state.value) ?? 0) == 0
                  || UInt32(state.value) == setting.limit)
              if !setting.isDefaultLimit {
                Button("Use Default") {
                  Task { await state.save(nil, active: active, agentID: agentID) }
                }
                .buttonStyle(.bordered)
                .disabled(state.saving)
              }
            }
            if let error = state.error { Text(error).font(.footnote).foregroundStyle(.secondary) }
          }
        }.padding(.vertical, ChapchooMetrics.mediumSpacing)
      }
    }
    .task(id: agentID) {
      await state.load(active: active, agentID: agentID)
    }
  }

}

@MainActor
@Observable
private final class WorkSessionLimitState {
  private(set) var setting: Chapchoo_Computers_WorkSessionLimitStatus?
  var value = ""
  private(set) var saving = false
  private(set) var error: String?

  func load(active: ActiveClient, agentID: String) async {
    var request = Chapchoo_Computers_AgentRequest()
    request.agentID = agentID
    if let current = try? await active.getWorkSessionLimit(request), !Task.isCancelled {
      setting = current
      value = String(current.limit)
    }
  }

  func save(_ limit: UInt32?, active: ActiveClient, agentID: String) async {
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
