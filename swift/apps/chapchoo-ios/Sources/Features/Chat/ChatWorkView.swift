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

  let snapshot: ChatSnapshot
  private let active: ActiveClient
  private let pageSize: UInt32
  private(set) var records: [AgentWorkRecord] = []
  private(set) var state = LoadState.loading
  private(set) var details: [AgentWorkRecord.ID: DetailState] = [:]
  private(set) var hasOlder = true
  private var reading = false

  init(active: ActiveClient, snapshot: ChatSnapshot, pageSize: UInt32 = 25) {
    self.active = active
    self.snapshot = snapshot
    self.pageSize = pageSize
  }

  func load() async {
    guard !reading, hasOlder else { return }
    reading = true
    state = .loading
    defer { reading = false }
    do {
      let cursor = records.last?.metadata.anchor
      let page = try await active.workRecords(snapshot, before: cursor, limit: pageSize)
      try Task.checkCancellation()
      let previous = Set(records.map(\.id))
      let additions = page.filter { !previous.contains($0.id) }
      guard page.isEmpty || !additions.isEmpty else { throw ClientFailure.invalidResponse }
      records.append(contentsOf: additions)
      hasOlder = page.count == pageSize
      state = .ready
    } catch is CancellationError {
      return
    } catch {
      if !Task.isCancelled { state = .failed(ClientModel.message(error)) }
    }
  }

  func read(_ record: AgentWorkRecord) async {
    if case .ready = details[record.id] { return }
    details[record.id] = .loading
    do {
      let result = try await active.workRecordFields(record, in: snapshot)
      try Task.checkCancellation()
      details[record.id] = .ready(result)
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
  @Environment(\.dismiss) private var dismiss
  @State private var editor: Editor?
  @State private var preview: WorkHistoryModel
  @State private var computerAction: Chapchoo_Computers_Action?
  @State private var changingComputer = false
  @State private var computerError: String?

  init(
    active: ActiveClient, snapshot: ChatSnapshot, stop: (() -> Void)?, didEdit: @escaping () -> Void
  ) {
    self.active = active
    self.snapshot = snapshot
    self.stop = stop
    self.didEdit = didEdit
    _preview = State(
      initialValue: WorkHistoryModel(active: active, snapshot: snapshot, pageSize: 5))
  }

  var body: some View {
    NavigationStack {
      ScrollView {
        VStack(alignment: .leading, spacing: 18) {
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
          ComputerOverview(computer: snapshot.record.computer, busy: changingComputer) {
            computerAction = $0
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
            settingsRow(.runtime)
            Divider()
            settingsRow(.prompt)
          }
          .chapchooCard(fill: ChapchooTheme.surfaceWarm, radius: ChapchooMetrics.controlRadius)

          VStack(alignment: .leading, spacing: 12) {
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
              WorkHistoryView(active: active, snapshot: snapshot)
            } label: {
              actionRow("Full History")
                .chapchooCard(
                  fill: ChapchooTheme.surfaceWarm, radius: ChapchooMetrics.controlRadius)
            }
            .buttonStyle(.plain)
            switch preview.state {
            case .loading:
              ProgressView("Loading conversation records…")
            case .failed(let message):
              ChapchooNotice(message: message)
              Button("Try Again") { Task { await preview.load() } }
                .buttonStyle(ChapchooActionStyle(emphasis: .quiet))
            case .ready:
              ForEach(preview.records.reversed()) { entry in
                NavigationLink {
                  WorkRecordDetails(history: preview, entry: entry)
                } label: {
                  HStack {
                    Image(systemName: "chevron.right").font(.caption)
                    Text(entry.title).font(.subheadline)
                    Spacer()
                  }
                  .frame(minHeight: 38)
                  .contentShape(.rect)
                }
                .buttonStyle(.plain)
              }
            }
          }
        }
        .padding(ChapchooTheme.contentPadding)
        .frame(maxWidth: ChapchooMetrics.readingMeasure)
        .frame(maxWidth: .infinity)
      }
      .chapchooCanvas()
      .navigationTitle("Work Status")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { dismiss() } }
      .task { await preview.load() }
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
            AgentDetailsView(active: active, initial: snapshot, didEdit: didEdit)
          case .settings(let page):
            ChatSettingsView(active: active, snapshot: snapshot, page: page)
          }
        }
        .chapchooSheet()
      }
    }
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
    .padding(.horizontal, 12)
    .frame(minHeight: ChapchooMetrics.touchTarget)
    .contentShape(.rect)
  }
}

private struct WorkHistoryView: View {
  @State private var history: WorkHistoryModel
  @State private var nextPage = 0

  init(active: ActiveClient, snapshot: ChatSnapshot) {
    _history = State(initialValue: WorkHistoryModel(active: active, snapshot: snapshot))
  }

  var body: some View {
    List {
      ForEach(history.records) { entry in
        NavigationLink {
          WorkRecordDetails(history: history, entry: entry)
        } label: {
          Label(entry.title, systemImage: "text.alignleft")
            .font(.subheadline.weight(.medium))
            .frame(minHeight: 36)
        }
        .listRowBackground(ChapchooTheme.surfaceWarm)
      }
      switch history.state {
      case .loading:
        ProgressView("Loading conversation records…")
      case .failed(let message):
        ChapchooNotice(message: message)
        Button("Try Again") { nextPage += 1 }
      case .ready:
        if history.records.isEmpty {
          Text("No work recorded").foregroundStyle(ChapchooTheme.quiet)
        } else if history.hasOlder {
          Button("Load Earlier Records") { nextPage += 1 }
        }
      }
    }
    .listStyle(.plain)
    .chapchooCanvas()
    .navigationTitle("Full History")
    .navigationBarTitleDisplayMode(.inline)
    .task(id: nextPage) { await history.load() }
  }
}

private struct WorkRecordDetails: View {
  let history: WorkHistoryModel
  let entry: AgentWorkRecord
  @State private var readAttempt = 0

  var body: some View {
    List {
      switch history.details[entry.id] ?? .loading {
      case .loading:
        ProgressView("Loading record…")
      case .failed(let message):
        Text(message).foregroundStyle(.secondary)
        Button("Try Again") { readAttempt += 1 }
      case .ready(let fields):
        if fields.isEmpty {
          Text("No details available").foregroundStyle(.secondary)
        }
        ForEach(fields) { field in
          Section(fieldTitle(field.kind)) { Text(field.body).textSelection(.enabled) }
        }
      }
    }
    .listStyle(.plain)
    .chapchooCanvas()
    .navigationTitle(entry.title)
    .navigationBarTitleDisplayMode(.inline)
    .task(id: readAttempt) { await history.read(entry) }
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
