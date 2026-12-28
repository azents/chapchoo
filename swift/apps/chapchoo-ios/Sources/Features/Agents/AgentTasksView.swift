import Foundation
import GRPCCore
import Observation
import SwiftUI

enum AgentTaskChatReference {
  case conversation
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
    if case .ready(let current) = state { existing = current }
    appendError = nil
    do {
      var request = Chapchoo_Computers_AgentTaskPageRequest()
      request.agentID = agent.id
      request.limit = 30
      if append, let existing, existing.hasNextCursor { request.before = existing.nextCursor }
      var next = try await active.listTasks(request)
      try Task.checkCancellation()
      if append, let existing {
        next.attention = existing.attention
        let updated = Set(next.tasks.map(\.taskID))
        next.tasks = existing.tasks.filter { !updated.contains($0.taskID) } + next.tasks
      }
      if !append, let existing {
        while next.tasks.count < existing.tasks.count, next.hasNextCursor {
          request.before = next.nextCursor
          let more = try await active.listTasks(request)
          try Task.checkCancellation()
          let known = Set(next.tasks.map(\.taskID))
          next.tasks += more.tasks.filter { !known.contains($0.taskID) }
          if more.hasNextCursor, more.nextCursor != next.nextCursor {
            next.nextCursor = more.nextCursor
          } else {
            next.clearNextCursor()
          }
        }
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
    if case .loading = state { await load() }
    for await _ in active.changes.updates(.agent(agent.id), initial: false) {
      await load()
    }
  }
}

struct AgentTasksView: View {
  let openChat: (AgentTaskChatReference) -> Void
  let preview: Bool
  @State private var model: AgentTasksModel
  @State private var completed = false
  @Environment(\.scenePhase) private var scene

  init(
    active: ActiveClient, agent: ClientAgent, preview: Bool = false,
    openChat: @escaping (AgentTaskChatReference) -> Void
  ) {
    self.openChat = openChat
    self.preview = preview
    _model = State(initialValue: AgentTasksModel(active: active, agent: agent))
  }

  var body: some View {
    Group {
      if preview {
        content
      } else {
        ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) { content }
          .navigationTitle("Task List")
          .navigationBarTitleDisplayMode(.inline)
      }
    }
    .onChange(of: scene) { _, phase in
      if phase == .active { Task { await model.load() } }
    }
    .task { await model.observe() }
  }

  private var content: some View {
    VStack(alignment: .leading, spacing: 0) {
      switch model.state {
      case .loading: ProgressView().frame(maxWidth: .infinity)
      case .failed(let message):
        ChapchooRetryNotice(message: message) { Task { await model.load() } }
      case .ready(let page):
        rows(page)
      }
    }
  }

  @ViewBuilder
  private func rows(_ page: Chapchoo_Computers_AgentTaskPage) -> some View {
    let current = page.tasks.filter { $0.state != .completed }
    let past = page.tasks.filter { $0.state == .completed }
    let count = page.hasOpenCount ? Int(page.openCount) : current.count
    let pastCount = page.hasCompletedCount ? Int(page.completedCount) : past.count
    if preview {
      if page.tasks.isEmpty {
        Button {
          openChat(.conversation)
        } label: {
          heading(0, action: "Go to Chat")
        }.buttonStyle(.plain)
      } else {
        NavigationLink {
          AgentTasksView(active: model.active, agent: model.agent, openChat: openChat)
        } label: {
          heading(count, action: "View All")
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("agent-tasks")
      }
      Divider()
    }
    if page.tasks.isEmpty {
      Text("No tasks yet").font(.subheadline).foregroundStyle(ChapchooTheme.quiet).padding(.top, 12)
    }
    if !preview {
      if page.attention == .approval {
        Button("Review approval in chat", systemImage: "bubble.left") { openChat(.conversation) }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
      } else if page.attention == .connection {
        Button("Open chat to reconnect", systemImage: "bubble.left") { openChat(.conversation) }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
      }
    }
    ForEach(current.prefix(preview ? 2 : current.count), id: \.taskID) { task in row(task) }
    if !preview {
      if pastCount > 0 {
        Button {
          completed.toggle()
        } label: {
          Label(
            LocalizedStringKey("Completed tasks (\(pastCount))"),
            systemImage: completed ? "chevron.down" : "chevron.forward"
          )
          .font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
          .frame(minHeight: ChapchooMetrics.touchTarget)
        }.buttonStyle(.plain)
        if completed {
          ForEach(past, id: \.taskID) { task in row(task) }
        }
      }
      if let error = model.appendError {
        ChapchooRetryNotice(message: error) { Task { await model.load(append: true) } }
          .disabled(model.appending)
      } else if page.hasNextCursor {
        Button("Show More", systemImage: "chevron.down") { Task { await model.load(append: true) } }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary)).disabled(model.appending).frame(
            maxWidth: .infinity)
      }
    }
  }

  private func heading(_ count: Int, action: LocalizedStringKey) -> some View {
    HStack(spacing: 6) {
      Text("Task List").font(.subheadline.weight(.semibold)).foregroundStyle(ChapchooTheme.ink)
      if count > 0 { Text("\(count) tasks").font(.subheadline) }
      Spacer()
      Text(action).font(.footnote)
      Image(systemName: "chevron.forward").font(.caption)
    }.foregroundStyle(AgentColors(model.agent.palette).ink)
      .frame(minHeight: ChapchooMetrics.touchTarget).contentShape(.rect)
  }

  @ViewBuilder
  private func row(_ task: Chapchoo_Computers_AgentTaskSummary) -> some View {
    NavigationLink {
      AgentTaskDetailView(
        active: model.active, agent: model.agent, taskID: task.taskID, openChat: openChat)
    } label: {
      HStack(spacing: 8) {
        VStack(alignment: .leading, spacing: 3) {
          Text(task.title).font(.subheadline.weight(.semibold)).lineLimit(2)
          if task.hasSummary {
            Text(task.summary).font(.footnote).foregroundStyle(ChapchooTheme.quiet).lineLimit(1)
          }
        }
        Spacer(minLength: 0)
        Group {
          if task.running {
            Text("Running")
          } else if task.state == .paused {
            Label("Paused", systemImage: "pause.fill")
          } else if task.state == .completed {
            if task.hasCompletedAtMs {
              Text(taskDate(task.completedAtMs))
            } else {
              Text("Completed")
            }
          } else if task.hasNextAtMs {
            Text(taskDate(task.nextAtMs))
          } else if task.hasDueAtMs {
            Text(taskDate(task.dueAtMs))
          } else if task.hasLastCheckedAtMs {
            Text("Last checked · \(taskDate(task.lastCheckedAtMs))")
          }
        }.font(.caption).multilineTextAlignment(.trailing).foregroundStyle(ChapchooTheme.quiet)
        Image(systemName: "chevron.forward").font(.caption).foregroundStyle(ChapchooTheme.quiet)
      }.frame(minHeight: preview ? 46 : 52).padding(.vertical, 9).contentShape(.rect)
    }.buttonStyle(.plain)
    Divider()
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
  enum Failure {
    case action(String)
    case handover(String)
  }
  private(set) var failure: Failure?
  private(set) var document: TaskDocument?
  private(set) var handover: TaskDocument?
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
      let revision = snapshot.detail.summary.revision
      if handover?.revision != revision { handover = nil }
      if document?.revision != revision { document = nil }
      if snapshot.detail.hasWorkingDocument_p && document == nil {
        document = try await read(.workingDocument, revision: revision)
      }
      state = .ready(snapshot)
    } catch is CancellationError {
      return
    } catch {
      document = nil
      handover = nil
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

  func loadHandover(revision: Int64) async {
    _ = await perform(failure: Failure.handover) {
      handover = try await read(.handover, revision: revision)
    }
  }

  private func read(_ field: Chapchoo_Computers_AgentTaskDocumentField, revision: Int64)
    async throws -> TaskDocument
  {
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
    return TaskDocument(field: field, text: text, revision: revision)
  }

  private func perform(
    failure describe: (String) -> Failure = Failure.action, _ effect: () async throws -> Void
  ) async -> Bool {
    guard !busy, !loading else { return false }
    busy = true
    failure = nil
    let succeeded: Bool
    do {
      try await effect()
      succeeded = true
    } catch is CancellationError {
      succeeded = false
    } catch {
      failure = describe(ClientModel.message(error))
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

    ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      ChapchooStack(gap: .group) {
        switch model.state {
        case .loading: ProgressView().frame(maxWidth: .infinity)
        case .failed(let message):
          ChapchooRetryNotice(message: message) { Task { await model.load() } }
        case .ready(let snapshot):
          details(snapshot)
            .disabled(model.busy)
        }
        if case .action(let error) = model.failure { ChapchooNotice(message: error) }
      }
    }
    .navigationTitle("Task Details")
    .navigationBarTitleDisplayMode(.inline)
    .task(id: scene) { if scene == .active { await model.load() } }
    .task { await model.observe() }
  }

  @State private var expanded = false

  private func details(_ snapshot: AgentTaskDetailModel.Snapshot) -> some View {
    let task = snapshot.detail.summary
    let activity = snapshot.activity
    return ChapchooStack(gap: .group) {
      HStack(spacing: 12) {
        Text(task.title).font(.title3.weight(.semibold))
        Spacer()
        Menu {
          controls(task, activity: activity)
          Button("Delete Task", systemImage: "trash", role: .destructive) {
            confirmation = Confirmation(edit: .delete, revision: task.revision)
          }
        } label: {
          Image(systemName: "ellipsis").frame(width: 44, height: 44).contentShape(.rect)
        }.accessibilityLabel("More Actions")
      }
      if task.hasSummary { Text(task.summary).font(.subheadline).textSelection(.enabled) }
      if task.state == .paused || task.state == .completed {
        HStack {
          Text(taskState(task.state)).font(.subheadline)
          Spacer()
          if task.state == .paused {
            Button("Resume") { Task { _ = await model.change(.resume, revision: task.revision) } }
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          } else {
            Button("Reopen") { Task { _ = await model.change(.reopen, revision: task.revision) } }
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          }
        }.padding(ChapchooTheme.contentPadding).chapchooCard()
      }
      if task.hasDueAtMs { labeledTime("Due", task.dueAtMs) }
      if task.hasResumeAtMs { labeledTime("Resumes", task.resumeAtMs) }
      if activity.hasLastCheckedAtMs { labeledTime("Last checked", activity.lastCheckedAtMs) }
      if activity.hasReview, activity.review.outcome == .failed {
        Text("The latest review couldn’t run.").font(.footnote).foregroundStyle(.secondary)
      }
      ForEach(
        activity.executions.filter { $0.state == .queued || $0.state == .running }, id: \.runID
      ) { run in
        HStack {
          ProgressView()
          Text(runState(run.state))
          Spacer()
          Button("Stop Run", role: .destructive) {
            Task { await model.execute(revision: task.revision, stop: run.runID) }
          }.buttonStyle(ChapchooActionStyle(emphasis: .destructive))
        }.font(.subheadline).padding(ChapchooTheme.contentPadding).chapchooCard()
      }
      if let document = model.document {
        MarkdownContent(source: document.text).frame(maxWidth: .infinity, alignment: .leading)
      }
      schedules(activity.schedules)
      runs(task, activity: activity)
      if snapshot.detail.hasHandover_p {
        Button {
          expanded.toggle()
        } label: {
          Label(
            expanded ? String(localized: "Hide handover") : String(localized: "View handover"),
            systemImage: expanded ? "chevron.down" : "chevron.forward"
          )
          .font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
          .frame(minHeight: ChapchooMetrics.touchTarget)
        }.buttonStyle(.plain)
        if expanded {
          Group {
            if let handover = model.handover {
              MarkdownContent(source: handover.text).frame(maxWidth: .infinity, alignment: .leading)
            } else if case .handover(let error) = model.failure {
              ChapchooRetryNotice(message: error) {
                Task { await model.loadHandover(revision: task.revision) }
              }
            } else {
              ProgressView()
            }
          }.task(id: task.revision) {
            if model.handover == nil { await model.loadHandover(revision: task.revision) }
          }
        }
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
  private func controls(
    _ task: Chapchoo_Computers_AgentTaskSummary, activity: Chapchoo_Computers_AgentTaskActivity
  ) -> some View {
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
  private func schedules(_ schedules: [Chapchoo_Computers_AgentTaskSchedule]) -> some View {
    if !schedules.isEmpty {
      Text("Schedule").font(.headline)
      ForEach(schedules, id: \.scheduleID) { schedule in
        HStack(alignment: .top, spacing: 10) {
          Image(systemName: "calendar").foregroundStyle(ChapchooTheme.quiet)
          VStack(alignment: .leading, spacing: 3) {
            Text(
              schedule.hasTitle
                ? schedule.title
                : (schedule.fixedReminder
                  ? String(localized: "Reminder") : String(localized: "Scheduled run"))
            ).font(.subheadline.weight(.medium))
            Text(recurrence(schedule)).font(.footnote).foregroundStyle(ChapchooTheme.quiet)
          }
          Spacer()
          VStack(alignment: .trailing, spacing: 3) {
            if schedule.hasPendingAtMs {
              Text("Pending · \(taskDate(schedule.pendingAtMs,zone:schedule.timeZone))")
            }
            if schedule.hasNextAtMs { Text(taskDate(schedule.nextAtMs, zone: schedule.timeZone)) }
            Text(schedule.timeZone).font(.caption).foregroundStyle(ChapchooTheme.quiet)
          }.font(.footnote)
        }
        if schedule.calendarNeedsResolution { Text("Choose a valid schedule time in chat.") }
      }
    }
  }

  private func recurrence(_ schedule: Chapchoo_Computers_AgentTaskSchedule) -> LocalizedStringKey {
    switch schedule.recurrence {
    case .once: "Once"
    case .daily: "Daily"
    case .weekly: "Weekly"
    case .weekdays: "Weekdays"
    case .monthly: "Monthly"
    case .lastDayOfMonth: "Last day of the month"
    case .elapsedSeconds: "Every \(Int(schedule.elapsedSeconds)) seconds"
    default: "Schedule"
    }
  }

  @ViewBuilder
  private func runs(
    _ task: Chapchoo_Computers_AgentTaskSummary, activity: Chapchoo_Computers_AgentTaskActivity
  ) -> some View {
    HStack {
      Text("Activity").font(.headline)
      Spacer()
      if activity.hasConversationID {
        Button("Full History", systemImage: "clock.arrow.circlepath") { openChat(.history) }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
      }
    }
    if activity.executions.isEmpty { Text("No runs yet").font(.footnote) }
    ForEach(activity.executions, id: \.runID) { run in
      runRow(run, task: task, hasConversation: activity.hasConversationID)
    }
    if activity.hasNextCursor {
      Button("Show More", systemImage: "chevron.down") { Task { await model.append() } }
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary)).frame(maxWidth: .infinity)
    }
  }

  private func runRow(
    _ run: Chapchoo_Computers_AgentTaskExecution, task: Chapchoo_Computers_AgentTaskSummary,
    hasConversation: Bool
  ) -> some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      labeledTime(runState(run.state), run.hasFinishedAtMs ? run.finishedAtMs : run.admittedAtMs)
      if run.hasReportMessageID, hasConversation {
        Button {
          openChat(.report(id: run.reportMessageID))
        } label: {
          HStack {
            Text(run.hasEvidence ? run.evidence : String(localized: "Open Report"))
            Spacer()
            Image(systemName: "chevron.forward")
          }.font(.subheadline).frame(minHeight: ChapchooMetrics.touchTarget)
        }
      } else if run.hasEvidence {
        Text(run.evidence).font(.subheadline)
      }
      Divider()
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
