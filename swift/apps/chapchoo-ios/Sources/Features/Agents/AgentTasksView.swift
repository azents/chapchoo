import Foundation
import GRPCCore
import Observation
import SwiftUI

enum AgentTaskChatReference {
  case conversation
  case discuss(id: String, title: String)
  case report(id: String)
  case history
}

@MainActor
@Observable
private final class AgentTasksModel {
  enum State {
    case loading
    case ready(Chapchoo_Computers_AgentTaskPage)
    case failed(String)
  }

  let active: ActiveClient
  let agent: ClientAgent
  private(set) var state = State.loading
  private(set) var appending = false
  private(set) var appendError: String?
  private var refreshPending = false

  init(active: ActiveClient, agent: ClientAgent) {
    self.active = active
    self.agent = agent
  }

  func load(append: Bool = false) async {
    if appending {
      if !append { refreshPending = true }
      return
    }
    appending = true
    await readPage(append: append)
    while refreshPending, !Task.isCancelled {
      refreshPending = false
      await readPage(append: false)
    }
    appending = false
  }

  private func readPage(append: Bool) async {
    var existing: Chapchoo_Computers_AgentTaskPage?
    if append, case .ready(let current) = state, current.hasNextCursor {
      existing = current
    }
    appendError = nil
    do {
      var request = Chapchoo_Computers_AgentTaskPageRequest()
      request.agentID = agent.id
      request.limit = 30
      if let existing { request.before = existing.nextCursor }
      var next = try await active.listTasks(request)
      try Task.checkCancellation()
      if let existing {
        next.tasks = existing.tasks + next.tasks
        next.attention = existing.attention
      }
      state = .ready(next)
    } catch is CancellationError {
      return
    } catch {
      if append {
        appendError = ClientModel.message(error)
      } else {
        state = .failed(ClientModel.message(error))
      }
    }
  }

  func observe() async {
    for await _ in active.changes.updates(.agent(agent.id)) {
      await load()
    }
  }
}

struct AgentTasksView: View {
  let openChat: (AgentTaskChatReference) -> Void
  @State private var model: AgentTasksModel
  @Environment(\.scenePhase) private var scene

  init(
    active: ActiveClient, agent: ClientAgent, openChat: @escaping (AgentTaskChatReference) -> Void
  ) {
    self.openChat = openChat
    _model = State(initialValue: AgentTasksModel(active: active, agent: agent))
  }

  var body: some View {
    ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
        switch model.state {
        case .loading:
          ProgressView().frame(maxWidth: .infinity)
        case .failed(let message):
          ChapchooNotice(message: message)
          Button("Try Again") { Task { await model.load() } }
        case .ready(let page):
          if page.attention == .approval {
            Button("Review approval in chat") { openChat(.conversation) }
          } else if page.attention == .connection {
            Button("Open chat to reconnect") { openChat(.conversation) }
          }
          if page.tasks.isEmpty { Text("No tasks yet").foregroundStyle(.secondary) }
          ForEach(page.tasks, id: \.taskID) { task in
            NavigationLink {
              AgentTaskDetailView(
                active: model.active, agent: model.agent, taskID: task.taskID, openChat: openChat)
            } label: {
              LabeledContent {
                VStack(alignment: .trailing) {
                  Text(taskState(task.state))
                  if task.hasDueAtMs { Text(taskDate(task.dueAtMs)).font(.caption) }
                  if task.hasResumeAtMs { Text(taskDate(task.resumeAtMs)).font(.caption) }
                }
              } label: {
                Text(task.title)
              }
              .frame(minHeight: ChapchooMetrics.touchTarget)
              .padding(.horizontal, ChapchooTheme.contentPadding)
              .chapchooCard()
            }
            .buttonStyle(.plain)
          }
          if let error = model.appendError { ChapchooNotice(message: error) }
          if page.hasNextCursor {
            Button("Show More") { Task { await model.load(append: true) } }
              .disabled(model.appending)
          }
        }
      }
    }
    .navigationTitle("Tasks")
    .task(id: scene) { if scene == .active { await model.load() } }
    .task { await model.observe() }
  }
}

@MainActor
@Observable
private final class AgentTaskDetailModel {
  struct Snapshot {
    let detail: Chapchoo_Computers_AgentTaskDetail
    var activity: Chapchoo_Computers_AgentTaskActivity
  }

  enum State {
    case loading
    case ready(Snapshot)
    case failed(String)
  }

  enum Edit {
    case pause, resume, complete, reopen, delete
  }

  let active: ActiveClient
  let agent: ClientAgent
  let taskID: String
  private(set) var state = State.loading
  private(set) var busy = false
  private(set) var error: String?
  var document: TaskDocument?
  private var loading = false
  private var refreshPending = false
  private var executionRequests: [String: String] = [:]

  struct TaskDocument: Identifiable {
    let field: Chapchoo_Computers_AgentTaskDocumentField
    let text: String
    let revision: Int64
    var id: Int { field.rawValue }
  }

  init(active: ActiveClient, agent: ClientAgent, taskID: String) {
    self.active = active
    self.agent = agent
    self.taskID = taskID
  }

  private var task: Chapchoo_Computers_AgentTaskRequest {
    var request = Chapchoo_Computers_AgentTaskRequest()
    request.agentID = agent.id
    request.taskID = taskID
    return request
  }

  private func activityRequest(before: String? = nil) -> Chapchoo_Computers_AgentTaskActivityRequest
  {
    var request = Chapchoo_Computers_AgentTaskActivityRequest()
    request.task = task
    request.limit = 5
    if let before { request.before = before }
    return request
  }

  func load() async {
    if loading || busy {
      refreshPending = true
      return
    }
    loading = true
    repeat {
      refreshPending = false
      await readSnapshot()
    } while refreshPending && !Task.isCancelled
    loading = false
  }

  private func readSnapshot() async {
    do {
      async let detail = active.getTask(task)
      async let activity = active.taskActivity(activityRequest())
      let snapshot = try await Snapshot(detail: detail, activity: activity)
      try Task.checkCancellation()
      guard snapshot.detail.hasSummary else { throw ClientFailure.invalidResponse }
      if document?.revision != snapshot.detail.summary.revision { document = nil }
      state = .ready(snapshot)
    } catch is CancellationError {
      return
    } catch {
      document = nil
      state = .failed(ClientModel.message(error))
    }
  }

  func observe() async {
    for await _ in active.changes.updates(.agent(agent.id)) {
      await load()
    }
  }

  func append() async {
    guard case .ready(var current) = state, current.activity.hasNextCursor else { return }
    _ = await perform {
      let next = try await active.taskActivity(activityRequest(before: current.activity.nextCursor))
      current.activity.executions.append(contentsOf: next.executions)
      if next.hasNextCursor {
        current.activity.nextCursor = next.nextCursor
      } else {
        current.activity.clearNextCursor()
      }
      state = .ready(current)
    }
  }

  func change(_ edit: Edit, revision: Int64) async -> Bool {
    await perform {
      var request = Chapchoo_Computers_AgentTaskChange()
      request.task = task
      request.expectedRevision = revision
      request.requestID = UUID().uuidString
      switch edit {
      case .pause: request.pause = Chapchoo_Computers_PauseAgentTask()
      case .resume: request.resume = .init()
      case .complete: request.complete = .init()
      case .reopen: request.reopen = .init()
      case .delete: request.confirmDelete = .init()
      }
      _ = try await active.changeTask(request)
      if edit != .delete { await load() }
    }
  }

  func execute(revision: Int64, stop: String? = nil) async {
    _ = await perform {
      var request = Chapchoo_Computers_AgentTaskExecutionCommand()
      request.task = task
      let key = stop ?? "run:\(revision)"
      let requestID = executionRequests[key] ?? UUID().uuidString
      executionRequests[key] = requestID
      request.requestID = requestID
      if let stop { request.stopRunID = stop } else { request.runOnceRevision = revision }
      do {
        _ = try await active.controlTaskExecution(request)
        executionRequests[key] = nil
        await load()
      } catch {
        if let status = error as? RPCError,
          [.invalidArgument, .notFound, .aborted, .failedPrecondition, .permissionDenied]
            .contains(status.code)
        {
          executionRequests[key] = nil
        }
        throw error
      }
    }
  }

  func read(_ field: Chapchoo_Computers_AgentTaskDocumentField, revision: Int64) async {
    _ = await perform {
      var bytes = Data()
      var total: Int?
      repeat {
        var request = Chapchoo_Computers_AgentTaskDocumentRequest()
        request.task = task
        request.field = field
        request.expectedRevision = revision
        request.offset = UInt32(bytes.count)
        let chunk = try await active.readTaskDocument(request)
        let length = Int(chunk.totalBytes)
        guard length <= 65_536, total == nil || total == length,
          bytes.count + chunk.bytes.count <= length, !chunk.bytes.isEmpty || bytes.count == length
        else { throw ClientFailure.invalidResponse }
        total = length
        bytes.append(chunk.bytes)
      } while bytes.count != total
      try Task.checkCancellation()
      guard let text = String(data: bytes, encoding: .utf8) else {
        throw ClientFailure.invalidResponse
      }
      document = TaskDocument(field: field, text: text, revision: revision)
    }
  }

  private func perform(_ effect: () async throws -> Void) async -> Bool {
    guard !busy, !loading else { return false }
    busy = true
    error = nil
    let succeeded: Bool
    do {
      try await effect()
      succeeded = true
    } catch is CancellationError {
      succeeded = false
    } catch {
      self.error = ClientModel.message(error)
      succeeded = false
    }
    busy = false
    if refreshPending, !Task.isCancelled { await load() }
    return succeeded
  }
}

private struct AgentTaskDetailView: View {
  let openChat: (AgentTaskChatReference) -> Void
  @State private var model: AgentTaskDetailModel
  private struct Confirmation {
    let edit: AgentTaskDetailModel.Edit
    let revision: Int64
  }

  @State private var confirmation: Confirmation?
  @Environment(\.dismiss) private var dismiss
  @Environment(\.scenePhase) private var scene

  init(
    active: ActiveClient, agent: ClientAgent, taskID: String,
    openChat: @escaping (AgentTaskChatReference) -> Void
  ) {
    self.openChat = openChat
    _model = State(initialValue: AgentTaskDetailModel(active: active, agent: agent, taskID: taskID))
  }

  var body: some View {
    @Bindable var model = model
    ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
        switch model.state {
        case .loading: ProgressView().frame(maxWidth: .infinity)
        case .failed(let message):
          ChapchooNotice(message: message)
          Button("Try Again") { Task { await model.load() } }
        case .ready(let snapshot):
          details(snapshot)
            .disabled(model.busy)
        }
        if let error = model.error { ChapchooNotice(message: error) }
      }
    }
    .navigationTitle("Task")
    .navigationBarTitleDisplayMode(.inline)
    .task(id: scene) { if scene == .active { await model.load() } }
    .task { await model.observe() }
    .sheet(item: $model.document) { document in
      NavigationStack {
        ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
          Text(taskMarkdown(document.text))
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .navigationTitle(document.field == .handover ? "Handover" : "Working Document")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { Button("Done") { model.document = nil } }
      }
      .chapchooSheet()
    }
  }

  private func details(_ snapshot: AgentTaskDetailModel.Snapshot) -> some View {
    let task = snapshot.detail.summary
    let activity = snapshot.activity
    return VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
      summary(snapshot.detail, activity: activity)
      controls(task, activity: activity)
      documents(snapshot.detail)
      schedules(activity.schedules)
      runs(task, activity: activity)
      Button("Delete Task", role: .destructive) {
        confirmation = Confirmation(edit: .delete, revision: task.revision)
      }
    }
    .confirmationDialog(
      confirmationTitle,
      isPresented: Binding(get: { confirmation != nil }, set: { if !$0 { confirmation = nil } }),
      titleVisibility: .visible
    ) {
      confirmAction(revision: task.revision)
    } message: {
      Text(confirmationMessage(revision: task.revision))
    }
  }

  @ViewBuilder
  private func summary(
    _ detail: Chapchoo_Computers_AgentTaskDetail, activity: Chapchoo_Computers_AgentTaskActivity
  ) -> some View {
    let task = detail.summary
    Text(task.title).font(.title2.weight(.semibold))
    Text(taskState(task.state)).font(.caption).foregroundStyle(.secondary)
    Text(detail.instruction).textSelection(.enabled)
    if task.hasDueAtMs { labeledTime("Due", task.dueAtMs) }
    if task.hasResumeAtMs { labeledTime("Resumes", task.resumeAtMs) }
    if activity.hasLastCheckedAtMs { labeledTime("Last checked", activity.lastCheckedAtMs) }
    if activity.hasReview, activity.review.outcome == .failed {
      Text("The latest review couldn’t run.").font(.footnote).foregroundStyle(.secondary)
    }
  }

  @ViewBuilder
  private func controls(
    _ task: Chapchoo_Computers_AgentTaskSummary, activity: Chapchoo_Computers_AgentTaskActivity
  ) -> some View {
    Button("Discuss in Chat") { openChat(.discuss(id: task.taskID, title: task.title)) }
      .buttonStyle(ChapchooActionStyle(palette: AgentColors(model.agent.palette)))
    if activity.canRunOnce {
      Button("Run Once") { Task { await model.execute(revision: task.revision) } }
    }
    switch task.state {
    case .active:
      Button("Pause") { Task { _ = await model.change(.pause, revision: task.revision) } }
      Button("Complete") { confirmation = Confirmation(edit: .complete, revision: task.revision) }
    case .paused:
      Button("Resume") { Task { _ = await model.change(.resume, revision: task.revision) } }
      Button("Complete") { confirmation = Confirmation(edit: .complete, revision: task.revision) }
    case .completed:
      Button("Reopen") { Task { _ = await model.change(.reopen, revision: task.revision) } }
    default: EmptyView()
    }
  }

  @ViewBuilder
  private func documents(_ detail: Chapchoo_Computers_AgentTaskDetail) -> some View {
    if detail.hasWorkingDocument_p {
      Button("Working Document") {
        Task { await model.read(.workingDocument, revision: detail.summary.revision) }
      }
    }
    if detail.hasHandover_p {
      Button("Handover") { Task { await model.read(.handover, revision: detail.summary.revision) } }
    }
  }

  @ViewBuilder
  private func schedules(_ schedules: [Chapchoo_Computers_AgentTaskSchedule]) -> some View {
    if !schedules.isEmpty {
      Text("Schedule").font(.headline)
      ForEach(schedules, id: \.scheduleID) { schedule in
        if schedule.hasNextAtMs {
          labeledTime("Next", schedule.nextAtMs, zone: schedule.timeZone)
        }
        if schedule.hasPendingAtMs {
          labeledTime("Pending", schedule.pendingAtMs, zone: schedule.timeZone)
        }
        if schedule.calendarNeedsResolution { Text("Choose a valid schedule time in chat.") }
      }
    }
  }

  @ViewBuilder
  private func runs(
    _ task: Chapchoo_Computers_AgentTaskSummary, activity: Chapchoo_Computers_AgentTaskActivity
  ) -> some View {
    HStack {
      Text("Recent Activity").font(.headline)
      Spacer()
      if activity.hasConversationID {
        Button("Full History") {
          openChat(.history)
        }
      }
    }
    if activity.executions.isEmpty { Text("No runs yet").font(.footnote) }
    ForEach(activity.executions, id: \.runID) { run in
      runRow(run, task: task, hasConversation: activity.hasConversationID)
    }
    if activity.hasNextCursor { Button("Show More") { Task { await model.append() } } }
  }

  private func runRow(
    _ run: Chapchoo_Computers_AgentTaskExecution, task: Chapchoo_Computers_AgentTaskSummary,
    hasConversation: Bool
  ) -> some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      labeledTime(runState(run.state), run.dueAtMs)
      if run.hasEvidence { Text(run.evidence).font(.footnote) }
      if run.state == .queued || run.state == .running {
        Button("Stop Run") {
          Task { await model.execute(revision: task.revision, stop: run.runID) }
        }
      }
      if run.hasReportMessageID, hasConversation {
        Button("Open Report") {
          openChat(.report(id: run.reportMessageID))
        }
      }
    }
  }

  private var confirmationTitle: LocalizedStringKey {
    confirmation?.edit == .delete ? "Delete Task?" : "Complete Task?"
  }

  private func confirmationMessage(revision: Int64) -> LocalizedStringKey {
    if confirmation?.revision != revision {
      return "This task changed. Review its current details before continuing."
    }
    if confirmation?.edit == .delete {
      return
        "The task, its documents and activity will be deleted. Queued and active runs stop. Existing chat messages stay in the conversation."
    }
    return "Completing this task stops its outstanding runs and future schedules."
  }

  @ViewBuilder
  private func confirmAction(revision: Int64) -> some View {
    if let confirmation, confirmation.revision == revision {
      let title: LocalizedStringKey =
        confirmation.edit == .delete ? "Delete Task" : "Complete Task"
      Button(title, role: .destructive) {
        Task { @MainActor in
          if await model.change(confirmation.edit, revision: confirmation.revision),
            confirmation.edit == .delete
          {
            dismiss()
          }
        }
      }
    }
  }

  private func labeledTime(
    _ title: LocalizedStringKey, _ milliseconds: Int64, zone: String? = nil
  ) -> some View {
    let formatted = taskDate(milliseconds, zone: zone)
    return LabeledContent(title) {
      Text(zone.map { "\(formatted) · \($0)" } ?? formatted)
    }
    .font(.footnote)
  }
}

private func taskDate(_ milliseconds: Int64, zone: String? = nil) -> String {
  let date = Date(timeIntervalSince1970: Double(milliseconds) / 1000)
  var format = Date.FormatStyle(date: .abbreviated, time: .shortened)
  if let zone, let timeZone = TimeZone(identifier: zone) { format.timeZone = timeZone }
  return date.formatted(format)
}

private func taskState(_ state: Chapchoo_Computers_AgentTaskState) -> String {
  switch state {
  case .active: String(localized: "Active")
  case .paused: String(localized: "Paused")
  case .completed: String(localized: "Completed")
  default: ""
  }
}

private func runState(_ state: Chapchoo_Computers_AgentTaskExecutionState) -> LocalizedStringKey {
  switch state {
  case .queued: "Queued"
  case .running: "Running"
  case .succeeded: "Succeeded"
  case .failed: "Failed"
  case .cancelled: "Stopped"
  case .skipped: "Skipped"
  default: "Run"
  }
}

private func taskMarkdown(_ text: String) -> AttributedString {
  do {
    return try AttributedString(
      markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))
  } catch {
    return AttributedString(text)
  }
}
