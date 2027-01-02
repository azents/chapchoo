import Foundation
import GRPCCore
import Observation
import SwiftUI

private typealias Session = Chapchoo_Computers_WorkSessionRow
private typealias TimelineItem = Chapchoo_Computers_WorkSessionTimelineItem

struct WorkSessionLinks: View {
  let active: ActiveClient
  let task: Chapchoo_Computers_AgentTaskRequest
  let agent: ClientAgent
  @State private var state = WorkSessionListState()

  var body: some View {
    Group {
      if let error = state.error {
        ChapchooRetryNotice(message: error) {
          Task { await state.retry(active: active, task: task) }
        }
      }
      if !state.sessions.isEmpty {
        HStack(spacing: ChapchooMetrics.smallSpacing) {
          Text("Work Sessions").font(.headline)
          Text(state.sessionCount, format: .number).font(.footnote).foregroundStyle(.secondary)
        }
        VStack(spacing: 0) {
          ForEach(state.sessions, id: \.sessionID) { session in
            if session.sessionID != state.sessions.first?.sessionID {
              Divider()
            }
            NavigationLink {
              WorkSessionView(active: active, task: task, session: session, agent: agent)
            } label: {
              HStack(spacing: ChapchooMetrics.mediumSpacing) {
                Image(.codexTemplateMark).resizable().scaledToFit().frame(width: 20, height: 20)
                  .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
                  Text(session.title).font(.subheadline.weight(.semibold))
                  HStack(spacing: ChapchooMetrics.smallSpacing) {
                    Text(verbatim: "Codex")
                    if session.hasReplaces { Text("Replacement") }
                  }
                  .font(.footnote)
                  .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Text(workSessionStatus(session)).font(.footnote).foregroundStyle(.secondary)
                Image(systemName: "chevron.forward").font(.caption).accessibilityHidden(true)
              }
              .padding(.horizontal, ChapchooTheme.contentPadding)
              .padding(.vertical, ChapchooMetrics.smallSpacing)
              .frame(minHeight: ChapchooMetrics.touchTarget)
              .contentShape(.rect)
            }
            .buttonStyle(.plain)
          }
        }
        .chapchooCard()
        if state.nextSessions != nil {
          Button("More Work Sessions") {
            Task { await state.refresh(active: active, task: task, more: .sessions) }
          }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          .disabled(state.paging)
        }
      }
      if !state.coordination.isEmpty {
        VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
          Text("Work Coordination").font(.headline)
          ForEach(state.coordination, id: \.eventID) { event in
            VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
              Text(workCoordinationLabel(event.kind)).font(.subheadline.weight(.semibold))
              Text(event.sessionTitle).font(.footnote).foregroundStyle(.secondary)
              HStack {
                Text(event.kind == "OWNER_INSTRUCTION" ? "You → Main Agent" : "Codex → Main Agent")
                Text(
                  Date(timeIntervalSince1970: Double(event.occurredAtMs) / 1000),
                  format: .dateTime.month().day().hour().minute()
                )
              }.font(.caption).foregroundStyle(.secondary)
            }
          }
          if state.nextCoordination != nil {
            Button("Earlier Work Coordination") {
              Task { await state.refresh(active: active, task: task, more: .coordination) }
            }
            .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
            .disabled(state.paging)
          }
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
  enum Section { case sessions, coordination }
  private(set) var sessions: [Session] = []
  private(set) var coordination: [Chapchoo_Computers_WorkSessionCoordinationEvent] = []
  private(set) var sessionCount = 0
  private(set) var nextSessions: String?
  private(set) var nextCoordination: String?
  private(set) var paging = false
  private(set) var error: String?
  private var refreshID = 0
  private var refreshing = false
  private var pendingRefresh = false
  private var failedPage: Section?

  func retry(active: ActiveClient, task: Chapchoo_Computers_AgentTaskRequest) async {
    await refresh(active: active, task: task, more: failedPage)
  }

  func refresh(
    active: ActiveClient, task: Chapchoo_Computers_AgentTaskRequest, more: Section? = nil
  ) async {
    guard !paging else {
      if more == nil { pendingRefresh = true }
      return
    }
    var input = Chapchoo_Computers_WorkSessionListRequest()
    input.agentID = task.agentID
    input.taskID = task.taskID
    switch more {
    case .sessions:
      guard let nextSessions else { return }
      input.sessionsBefore = nextSessions
    case .coordination:
      guard let nextCoordination else { return }
      input.coordinationBefore = nextCoordination
    case nil: break
    }
    if more != nil && refreshing { pendingRefresh = true }
    paging = more != nil
    refreshing = more == nil
    refreshID += 1
    let request = refreshID
    defer {
      if request == refreshID { refreshing = false }
      if more != nil {
        paging = false
        if pendingRefresh {
          pendingRefresh = false
          Task { await refresh(active: active, task: task) }
        }
      }
    }
    do {
      let result = try await active.listWorkSessions(input)
      guard !Task.isCancelled, request == refreshID else { return }
      var sessionCursor = result.hasNextSessionsBefore ? result.nextSessionsBefore : nil
      let coordinationCursor =
        result.hasNextCoordinationBefore ? result.nextCoordinationBefore : nil
      switch more {
      case .sessions:
        let ids = Set(sessions.map(\.sessionID))
        sessions += result.sessions.filter { !ids.contains($0.sessionID) }
        nextSessions = sessionCursor
      case .coordination:
        let ids = Set(coordination.map(\.eventID))
        coordination += result.coordination.filter { !ids.contains($0.eventID) }
        nextCoordination = coordinationCursor
      case nil:
        var refreshed = result.sessions
        var sessionIDs = Set(refreshed.map(\.sessionID))
        var cursors = Set<String>()
        if let oldest = sessions.last?.sessionID {
          while let cursor = sessionCursor, !sessionIDs.contains(oldest) {
            guard cursors.insert(cursor).inserted else { throw ClientFailure.invalidResponse }
            input.sessionsBefore = cursor
            let page = try await active.listWorkSessions(input)
            guard !Task.isCancelled, request == refreshID else { return }
            refreshed += page.sessions.filter { sessionIDs.insert($0.sessionID).inserted }
            sessionCursor = page.hasNextSessionsBefore ? page.nextSessionsBefore : nil
          }
        }
        let eventIDs = Set(result.coordination.map(\.eventID))
        let retainedCoordination =
          coordination.contains { eventIDs.contains($0.eventID) }
          ? coordination.filter { !eventIDs.contains($0.eventID) } : []
        nextSessions = sessionCursor
        if retainedCoordination.isEmpty { nextCoordination = coordinationCursor }
        sessions = refreshed
        coordination = result.coordination + retainedCoordination
      }
      sessionCount = max(Int(result.sessionCount), sessions.count)
      if more != nil || failedPage == nil {
        failedPage = nil
        error = nil
      }
    } catch {
      guard !Task.isCancelled, request == refreshID else { return }
      if (error as? RPCError)?.code == .unimplemented {
        sessions = []
        coordination = []
        sessionCount = 0
        nextSessions = nil
        nextCoordination = nil
        failedPage = nil
        self.error = nil
      } else {
        failedPage = more
        self.error = ClientModel.message(error)
      }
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
  let agent: ClientAgent
  @State private var state: WorkSessionState
  @Environment(\.dismiss) private var dismiss
  @State private var transcript = TranscriptScroll()
  @State private var visibleHead: Int64?
  @State private var scrollIdle = true
  @State private var resendConfirmation: TimelineItem?

  init(
    active: ActiveClient, task: Chapchoo_Computers_AgentTaskRequest, session: Session,
    agent: ClientAgent
  ) {
    self.active = active
    self.task = task
    self.session = session
    self.agent = agent
    _state = State(initialValue: WorkSessionState(active: active, task: task, session: session))
  }

  var body: some View {
    @Bindable var state = state
    let current = state.current ?? session
    let canSend =
      current.canInstruct && !state.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    let showStop = current.canStop && !canSend
    let livePlan =
      current.state == "RUNNING"
      ? state.items.last(where: { item in
        item.kind == "PLAN" && item.fields.contains { $0.name == "TOOL_OUTPUT" }
      }) : nil
    let timeline = state.items.filter { $0.ordinal != livePlan?.ordinal }
    let earlier =
      scrollIdle && !state.reading && visibleHead == state.nextBefore ? visibleHead : nil
    return ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      ChapchooStack(gap: .group) {
        if !state.loaded && state.error == nil {
          ProgressView().frame(maxWidth: .infinity)
        }
        if let error = state.error {
          ChapchooRetryNotice(message: error) { Task { await state.retryRead() } }
        }
        VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
          if let cursor = state.nextBefore, state.error == nil {
            Color.clear.frame(height: 1)
              .accessibilityHidden(true)
              .onScrollVisibilityChange { visible in
                if visible {
                  visibleHead = cursor
                } else if visibleHead == cursor {
                  visibleHead = nil
                }
              }
              .id("head-\(cursor)")
          }
          ForEach(timeline, id: \.ordinal) { item in
            VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
              WorkSessionEvent(item: item, agent: agent)
              if item.hasResendInstructionID {
                Button("Resend Instruction") { resendConfirmation = item }
                  .buttonStyle(.bordered)
                  .disabled(state.performing)
              }
            }
            .id(String(item.ordinal))
          }
        }
        .scrollTargetLayout()
        if let reason = workSessionTerminalReason(current.state) {
          Text(reason).font(.subheadline).foregroundStyle(.secondary)
        }
      }
    }
    .transcriptScroll(
      $transcript, latest: timeline.last.map { String($0.ordinal) }, tolerance: 1
    )
    .onScrollPhaseChange { _, phase in scrollIdle = phase == .idle }
    .onChange(of: earlier) { _, cursor in
      if let cursor, state.error == nil { Task { await state.read(before: cursor) } }
    }
    .scrollDismissesKeyboard(.interactively)
    .safeAreaInset(edge: .top) {
      HStack(spacing: ChapchooMetrics.smallSpacing) {
        Text(verbatim: "Codex")
        Text(workSessionStatus(current))
        Spacer()
        Text(active.isMac ? "Paired Mac" : "Agent Computer")
      }
      .font(.footnote).foregroundStyle(.secondary)
      .padding(.horizontal, ChapchooTheme.contentPadding)
      .padding(.vertical, ChapchooMetrics.smallSpacing)
      .background(.bar)
    }
    .safeAreaInset(edge: .bottom) {
      if current.canInstruct || current.canStop {
        VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
          if let livePlan { WorkSessionEvent(item: livePlan, agent: agent) }
          HStack(alignment: .bottom, spacing: ChapchooMetrics.mediumSpacing) {
            if current.canInstruct {
              TextField(
                ["FAILED", "FINISHED", "STOPPED"].contains(current.state)
                  ? "Message Codex to Resume" : "Message Codex",
                text: $state.draft, axis: .vertical
              )
              .textFieldStyle(.roundedBorder).lineLimit(1...4)
            } else {
              Spacer()
            }
            Button {
              if canSend {
                Task { await state.send() }
              } else {
                Task { await state.stop() }
              }
            } label: {
              Image(systemName: showStop ? "stop.fill" : "arrow.up")
                .frame(
                  minWidth: ChapchooMetrics.touchTarget, minHeight: ChapchooMetrics.touchTarget)
            }
            .accessibilityLabel(showStop ? "Stop Work Session" : "Send")
            .buttonStyle(.borderedProminent)
            .disabled(state.performing || (!showStop && !canSend))
          }
        }
        .padding(ChapchooTheme.contentPadding)
        .background(.bar)
      }
    }
    .navigationTitle(session.title)
    .navigationBarTitleDisplayMode(.inline)
    .onChange(of: state.unsupported) { _, unsupported in
      if unsupported { dismiss() }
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
  private(set) var unsupported = false
  private var retryCursor: Int64?
  private(set) var reading = false
  private var refreshNeeded = false
  private(set) var error: String?
  var draft = ""
  private var request: (id: String, text: String)?
  private(set) var performing = false
  private var resendRequests: [String: String] = [:]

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
      var refreshed = Set<Int64>()
      var olderWindowFailure: String?
      func merge(_ page: Chapchoo_Computers_WorkSessionTimeline) {
        for item in page.items {
          refreshed.insert(item.ordinal)
          merged[item.ordinal] = item
        }
      }
      merge(page)
      if before == nil, let latest = items.last?.ordinal {
        var gap = page.hasNextBefore ? page.nextBefore : nil
        while let cursor = gap, cursor - 1 > latest {
          query.before = cursor
          let earlier = try await active.workSessionHistory(query)
          try Task.checkCancellation()
          merge(earlier)
          guard !earlier.hasNextBefore || earlier.nextBefore < cursor else {
            throw ClientFailure.invalidResponse
          }
          gap = earlier.hasNextBefore ? earlier.nextBefore : nil
        }
        let latestPlan = items.last { item in
          item.kind == "PLAN" && item.fields.contains { $0.name == "TOOL_OUTPUT" }
        }?.ordinal
        for item in items.reversed()
        where !refreshed.contains(item.ordinal)
          && (item.ordinal == latestPlan || recordCanChange(item))
        {
          query.before = item.ordinal + 1
          do {
            let updated = try await active.workSessionHistory(query)
            try Task.checkCancellation()
            merge(updated)
          } catch is CancellationError {
            return
          } catch {
            // Keep the latest page and the older record's last complete body.
            guard !Task.isCancelled else { return }
            olderWindowFailure = ClientModel.message(error)
            break
          }
        }
      }
      if page.hasSession { current = page.session }
      items = merged.values.sorted { $0.ordinal < $1.ordinal }
      if !loaded || before != nil { nextBefore = page.hasNextBefore ? page.nextBefore : nil }
      loaded = true
      error = olderWindowFailure
      retryCursor = nil
    } catch is CancellationError {
      return
    } catch let failure as RPCError where failure.code == .unimplemented {
      unsupported = true
    } catch {
      self.error = ClientModel.message(error)
      retryCursor = before
    }
  }

  func retryRead() async {
    await read(before: retryCursor)
  }

  private func recordCanChange(_ item: TimelineItem) -> Bool {
    if ["PENDING", "POSSIBLE", "UNCERTAIN"].contains(item.instructionState) { return true }
    // A previously stored assistant message may lack a completion marker.
    guard let status = item.fields.first(where: { $0.name == "STATUS" }) else {
      return item.kind == "ASSISTANT"
    }
    let value = String(decoding: status.body, as: UTF8.self).trimmingCharacters(
      in: .whitespacesAndNewlines)
    return ["\"in_progress\"", "\"inProgress\"", "\"pending\""].contains(value)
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

  func stop() async {
    guard !performing, (current ?? session).canStop else { return }
    performing = true
    defer { performing = false }
    var input = Chapchoo_Computers_WorkSessionOwnerStop()
    input.scope = scope
    let latest = current ?? session
    if latest.hasGeneration { input.generation = latest.generation }
    do {
      try await active.stopWorkSession(input)
      await read()
    } catch {
      self.error = ClientModel.message(error)
    }
  }
}

struct WorkSessionEvent: View {
  let item: Chapchoo_Computers_WorkSessionTimelineItem
  let agent: ClientAgent
  private struct TextPart: Decodable { let text: String }
  private struct Command: Decodable {
    let command: String
    let cwd: String?
  }
  private struct CommandResult: Decodable {
    let aggregatedOutput: String?
    let exitCode: Int?
  }
  private struct FileChange: Decodable {
    let path: String
    let diff: String
  }
  private struct PlanStep: Decodable {
    enum Status: String, Decodable { case pending, inProgress, completed }
    let step: String
    let status: Status
  }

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
    let owner = item.kind == "OWNER"
    let assignment = item.kind == "ASSIGNMENT" || item.kind == "AGENT"
    if tool || !message.isEmpty {
      VStack(alignment: owner ? .trailing : .leading, spacing: ChapchooMetrics.smallSpacing) {
        if item.kind == "PLAN" {
          plan
        } else if tool {
          DisclosureGroup(
            field("TITLE").isEmpty ? String(localized: "Codex Activity") : field("TITLE")
          ) {
            output
          }
          .padding(ChapchooTheme.contentPadding)
          .chapchooCard()
        } else {
          HStack(spacing: ChapchooMetrics.smallSpacing) {
            if assignment {
              AgentMascot(assetKey: agent.mascot, size: 24)
              Text(agent.name).font(.caption.weight(.semibold))
              Text("Assignment").font(.caption).foregroundStyle(.secondary)
            } else if owner {
              Text("You").font(.caption).foregroundStyle(.secondary)
            } else {
              Text("Codex").font(.caption.weight(.semibold))
            }
            if item.hasInstructionState {
              Text(workSessionStatus(item.instructionState)).font(.caption).foregroundStyle(
                .secondary)
            }
          }
          if !message.isEmpty {
            MessageBody(text: message, fromUser: owner)
          }
        }
      }
      .frame(maxWidth: .infinity, alignment: owner ? .trailing : .leading)
    }
  }

  @ViewBuilder
  private var plan: some View {
    if let steps = decoded([PlanStep].self, from: "TOOL_OUTPUT"), !steps.isEmpty {
      let completed = steps.filter { $0.status == .completed }.count
      DisclosureGroup {
        ForEach(Array(steps.enumerated()), id: \.offset) { _, entry in
          Label {
            Text(verbatim: entry.step)
          } icon: {
            switch entry.status {
            case .pending: Image(systemName: "circle").accessibilityLabel("Pending")
            case .inProgress: Image(systemName: "circle.inset.filled").accessibilityLabel("Running")
            case .completed: Image(systemName: "checkmark.circle").accessibilityLabel("Completed")
            }
          }.font(.footnote)
        }
      } label: {
        HStack {
          Text("Plan")
          Spacer()
          Text(verbatim: "\(completed)/\(steps.count)").foregroundStyle(.secondary)
        }
      }.padding(ChapchooTheme.contentPadding).chapchooCard()
    } else if !message.isEmpty {
      DisclosureGroup("Plan") {
        MarkdownContent(source: message)
      }.padding(ChapchooTheme.contentPadding).chapchooCard()
    }
  }

  @ViewBuilder
  private var output: some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      if let execution = decoded(Command.self, from: "TOOL_INPUT") {
        if let cwd = execution.cwd {
          Text(verbatim: cwd).foregroundStyle(.secondary)
        }
        Text(verbatim: execution.command)
        if let result = decoded(CommandResult.self, from: "TOOL_OUTPUT") {
          if let output = result.aggregatedOutput, !output.isEmpty { Text(verbatim: output) }
          if let exitCode = result.exitCode { Text("Exit Code \(exitCode)") }
        }
      } else if let patches = decoded([FileChange].self, from: "TOOL_INPUT"), !patches.isEmpty {
        ForEach(Array(patches.enumerated()), id: \.offset) { _, patch in
          let lines = patch.diff.split(separator: "\n")
          let additions = lines.filter { $0.hasPrefix("+") && !$0.hasPrefix("+++") }.count
          let removals = lines.filter { $0.hasPrefix("-") && !$0.hasPrefix("---") }.count
          Text(verbatim: "\(patch.path) · +\(additions) −\(removals)").fontWeight(.semibold)
          Text(verbatim: patch.diff)
        }
      } else {
        Text(
          verbatim: ["TOOL_OUTPUT", "LOCATIONS", "DESCRIPTION"].map(field).first {
            !$0.isEmpty
          } ?? message)
      }
    }.font(.footnote.monospaced()).textSelection(.enabled)
  }

  private func decoded<T: Decodable>(_ type: T.Type, from name: String) -> T? {
    try? JSONDecoder().decode(type, from: Data(field(name).utf8))
  }

  private func field(_ name: String) -> String {
    let data = item.fields.first { $0.name == name }?.body ?? Data()
    return String(decoding: data, as: UTF8.self)
  }
}

private func workSessionStatus(_ session: Session) -> LocalizedStringKey {
  if session.awaitingApproval { return "Waiting for Approval" }
  if session.state == "QUEUED" {
    switch session.queueReason {
    case "CAPACITY": return "Waiting for a Free Slot"
    case "TASK_PAUSED": return "Task Paused"
    case "WAITING_TO_START": return "Waiting to Start"
    default: break
    }
  }
  return workSessionStatus(session.state)
}

private func workSessionTerminalReason(_ state: String) -> LocalizedStringKey? {
  switch state {
  case "FAILED": "Codex ended before completing this session."
  case "INTERRUPTED": "The worker stopped before its result could be confirmed."
  case "UNCERTAIN": "This session’s outcome is unconfirmed."
  default: nil
  }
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

  @State private var retry = 0

  private struct Lookup: Equatable {
    let agentID: String
    let sessionID: String?
    let notificationID: String?
    let retry: Int
  }

  var body: some View {
    @Bindable var state = state
    return content(state.requests, state.select)
      .safeAreaInset(edge: .top) {
        if let error = state.lookupFailure {
          ChapchooRetryNotice(message: error) { retry += 1 }
            .padding(.horizontal, ChapchooTheme.contentPadding)
        }
      }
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
      .task(
        id: Lookup(
          agentID: agentID, sessionID: sessionID, notificationID: notificationID, retry: retry
        )
      ) {
        await refresh()
        for await _ in active.changes.updates(.agent(agentID)) {
          await refresh()
        }
      }
  }

  private func refresh() async {
    do {
      try await state.refresh(
        active: active, agentID: agentID, sessionID: sessionID, notificationID: notificationID)
      if let notificationID, let resolved = try state.openNotification(notificationID) {
        notificationResolved?(resolved)
      }
      state.lookupFailure = nil
    } catch {
      if !Task.isCancelled { state.lookupFailure = ClientModel.message(error) }
    }
  }
}

@MainActor
@Observable
private final class WorkSessionApprovalState {
  private var openedNotification: String?
  private var unavailableNotifications: Set<String> = []
  private(set) var requests: [WorkSessionApproval] = []
  var selected: WorkSessionApproval?
  var lookupFailure: String?
  private(set) var busy = false
  private(set) var failure: String?

  func refresh(
    active: ActiveClient, agentID: String, sessionID: String?, notificationID: String? = nil
  ) async throws {
    var input = Chapchoo_Computers_WorkSessionApprovalQuery()
    input.agentID = agentID
    if let sessionID { input.sessionID = sessionID }
    var pending: [Chapchoo_Computers_WorkSessionLiveApproval] = []
    while true {
      let page = try await active.workSessionApprovals(input)
      try Task.checkCancellation()
      pending.append(contentsOf: page.requests)
      guard page.hasNextAfter else { break }
      guard !input.hasAfter || input.after != page.nextAfter else {
        throw ClientFailure.invalidResponse
      }
      input.after = page.nextAfter
    }
    if let notificationID, !pending.contains(where: { $0.notificationID == notificationID }) {
      input.clearAfter()
      input.notificationID = notificationID
      let exact = try await active.workSessionApprovals(input)
      try Task.checkCancellation()
      pending.append(contentsOf: exact.requests)
    }
    var unavailable: Set<String> = []
    requests = pending.compactMap { request in
      guard sessionID == nil || request.scope.sessionID == sessionID else { return nil }
      guard
        let content = try? decodeLiveQuestion(request.kind, bytes: request.question, session: nil)
      else {
        unavailable.insert(request.notificationID)
        return nil
      }
      return WorkSessionApproval(
        wire: request,
        question: LiveChatQuestion(
          token: request.responder, content: content, target: .init(), conversationID: ""))
    }
    unavailableNotifications = unavailable
  }

  func select(_ request: WorkSessionApproval) {
    failure = nil
    selected = request
  }

  func openNotification(_ notificationID: String) throws -> Bool? {
    guard openedNotification != notificationID else { return nil }
    guard !unavailableNotifications.contains(notificationID) else {
      throw ClientFailure.invalidResponse
    }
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
      try? await refresh(active: active, agentID: agentID, sessionID: sessionID)
    }
  }
}

struct StopAllAgentWorkButton: View {
  let active: ActiveClient
  let agentID: String
  @State private var state = StopAllAgentWorkState()

  var body: some View {
    StopAllAgentWorkControl(
      availability: state.availability, stopping: state.stopping, error: state.error,
      retry: { Task { await state.loadAvailability(active: active, agentID: agentID) } },
      stop: { Task { await state.stop(active: active, agentID: agentID) } }
    )
    .task(id: agentID) {
      await state.loadAvailability(active: active, agentID: agentID)
    }
  }
}

private struct StopAllAgentWorkControl: View {
  let availability: StopAllAgentWorkState.Availability
  let stopping: Bool
  let error: String?
  let retry: () -> Void
  let stop: () -> Void
  @State private var confirming = false

  var body: some View {
    Group {
      switch availability {
      case .loading, .unsupported:
        EmptyView()
      case .available:
        Button("Stop All Work", systemImage: "stop.circle") { confirming = true }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          .disabled(stopping)
        if let error { ChapchooNotice(message: error) }
      case .failed(let message):
        VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
          Text("Stop All Work").font(.subheadline.weight(.semibold))
          ChapchooRetryNotice(message: message, retry: retry)
        }
      }
    }
    .confirmationDialog(
      "Stop the main conversation and active work sessions?",
      isPresented: $confirming, titleVisibility: .visible
    ) {
      Button("Stop All Work", role: .destructive, action: stop)
    }
  }
}

@MainActor
@Observable
private final class StopAllAgentWorkState {
  enum Availability {
    case loading
    case unsupported
    case available
    case failed(String)
  }

  private(set) var availability: Availability = .loading
  private(set) var stopping = false
  private(set) var error: String?
  private var requestID: String?

  func loadAvailability(active: ActiveClient, agentID: String) async {
    availability = .loading
    var request = Chapchoo_Computers_AgentRequest()
    request.agentID = agentID
    do {
      let setting = try await active.getWorkSessionLimit(request)
      try Task.checkCancellation()
      availability = setting.limit > 0 ? .available : .unsupported
    } catch let failure as RPCError where failure.code == .unimplemented {
      if !Task.isCancelled { availability = .unsupported }
    } catch {
      if !Task.isCancelled { availability = .failed(ClientModel.message(error)) }
    }
  }

  func stop(active: ActiveClient, agentID: String) async {
    guard !stopping else { return }
    let id = requestID ?? UUID().uuidString
    requestID = id
    stopping = true
    error = nil
    defer { stopping = false }
    var request = Chapchoo_Conversations_OwnerAllStopRequest()
    request.agentID = agentID
    request.requestID = id
    do {
      try await active.stopAllAgentWork(request)
      try Task.checkCancellation()
      requestID = nil
    } catch {
      if !Task.isCancelled { self.error = ClientModel.message(error) }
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
      } else if let error = state.error {
        ChapchooRetryNotice(message: error) {
          Task { await state.load(active: active, agentID: agentID) }
        }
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
    error = nil
    var request = Chapchoo_Computers_AgentRequest()
    request.agentID = agentID
    do {
      let current = try await active.getWorkSessionLimit(request)
      try Task.checkCancellation()
      setting = current
      value = String(current.limit)
    } catch is CancellationError {
      return
    } catch let failure as RPCError where failure.code == .unimplemented {
      setting = nil
    } catch {
      self.error = ClientModel.message(error)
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
