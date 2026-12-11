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
  private let pageSize: UInt32 = 25
  private(set) var records: [AgentWorkRecord] = []
  private(set) var state = LoadState.loading
  private(set) var details: [AgentWorkRecord.ID: DetailState] = [:]
  private(set) var hasOlder = true
  private var reading = false

  init(active: ActiveClient, snapshot: ChatSnapshot) {
    self.active = active
    self.snapshot = snapshot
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
  let snapshot: ChatSnapshot
  @Environment(\.dismiss) private var dismiss
  @State private var history: WorkHistoryModel
  @State private var nextPage = 0

  init(active: ActiveClient, snapshot: ChatSnapshot) {
    self.snapshot = snapshot
    _history = State(initialValue: WorkHistoryModel(active: active, snapshot: snapshot))
  }

  var body: some View {
    NavigationStack {
      List {
        if snapshot.conversation.hasWork {
          let work = snapshot.conversation.work
          Section("Agent Work") {
            Text(work.title)
            ForEach(Array(work.tasks.enumerated()), id: \.offset) { _, task in
              Label(
                task.text, systemImage: task.status == .completed ? "checkmark.circle" : "circle")
            }
          }
        }
        Section("Full History") {
          ForEach(history.records) { entry in
            NavigationLink(entry.title) { WorkRecordDetails(history: history, entry: entry) }
          }
          switch history.state {
          case .loading:
            ProgressView("Loading conversation records…")
          case .failed(let message):
            Text(message).foregroundStyle(.secondary)
            Button("Try Again") { nextPage += 1 }
          case .ready:
            if history.records.isEmpty {
              Text("No work recorded").foregroundStyle(.secondary)
            } else if history.hasOlder {
              Button("Load Earlier Records") { nextPage += 1 }
            }
          }
        }
      }
      .chapchooCanvas()
      .navigationTitle("Work Status")
      .toolbar { Button("Done") { dismiss() } }
      .task(id: nextPage) { await history.load() }
    }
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
