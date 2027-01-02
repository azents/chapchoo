import Observation
import SwiftUI

@MainActor
@Observable
private final class WorkHistoryModel {
  enum LoadState {
    case loading
    case ready
    case failed(String)
  }

  enum DetailState {
    case loading
    case ready([AgentWorkField])
    case failed(String)
  }

  enum PreviewState {
    case loading
    case ready(WorkRecordPresentation)
    case failed
  }

  let snapshot: ChatSnapshot
  private let active: ActiveClient
  private let pageSize: UInt32
  private(set) var records: [AgentWorkRecord] = []
  private(set) var state = LoadState.loading
  private(set) var summaries: [AgentWorkRecord.ID: PreviewState] = [:]
  private(set) var details: [AgentWorkRecord.ID: DetailState] = [:]
  private(set) var hasOlder = true
  private var reading = false
  private var refreshPending = false
  private var olderPending = false

  init(active: ActiveClient, snapshot: ChatSnapshot, pageSize: UInt32 = 25) {
    self.active = active
    self.snapshot = snapshot
    self.pageSize = pageSize
  }

  func observe() async {
    for await _ in active.changes.updates(.agent(snapshot.record.agent.id)) {
      await drain(refresh: true)
    }
  }

  private var failedHead = true

  func loadOlder() async {
    await drain(refresh: false)
  }

  func retry() async {
    state = .loading
    await drain(refresh: failedHead)
  }

  private func drain(refresh: Bool) async {
    if refresh { refreshPending = true } else { olderPending = true }
    guard !reading else { return }
    reading = true
    defer { reading = false }
    while !Task.isCancelled && (refreshPending || olderPending) {
      let head = refreshPending
      if head {
        refreshPending = false
      } else {
        olderPending = false
        guard hasOlder else { continue }
        state = .loading
      }
      do {
        let cursor = head ? nil : records.last?.metadata.anchor
        let page = try await active.workRecords(snapshot, before: cursor, limit: pageSize)
        try Task.checkCancellation()
        if head {
          reconcile(page)
        } else {
          let previous = Set(records.map(\.id))
          let additions = page.filter { !previous.contains($0.id) }
          guard page.isEmpty || !additions.isEmpty else { throw ClientFailure.invalidResponse }
          records.append(contentsOf: additions)
          hasOlder = page.count == pageSize
        }
        state = .ready
      } catch {
        if !Task.isCancelled {
          failedHead = head
          state = .failed(ClientModel.message(error))
        }
      }
    }
  }

  private func reconcile(_ head: [AgentWorkRecord]) {
    let identifiers = Set(head.map(\.id))
    let overlap = records.contains(where: { identifiers.contains($0.id) })
    for record in head
    where records.first(where: { $0.id == record.id })?.metadata != record.metadata {
      summaries[record.id] = nil
      details[record.id] = nil
    }
    if overlap {
      records = head + records.filter { !identifiers.contains($0.id) }
    } else {
      records = head
      hasOlder = head.count == pageSize
    }
  }

  func summarize(_ record: AgentWorkRecord) async {
    if case .ready = summaries[record.id] { return }
    summaries[record.id] = .loading
    do {
      let fields = try await active.workRecordFields(record, in: snapshot, preview: true)
      try Task.checkCancellation()
      guard records.contains(where: { $0.metadata == record.metadata }) else { return }
      summaries[record.id] = .ready(
        WorkRecordPresentation(record, fields: fields.fields, hasDetails: fields.hasDetails))
    } catch is CancellationError {
      return
    } catch {
      if !Task.isCancelled { summaries[record.id] = .failed }
    }
  }

  func read(_ record: AgentWorkRecord) async {
    if case .ready = details[record.id] { return }
    details[record.id] = .loading
    do {
      let result = try await active.workRecordFields(record, in: snapshot)
      try Task.checkCancellation()
      guard records.contains(where: { $0.metadata == record.metadata }) else { return }
      details[record.id] = .ready(result.fields)
    } catch is CancellationError {
      return
    } catch {
      if !Task.isCancelled { details[record.id] = .failed(ClientModel.message(error)) }
    }
  }
}

struct ChatWorkView: View {
  private enum Editor: Identifiable, Hashable {
    case details
    case settings(ChatSettingsView.Page)

    var id: Self { self }
  }

  let active: ActiveClient
  let snapshot: ChatSnapshot
  let didEdit: () -> Void
  let stop: (() -> Void)?
  let openTaskChat: (AgentTaskChatReference) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var editor: Editor?
  @State private var preview: WorkHistoryModel
  @State private var computerAction: Chapchoo_Computers_Action?
  @State private var changingComputer = false
  @State private var computerError: String?

  init(
    active: ActiveClient, snapshot: ChatSnapshot, stop: (() -> Void)?,
    openTaskChat: @escaping (AgentTaskChatReference) -> Void, didEdit: @escaping () -> Void
  ) {
    self.active = active
    self.snapshot = snapshot
    self.stop = stop
    self.openTaskChat = openTaskChat
    self.didEdit = didEdit
    _preview = State(
      initialValue: WorkHistoryModel(active: active, snapshot: snapshot))
  }

  var body: some View {
    NavigationStack {
      ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
        ChapchooStack(gap: .section) {
          Button {
            editor = .details
          } label: {
            HStack(spacing: 12) {
              AgentMascot(assetKey: snapshot.record.agent.mascot, size: 46)
              VStack(alignment: .leading, spacing: 4) {
                Text(snapshot.record.agent.name).font(.headline)
                Text("Agent Details").font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
              }
              Spacer()
              Image(systemName: "chevron.right").font(.subheadline)
            }
            .contentShape(.rect)
          }
          .buttonStyle(.plain)
          .accessibilityIdentifier("work-agent-details")
          AgentTasksView(active: active, agent: snapshot.record.agent, preview: true) { reference in
            openTaskChat(reference)
            dismiss()
          }
          StopAllAgentWorkButton(active: active, agentID: snapshot.record.agent.id)
            .id(snapshot.record.agent.id)
          if !active.isMac {
            ComputerOverview(computer: snapshot.record.computer, busy: changingComputer) {
              computerAction = $0
            }
          }
          if let computerError { ChapchooNotice(message: computerError) }
          if case .issue(let label) = snapshot.activityPresentation {
            ChapchooNotice(message: label)
          }
          Divider()
          VStack(spacing: 0) {
            settingsRow(.model)
            Divider()
            settingsRow(.permission)
            Divider()
            if !active.isMac {
              settingsRow(.runtime)
              Divider()
            }
            settingsRow(.prompt)
          }
          .chapchooCard(fill: ChapchooTheme.surfaceWarm, radius: ChapchooMetrics.controlRadius)

          ChapchooStack(gap: .group) {
            Text("\(snapshot.record.agent.name) · Codex")
              .font(.caption).foregroundStyle(AgentColors(snapshot.record.agent.palette).ink)
            Text("Agent Work").font(.title2.weight(.semibold))
            if snapshot.conversation.hasWork {
              let work = snapshot.conversation.work
              Text(work.title).font(.headline)
              ForEach(Array(work.tasks.enumerated()), id: \.offset) { _, task in
                Label(
                  task.text,
                  systemImage: task.status == .completed ? "checkmark.circle" : "circle")
              }
            }
            if let stop {
              Button("Stop Work", systemImage: "stop", action: stop)
                .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
            }
            NavigationLink {
              WorkHistoryView(history: preview)
            } label: {
              actionRow("Full History")
                .chapchooCard(
                  fill: ChapchooTheme.surfaceWarm, radius: ChapchooMetrics.controlRadius)
            }
            .buttonStyle(.plain)
            WorkReadStatus(history: preview, showOlder: false)
            VStack(spacing: 0) {
              ForEach(preview.records.prefix(5).reversed()) { entry in
                NavigationLink {
                  WorkHistoryView(history: preview, selected: entry.id)
                } label: {
                  WorkRecordSummary(history: preview, entry: entry, expanded: false)
                }
                .buttonStyle(.plain)
                if let comment = preview.presentation(entry)?.githubResult {
                  GitHubCommentDetails(comment: comment, showBody: false)
                    .font(.footnote)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.leading, ChapchooTheme.contentPadding)
                }
              }
            }
          }
        }
      }
      .navigationTitle("Work Status")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        Button("Done") { dismiss() }.accessibilityIdentifier("work-status-done")
      }
      .confirmationDialog(
        "Change Computer State?",
        isPresented: Binding(
          get: { computerAction != nil }, set: { if !$0 { computerAction = nil } }),
        titleVisibility: .visible
      ) {
        if let action = computerAction {
          Button(lifecycleTitle(action), role: action == .stop ? .destructive : nil) {
            Task { await changeComputer(action) }
          }
        }
      }
      .sheet(item: $editor) { selection in
        Group {
          switch selection {
          case .details:
            AgentDetailsView(
              active: active, initial: snapshot, didEdit: didEdit)
          case .settings(let page):
            ChatSettingsView(active: active, snapshot: snapshot, page: page)
          }
        }
        .chapchooSheet()
      }
    }
    .task { await preview.observe() }
  }

  private func changeComputer(_ action: Chapchoo_Computers_Action) async {
    guard !changingComputer else { return }
    changingComputer = true
    computerError = nil
    defer { changingComputer = false }
    do {
      _ = try await active.computerAction(action, current: snapshot.record)
      try Task.checkCancellation()
      didEdit()
    } catch is CancellationError {
      return
    } catch {
      if !Task.isCancelled { computerError = ClientModel.message(error) }
    }
  }

  private func settingsRow(_ page: ChatSettingsView.Page) -> some View {
    Button {
      editor = .settings(page)
    } label: {
      actionRow(page.title)
    }
    .buttonStyle(.plain)
  }

  private func actionRow(_ title: LocalizedStringKey) -> some View {
    HStack {
      Text(title).font(.subheadline.weight(.medium))
      Spacer()
      Image(systemName: "chevron.right")
        .font(.caption.weight(.semibold))
        .foregroundStyle(ChapchooTheme.quiet)
    }
    .padding(.horizontal, ChapchooTheme.contentPadding)
    .frame(minHeight: ChapchooMetrics.touchTarget)
    .contentShape(.rect)
  }
}

private struct WorkReadStatus: View {
  let history: WorkHistoryModel
  let showOlder: Bool

  var body: some View {
    switch history.state {
    case .loading:
      ChapchooLoading("Loading conversation records…")
    case .failed(let message):
      ChapchooRetryNotice(message: message) { Task { await history.retry() } }
    case .ready:
      if history.records.isEmpty {
        Text("No work recorded").foregroundStyle(ChapchooTheme.quiet)
      } else if showOlder && history.hasOlder {
        ChapchooHistoryButton(title: "Load Earlier Records") { Task { await history.loadOlder() } }
      }
    }
  }
}

private struct WorkHistoryView: View {
  let history: WorkHistoryModel
  @State private var expanded: Set<String>
  @State private var scroll: TranscriptScroll

  init(history: WorkHistoryModel, selected: String? = nil) {
    self.history = history
    _expanded = State(initialValue: Set([selected].compactMap { $0 }))
    _scroll = State(initialValue: TranscriptScroll(selected: selected))
  }

  var body: some View {
    ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      LazyVStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
        WorkReadStatus(history: history, showOlder: true)
        ForEach(history.records.reversed()) { entry in
          record(entry).id(entry.id)
        }
      }
      .scrollTargetLayout()
    }
    .transcriptScroll(
      $scroll, latest: history.records.first?.id, tolerance: ChapchooMetrics.touchTarget
    )
    .overlay(alignment: .bottom) {
      if scroll.unseen {
        Button("New events") { scroll.follow() }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          .padding(.bottom, ChapchooTheme.sheetInset)
      }
    }
    .navigationTitle("Full History")
    .navigationBarTitleDisplayMode(.inline)
  }

  private func record(_ entry: AgentWorkRecord) -> some View {
    let opened = expanded.contains(entry.id)
    let summary = history.presentation(entry)
    let message = entry.metadata.kind == .user || summary?.publication != nil
    return VStack(alignment: .leading, spacing: 0) {
      if summary?.hasDetails == false {
        WorkRecordSummary(history: history, entry: entry, expanded: false)
      } else {
        Button {
          if opened {
            expanded.remove(entry.id)
          } else {
            scroll.beginReading()
            expanded.insert(entry.id)
          }
        } label: {
          WorkRecordSummary(history: history, entry: entry, expanded: opened)
        }
        .buttonStyle(.plain)
        .accessibilityValue(opened ? Text("Expanded") : Text("Collapsed"))
        if opened {
          HStack(alignment: .top, spacing: 0) {
            Button {
              expanded.remove(entry.id)
            } label: {
              Rectangle().fill(ChapchooTheme.border).frame(width: 1)
                .frame(width: ChapchooMetrics.touchTarget, alignment: .leading)
                .padding(.leading, 7)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Collapse record")
            WorkRecordDetails(history: history, entry: entry)
              .frame(maxWidth: .infinity, alignment: .leading)
          }
          .padding(.bottom, ChapchooMetrics.mediumSpacing)
        }
      }
    }
    .padding(.horizontal, ChapchooMetrics.smallSpacing)
    .overlay(alignment: .leading) {
      if message {
        Rectangle().fill(AgentColors(history.snapshot.record.agent.palette).ink).frame(width: 3)
      }
    }
  }
}

extension WorkHistoryModel {
  fileprivate func presentation(_ entry: AgentWorkRecord) -> WorkRecordPresentation? {
    if case .ready(let result) = summaries[entry.id] { return result }
    return nil
  }
}

private struct WorkRecordSummary: View {
  let history: WorkHistoryModel
  let entry: AgentWorkRecord
  let expanded: Bool

  var body: some View {
    HStack(spacing: ChapchooMetrics.smallSpacing) {
      Image(systemName: "chevron.right")
        .font(.caption.weight(.semibold))
        .rotationEffect(.degrees(expanded ? 90 : 0))
        .opacity(history.presentation(entry)?.hasDetails == false ? 0 : 1)
        .frame(width: 14)
        .accessibilityHidden(true)
      switch history.summaries[entry.id] ?? .loading {
      case .loading:
        Text(entry.title)
        ProgressView().controlSize(.mini).accessibilityLabel("Loading preview")
      case .failed:
        Label("Preview unavailable", systemImage: "exclamationmark.circle")
      case .ready(let summary):
        Image(systemName: summary.symbol)
          .frame(width: 18)
          .accessibilityHidden(true)
        if (entry.metadata.kind != .user && summary.publication == nil) || summary.preview.isEmpty {
          Text(summary.title).fontWeight(.medium).foregroundStyle(ChapchooTheme.ink)
        }
        if !summary.preview.isEmpty {
          Text(summary.preview)
            .font(summary.command == nil ? .footnote : .caption.monospaced())
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        if let status = summary.status {
          Spacer(minLength: 0)
          HStack(spacing: 4) {
            Circle().fill(summary.running ? ChapchooTheme.accent : ChapchooTheme.muted)
              .frame(width: 5, height: 5).accessibilityHidden(true)
            Text(status).font(.caption2)
          }
          .foregroundStyle(
            summary.failed
              ? ChapchooTheme.danger
              : (summary.running ? ChapchooTheme.accentText : ChapchooTheme.quiet)
          )
          .padding(.horizontal, summary.running ? 8 : 0)
          .padding(.vertical, summary.running ? 4 : 0)
          .background(summary.running ? ChapchooTheme.accentSoft : Color.clear, in: Capsule())
          .layoutPriority(1)
        }
      }
    }
    .font(.footnote)
    .lineLimit(1)
    .foregroundStyle(ChapchooTheme.quiet)
    .frame(maxWidth: .infinity, minHeight: ChapchooMetrics.touchTarget, alignment: .leading)
    .contentShape(.rect)
    .accessibilityElement(children: .combine)
    .task(id: entry.metadata) { await history.summarize(entry) }
  }
}

private struct WorkRecordDetails: View {
  let history: WorkHistoryModel
  let entry: AgentWorkRecord

  var body: some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      switch history.details[entry.id] ?? .loading {
      case .loading:
        ChapchooLoading("Loading record…")
      case .failed(let message):
        ChapchooRetryNotice(message: message) { Task { await history.read(entry) } }
      case .ready(let fields):
        let summary = WorkRecordPresentation(entry, fields: fields)
        if let text = summary.publication {
          MarkdownContent(source: text)
          DisclosureGroup("Publication details") { fieldList(fields) }
        } else if let command = summary.command {
          commandDetails(command, fields: fields)
          DisclosureGroup("Tool details") { fieldList(fields.filter { $0.kind != .toolOutput }) }
        } else if let comment = WorkRecordPresentation.githubToolResult(fields) {
          GitHubCommentDetails(comment: comment)
          DisclosureGroup("Tool details") { fieldList(fields) }
        } else if let comment = githubComment(fields) {
          GitHubCommentDetails(comment: comment)
          fieldList(fields.filter { $0.kind != .request })
        } else {
          fieldList(fields)
        }
      }
    }
    .font(.footnote)
    .task(id: entry.metadata) { await history.read(entry) }
  }

  private struct CommandResult: Decodable {
    let aggregatedOutput: String?
    let exitCode: Int?
    let startedAtMs: Int64?
    let durationMs: Int64?
  }

  @ViewBuilder
  private func commandDetails(_ command: String, fields: [AgentWorkField]) -> some View {
    let outputs = fields.filter { $0.kind == .toolOutput }
    let result = outputs.first.flatMap {
      try? JSONDecoder().decode(CommandResult.self, from: Data($0.body.utf8))
    }
    VStack(alignment: .leading, spacing: 8) {
      HStack {
        Text("Tool Input")
        Spacer()
        if let start = result?.startedAtMs {
          Text(
            Date(timeIntervalSince1970: Double(start) / 1000),
            format: .dateTime.hour().minute().second())
        }
        if let duration = result?.durationMs {
          Text(
            Duration.milliseconds(duration),
            format: .units(allowed: [.seconds], fractionalPart: .show(length: 3)))
        }
      }.font(.caption).foregroundStyle(ChapchooTheme.quiet)
      Text("$ " + command).font(.caption.monospaced()).textSelection(.enabled)
      if entry.metadata.nativeID.hasPrefix("app-server:"), let result,
        result.aggregatedOutput != nil || result.exitCode != nil
      {
        Divider()
        HStack {
          Text("Tool Output")
          Spacer()
          if let code = result.exitCode {
            Text("Exit code")
            Text(String(code))
          }
        }.font(.caption).foregroundStyle(ChapchooTheme.quiet)
        if let output = result.aggregatedOutput {
          Text(output).font(.caption.monospaced()).textSelection(.enabled)
        }
      } else {
        fieldList(outputs)
      }
    }
    .padding(12)
    .background(ChapchooTheme.navigation, in: RoundedRectangle(cornerRadius: 12))
  }

  private func githubComment(_ fields: [AgentWorkField]) -> LiveChatQuestion.Permission
    .GitHubComment?
  {
    guard let request = fields.first(where: { $0.kind == .request }) else { return nil }
    do {
      let permission = try JSONDecoder().decode(
        LiveChatQuestion.Permission.self, from: Data(request.body.utf8))
      guard let comment = permission.githubComment, comment.targetURL != nil else { return nil }
      return comment
    } catch {
      return nil
    }
  }

  private func fieldList(_ fields: [AgentWorkField]) -> some View {
    let rawTool =
      entry.metadata.kind == .tool
      && fields.contains {
        $0.kind == .kind && ["read", "execute", "search", "delete", "move"].contains($0.body)
      }
    return ForEach(fields) { field in
      VStack(alignment: .leading, spacing: 4) {
        if field.kind != .content {
          Text(fieldTitle(field.kind)).font(.caption).foregroundStyle(ChapchooTheme.quiet)
        }
        if field.kind == .description_
          || (field.kind == .content && !rawTool && entry.metadata.kind != .terminal)
        {
          MarkdownContent(source: field.body)
        } else {
          Text(field.body)
            .font(
              field.kind == .toolInput || field.kind == .toolOutput
                ? .caption.monospaced() : .footnote
            )
            .textSelection(.enabled)
        }
      }
    }
  }

  private func fieldTitle(_ field: Chapchoo_Conversations_RecordField) -> LocalizedStringKey {
    switch field {
    case .title: "Title"
    case .status: "Status"
    case .kind: "Kind"
    case .locations: "Locations"
    case .description_: "Description"
    case .request: "Request"
    case .foreground: "Foreground"
    case .toolInput: "Tool Input"
    case .toolOutput: "Tool Output"
    default: "Content"
    }
  }
}

struct ChatFullHistoryView: View {
  @Environment(\.dismiss) private var dismiss
  @State private var history: WorkHistoryModel

  init(active: ActiveClient, snapshot: ChatSnapshot) {
    _history = State(initialValue: WorkHistoryModel(active: active, snapshot: snapshot))
  }

  var body: some View {
    NavigationStack {
      WorkHistoryView(history: history)
        .toolbar { Button("Done") { dismiss() } }
        .task { await history.observe() }
    }
  }
}
