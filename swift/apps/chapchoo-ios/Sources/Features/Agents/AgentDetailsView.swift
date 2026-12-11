import Observation
import SwiftUI

@MainActor
@Observable
private final class AgentDetailsModel {
  private let active: ActiveClient
  private(set) var observed: AgentRecord
  private(set) var mascots: [Chapchoo_Computers_AgentProfileImage] = []
  private(set) var busy = false
  private(set) var error: String?
  var draft: AgentProfileDraft

  init(active: ActiveClient, record: AgentRecord) {
    self.active = active
    self.observed = record
    let agent = record.agent
    self.draft = AgentProfileDraft(
      name: agent.name, handle: agent.handle, mascot: agent.imageID, palette: agent.palette)
  }

  var availableActions: [Chapchoo_Computers_Action] {
    observed.computer.actions.filter {
      $0.available && [.start, .stop, .restart].contains($0.action)
    }.map(\.action)
  }

  func load() async {
    do {
      let choices = try await active.agentMascots()
      try Task.checkCancellation()
      mascots = choices
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  func save() async -> Bool {
    guard !busy else { return false }
    busy = true
    defer { busy = false }
    error = nil
    do {
      let saved = try await active.updateAgent(observed.agent, draft: draft)
      try Task.checkCancellation()
      observed = saved
      return true
    } catch is CancellationError {
      return false
    } catch {
      self.error = ClientModel.message(error)
      return false
    }
  }

  func changeComputer(_ action: Chapchoo_Computers_Action?) async -> Bool {
    guard !busy else { return false }
    busy = true
    defer { busy = false }
    error = nil
    do {
      let updated: AgentRecord
      if let action {
        updated = try await active.computerAction(action, current: observed)
      } else {
        updated = try await active.retryComputerPreparation(observed)
      }
      try Task.checkCancellation()
      observed = updated
      return true
    } catch is CancellationError {
      return false
    } catch {
      self.error = ClientModel.message(error)
      return false
    }
  }
}

struct AgentDetailsView: View {
  let didEdit: () -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var details: AgentDetailsModel
  @State private var lifecycle: Chapchoo_Computers_Action?

  init(active: ActiveClient, initial: ChatSnapshot, didEdit: @escaping () -> Void) {
    self.didEdit = didEdit
    _details = State(initialValue: AgentDetailsModel(active: active, record: initial.record))
  }

  var body: some View {
    NavigationStack {
      Form {
        Section {
          HStack {
            AgentMascot(assetKey: details.observed.agent.mascot, size: 76)
            VStack(alignment: .leading) {
              Text(details.observed.agent.name).font(.headline)
              Text("@\(details.observed.agent.handle)").foregroundStyle(.secondary)
            }
          }
          if let connection = details.observed.modelConnectionName {
            LabeledContent("Model connection", value: connection)
          }
        }
        .listRowBackground(AgentColors(details.observed.agent.palette).surface)
        if let error = details.error { ChapchooNotice(message: error) }
        AgentProfileFields(draft: $details.draft, mascots: details.mascots, allowsHandle: false)
          .disabled(details.busy)
        Button("Save Profile") { Task { if await details.save() { didEdit() } } }
          .buttonStyle(ChapchooActionStyle(palette: AgentColors(details.draft.palette)))
          .disabled(
            details.busy
              || details.draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
              || details.draft.mascot.isEmpty
              || (details.draft.name == details.observed.agent.name
                && details.draft.mascot == details.observed.agent.imageID
                && details.draft.palette == details.observed.agent.palette)
          )
        Section("Computer") {
          LabeledContent("Status", value: computerStatus(details.observed.computer))
          ForEach(details.availableActions, id: \.rawValue) { action in
            Button(lifecycleTitle(action)) { lifecycle = action }.disabled(details.busy)
          }
          if details.observed.computer.preparationRetryAvailable {
            Button("Retry Preparation") {
              Task { if await details.changeComputer(nil) { didEdit() } }
            }.disabled(details.busy)
          }
        }
        if details.busy { ProgressView() }
      }
      .chapchooCanvas()
      .navigationTitle("Agent Details")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { dismiss() } }
      .confirmationDialog(
        "Change Computer State?",
        isPresented: Binding(
          get: { lifecycle != nil },
          set: { if !$0 { lifecycle = nil } }
        ), titleVisibility: .visible
      ) {
        if let action = lifecycle {
          Button(lifecycleTitle(action), role: action == .stop ? .destructive : nil) {
            Task { if await details.changeComputer(action) { didEdit() } }
          }
        }
      }
      .task { await details.load() }
    }
  }

}

func lifecycleTitle(_ action: Chapchoo_Computers_Action) -> String {
  switch action {
  case .start: String(localized: "Start Computer")
  case .stop: String(localized: "Stop Computer")
  case .restart: String(localized: "Restart Computer")
  default: String(localized: "Computer Action")
  }
}

func computerStatus(_ computer: Chapchoo_Computers_Computer) -> String {
  if computer.startDelayed { return String(localized: "Computer start is scheduled") }
  switch computer.phase {
  case .starting: return String(localized: "Computer starting")
  case .retiring: return String(localized: "Computer stopping")
  case .blocked: return String(localized: "Computer unavailable")
  case .uncertain: return String(localized: "Checking Computer state")
  default: break
  }
  if computer.kind == .local {
    return computer.connector == .connected
      ? String(localized: "Mac online") : String(localized: "Mac offline")
  }
  switch computer.power {
  case .running:
    return computer.connector == .connected
      ? String(localized: "Computer online") : String(localized: "Connecting to Computer")
  case .stopped: return String(localized: "Computer stopped")
  default: return String(localized: "Computer status unavailable")
  }
}
