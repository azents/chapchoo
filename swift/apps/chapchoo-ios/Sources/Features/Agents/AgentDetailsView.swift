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

  func observe() async {
    for await _ in active.changes.updates(.agent(observed.agent.id)) {
      do {
        let updated = try await active.agent(id: observed.agent.id)
        try Task.checkCancellation()
        if !busy { observed = updated }
      } catch {
        if !Task.isCancelled { self.error = ClientModel.message(error) }
      }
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
  let active: ActiveClient
  let didEdit: () -> Void
  let openTaskChat: (AgentTaskChatReference) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var details: AgentDetailsModel
  @State private var lifecycle: Chapchoo_Computers_Action?
  @State private var editing = false
  @State private var editingPrompt = false

  init(
    active: ActiveClient, initial: ChatSnapshot,
    openTaskChat: @escaping (AgentTaskChatReference) -> Void,
    didEdit: @escaping () -> Void
  ) {
    self.active = active
    self.didEdit = didEdit
    self.openTaskChat = openTaskChat
    _details = State(initialValue: AgentDetailsModel(active: active, record: initial.record))
  }

  var body: some View {
    NavigationStack {
      ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
        VStack(alignment: .leading, spacing: 20) {
          let agent = details.observed.agent
          let palette = AgentColors(agent.palette)
          AgentProfilePreview(
            mascot: agent.mascot, name: agent.name, handle: agent.handle, palette: palette
          )
          .overlay(alignment: .topTrailing) {
            Button("Edit Profile", systemImage: "pencil") {
              details.draft = AgentProfileDraft(
                name: agent.name, handle: agent.handle, mascot: agent.imageID,
                palette: agent.palette)
              editing = true
            }
            .labelStyle(.iconOnly)
            .buttonStyle(ChapchooActionStyle(emphasis: .secondary, palette: palette))
            .padding(ChapchooMetrics.smallSpacing)
          }
          if let connection = details.observed.modelConnectionName {
            LabeledContent("Model connection", value: connection)
              .padding(12).chapchooCard()
          }
          Button {
            editingPrompt = true
          } label: {
            HStack {
              Text("System prompt")
              Spacer()
              Image(systemName: "chevron.forward").font(.caption.weight(.semibold))
            }
            .frame(minHeight: ChapchooMetrics.touchTarget)
            .padding(.horizontal, ChapchooTheme.contentPadding)
            .chapchooCard()
          }
          .buttonStyle(.plain)
          .accessibilityIdentifier("agent-system-prompt")
          NavigationLink {
            AgentTasksView(active: active, agent: agent) { reference in
              openTaskChat(reference)
              dismiss()
            }
          } label: {
            HStack {
              Text("Tasks")
              Spacer()
              Image(systemName: "chevron.forward").font(.caption.weight(.semibold))
            }
            .frame(minHeight: ChapchooMetrics.touchTarget)
            .padding(.horizontal, ChapchooTheme.contentPadding)
            .chapchooCard()
          }
          .buttonStyle(.plain)
          .accessibilityIdentifier("agent-tasks")
          NavigationLink {
            GitHubToolsView(active: active, agent: agent)
          } label: {
            HStack {
              Text("GitHub")
              Spacer()
              Image(systemName: "chevron.forward").font(.caption.weight(.semibold))
            }
            .frame(minHeight: ChapchooMetrics.touchTarget)
            .padding(.horizontal, ChapchooTheme.contentPadding)
            .chapchooCard()
          }
          .buttonStyle(.plain)
          .accessibilityIdentifier("agent-github-tools")
          if let error = details.error { ChapchooNotice(message: error) }
          VStack(alignment: .leading, spacing: 12) {
            Text("Computer").font(.title3.weight(.semibold))
            ComputerOverview(
              computer: details.observed.computer, busy: details.busy,
              onAction: { lifecycle = $0 }
            )
            if details.observed.computer.preparationRetryAvailable {
              Button("Retry Preparation") {
                Task { if await details.changeComputer(nil) { didEdit() } }
              }
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
              .disabled(details.busy)
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(ChapchooTheme.contentPadding)
          .chapchooCard(fill: ChapchooTheme.surface)
        }
      }
      .navigationTitle("Agent Details")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        Button("Done") { dismiss() }.accessibilityIdentifier("agent-details-done")
      }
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
      .sheet(isPresented: $editing) {
        NavigationStack {
          ChapchooSheetBody {
            VStack(alignment: .leading, spacing: 20) {
              AgentProfileFields(
                draft: $details.draft, mascots: details.mascots, allowsHandle: false
              )
              .disabled(details.busy)
              if let error = details.error { ChapchooNotice(message: error) }
              Button("Save Profile") {
                Task {
                  if await details.save() {
                    didEdit()
                    editing = false
                  }
                }
              }
              .buttonStyle(ChapchooActionStyle(palette: AgentColors(details.draft.palette)))
              .disabled(
                details.busy
                  || details.draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                  || details.draft.mascot.isEmpty
              )
            }
          }
          .navigationTitle("Edit Profile")
          .navigationBarTitleDisplayMode(.inline)
          .toolbar { Button("Cancel") { editing = false }.disabled(details.busy) }
        }
        .interactiveDismissDisabled(details.busy)
        .chapchooSheet()
      }
      .fullScreenCover(isPresented: $editingPrompt) {
        AgentSystemPromptEditor(active: active, agentID: details.observed.agent.id)
      }
      .task { await details.load() }
      .task { await details.observe() }
    }
  }

}

struct ComputerOverview: View {
  let computer: Chapchoo_Computers_Computer
  let busy: Bool
  let onAction: (Chapchoo_Computers_Action) -> Void

  private var actions: [Chapchoo_Computers_ActionAvailability] {
    computer.actions.filter {
      [.start, .stop, .restart].contains($0.action) && (computer.kind != .local || $0.available)
    }
  }

  var body: some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      status
      if !actions.isEmpty {
        ViewThatFits(in: .horizontal) {
          HStack(spacing: ChapchooMetrics.smallSpacing) { buttons }
          VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) { buttons }
        }
      }
    }
  }

  private var status: some View {
    VStack(alignment: .leading, spacing: 4) {
      Text(computerStatus(computer)).font(.subheadline.weight(.semibold))
      if computer.kind != .local,
        computer.connector == .connected || computer.connector == .disconnected
      {
        HStack(spacing: 6) {
          Circle().frame(width: 6, height: 6)
          Text(computer.connector == .connected ? "Connected" : "Disconnected")
        }
        .font(.caption).foregroundStyle(ChapchooTheme.quiet)
      }
    }
  }

  private var buttons: some View {
    ForEach(actions, id: \.action.rawValue) { item in
      Button {
        onAction(item.action)
      } label: {
        Label(lifecycleTitle(item.action), systemImage: actionSymbol(item.action))
      }
      .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
      .disabled(busy || !item.available)
    }
  }

  private func actionSymbol(_ action: Chapchoo_Computers_Action) -> String {
    switch action {
    case .start: "play"
    case .stop: "stop"
    default: "arrow.clockwise"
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
      ? String(localized: "Connected") : String(localized: "Disconnected")
  }
  switch computer.power {
  case .running:
    return computer.connector == .connected
      ? String(localized: "Computer online") : String(localized: "Connecting to Computer")
  case .stopped: return String(localized: "Computer stopped")
  default: return String(localized: "Computer status unavailable")
  }
}
