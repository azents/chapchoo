import Observation
import SwiftUI

struct AgentMascot: View {
  let assetKey: String
  let size: CGFloat

  var body: some View {
    Image("Agent-\(assetKey)")
      .resizable()
      .scaledToFit()
      .frame(width: size, height: size)
      .accessibilityHidden(true)
  }
}

private let profilePalettes = ["butter", "sage", "apricot", "teal", "lilac", "rose"]

struct AgentProfileFields: View {
  @Binding var draft: AgentProfileDraft
  let mascots: [Chapchoo_Computers_AgentProfileImage]
  let allowsHandle: Bool

  var body: some View {
    Section("Profile") {
      TextField("Name", text: $draft.name)
      if allowsHandle {
        TextField("Handle", text: $draft.handle)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
      }
      HStack(spacing: 8) {
        if let selected = mascots.first(where: { $0.id == draft.mascot }) {
          AgentMascot(assetKey: selected.assetKey, size: 32)
        }
        Picker("Mascot", selection: $draft.mascot) {
          if draft.mascot.isEmpty { Text("Choose").tag("") }
          ForEach(mascots, id: \.id) { option in
            Text(option.internalName).tag(option.id)
          }
        }
      }
      Picker("Palette", selection: $draft.palette) {
        ForEach(profilePalettes, id: \.self) { palette in
          Text(palette.capitalized).tag(palette)
        }
      }
    }
  }
}

@MainActor
@Observable
private final class AgentCreationModel {
  enum Step: CaseIterable {
    case environment
    case model
    case profile
  }

  private let active: ActiveClient
  var step = Step.environment
  private(set) var catalog: AgentCatalog?
  private(set) var connections: [ModelConnection] = []
  var providerID = ""
  var authenticationID = ""
  var draft = AgentProfileDraft()
  private(set) var creating = false
  private(set) var pendingCreation: AgentCreation?
  private(set) var error: String?

  init(active: ActiveClient) { self.active = active }

  func load() async {
    error = nil
    do {
      let loaded = try await active.agentCatalog()
      try Task.checkCancellation()
      catalog = loaded
      if loaded.environments.count == 1 { providerID = loaded.environments.first?.id ?? "" }
      if draft.mascot.isEmpty { draft.mascot = loaded.mascots.first?.id ?? "" }
      await loadConnections()
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  func loadConnections() async {
    do {
      let choices = try await active.modelConnections()
      try Task.checkCancellation()
      connections = choices
      if choices.count == 1 && authenticationID.isEmpty {
        authenticationID = choices.first?.id ?? ""
      }
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  func create() async -> String? {
    guard !creating else { return nil }
    creating = true
    defer { creating = false }
    error = nil
    let creation = AgentCreation(
      requestID: UUID().uuidString, providerID: providerID, authenticationID: authenticationID,
      profile: draft)
    do {
      let available = try await active.checkAgentHandle(draft.handle)
      try Task.checkCancellation()
      guard available else {
        error = String(localized: "That handle is already in use.")
        return nil
      }
      do {
        let created = try await active.createAgent(creation)
        try Task.checkCancellation()
        return created
      } catch is CancellationError {
        return nil
      } catch let failure as UnconfirmedAgentCreation where failure.requestID == creation.requestID
      {
        pendingCreation = creation
        error = String(localized: "The server has not confirmed this creation yet.")
        return nil
      }
    } catch is CancellationError {
      return nil
    } catch {
      self.error = ClientModel.message(error)
      return nil
    }
  }

  func recover(_ creation: AgentCreation, retry: Bool = false) async -> String? {
    guard !creating else { return nil }
    creating = true
    defer { creating = false }
    do {
      let result = try await active.findCreatedAgent(creation.requestID)
      try Task.checkCancellation()
      switch result {
      case .present(let id):
        return id
      case .pending:
        if retry {
          let finished = try await active.createAgent(creation)
          try Task.checkCancellation()
          return finished
        }
        error = String(localized: "The server has not confirmed this creation yet.")
        return nil
      case .removed:
        error = String(localized: "This Agent was created and has since been removed.")
        pendingCreation = nil
        return nil
      }
    } catch is CancellationError {
      return nil
    } catch {
      self.error = ClientModel.message(error)
      return nil
    }
  }
}

struct CreateAgentView: View {
  private enum Submission {
    case create
    case recover(AgentCreation, retry: Bool)
  }

  let active: ActiveClient
  let onCreated: (String) -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var flow: AgentCreationModel
  @State private var modelSheet = false
  @State private var nextSubmission: Submission?
  @State private var submissionRevision = 0

  init(active: ActiveClient, onCreated: @escaping (String) -> Void) {
    self.active = active
    self.onCreated = onCreated
    _flow = State(initialValue: AgentCreationModel(active: active))
  }

  var body: some View {
    NavigationStack {
      Form {
        Section {
          HStack(alignment: .top, spacing: 8) {
            ForEach(Array(AgentCreationModel.Step.allCases.enumerated()), id: \.offset) {
              index, step in
              wizardStep(index, step: step)
            }
          }
          .listRowBackground(Color.clear)
        }
        if let error = flow.error { ChapchooNotice(message: error) }
        if let catalog = flow.catalog {
          switch flow.step {
          case .environment:
            environments(catalog)
          case .model:
            models
          case .profile:
            AgentProfileFields(draft: $flow.draft, mascots: catalog.mascots, allowsHandle: true)
              .disabled(flow.creating || flow.pendingCreation != nil)
          }
          bottomActions
        } else if flow.error != nil {
          Button("Try Again") { Task { await flow.load() } }
        } else {
          ProgressView("Loading environments…")
        }
      }
      .chapchooCanvas()
      .navigationTitle("New Agent")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
      }
      .sheet(isPresented: $modelSheet, onDismiss: { Task { await flow.loadConnections() } }) {
        ModelConnectionForm(active: active)
      }
      .task { await flow.load() }
      .task(id: submissionRevision) {
        if let nextSubmission {
          self.nextSubmission = nil
          await submit(nextSubmission)
        }
      }
    }
  }

  private func wizardStep(_ index: Int, step: AgentCreationModel.Step) -> some View {
    let steps = AgentCreationModel.Step.allCases
    let current = steps.firstIndex(of: flow.step) ?? 0
    let title: LocalizedStringKey =
      switch step {
      case .environment: "Environment"
      case .model: "Model connection"
      case .profile: "Profile"
      }
    return VStack(spacing: 5) {
      Group {
        if index < current {
          Image(systemName: "checkmark").accessibilityHidden(true)
        } else {
          Text(index + 1, format: .number)
        }
      }
      .font(.subheadline.weight(.semibold))
      .foregroundStyle(index < current ? ChapchooTheme.onAccent : ChapchooTheme.ink)
      .frame(width: 34, height: 34)
      .background(index < current ? ChapchooTheme.accent : ChapchooTheme.selected, in: .circle)
      .overlay {
        if index == current { Circle().strokeBorder(ChapchooTheme.accent, lineWidth: 2) }
      }
      Text(title).font(.caption.weight(.semibold)).multilineTextAlignment(.center)
    }
    .frame(maxWidth: .infinity)
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(index == current ? .isSelected : [])
  }

  private func environments(_ catalog: AgentCatalog) -> some View {
    Section("Choose where your Agent runs") {
      if catalog.environments.isEmpty {
        Text("No Cloud computers are available.").foregroundStyle(.secondary)
      }
      ForEach(catalog.environments, id: \.id) { option in
        Button {
          flow.providerID = option.id
        } label: {
          HStack {
            Label(option.name, systemImage: "hexagon")
            Spacer()
            if flow.providerID == option.id { Image(systemName: "checkmark") }
          }
        }
        .listRowBackground(
          flow.providerID == option.id ? ChapchooTheme.accentSoft : ChapchooTheme.surface
        )
        .accessibilityLabel(option.name)
        .accessibilityAddTraits(flow.providerID == option.id ? .isSelected : [])
      }
    }
  }

  private var models: some View {
    Section("Connect a model") {
      ForEach(flow.connections) { connection in
        Button {
          flow.authenticationID = connection.id
        } label: {
          HStack {
            VStack(alignment: .leading) {
              Text(connection.name)
              if let email = connection.email {
                Text(email).font(.caption).foregroundStyle(.secondary)
              }
            }
            Spacer()
            if flow.authenticationID == connection.id { Image(systemName: "checkmark") }
          }
        }
        .listRowBackground(
          flow.authenticationID == connection.id ? ChapchooTheme.accentSoft : ChapchooTheme.surface
        )
        .accessibilityLabel(connection.name)
        .accessibilityAddTraits(flow.authenticationID == connection.id ? .isSelected : [])
      }
      Button("Connect Model", systemImage: "plus") { modelSheet = true }
    }
  }

  @ViewBuilder private var bottomActions: some View {
    Section {
      switch flow.step {
      case .environment:
        Button("Continue") { flow.step = .model }.buttonStyle(ChapchooActionStyle()).disabled(
          flow.providerID.isEmpty)
      case .model:
        Button("Continue") { flow.step = .profile }.buttonStyle(ChapchooActionStyle()).disabled(
          flow.authenticationID.isEmpty)
        Button("Back") { flow.step = .environment }
      case .profile:
        if flow.creating {
          ProgressView("Creating Agent…")
        } else if let creation = flow.pendingCreation {
          Button("Check Creation Result") { request(.recover(creation, retry: false)) }
          Button("Retry This Creation") { request(.recover(creation, retry: true)) }
        } else {
          Button("Create Agent") { request(.create) }
            .buttonStyle(ChapchooActionStyle())
            .disabled(
              flow.draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                || flow.draft.handle.isEmpty
                || flow.draft.mascot.isEmpty)
          Button("Back") { flow.step = .model }
        }
      }
    }
  }

  private func request(_ submission: Submission) {
    nextSubmission = submission
    submissionRevision += 1
  }

  private func submit(_ submission: Submission) async {
    let result: String?
    switch submission {
    case .create:
      result = await flow.create()
    case .recover(let creation, let retry):
      result = await flow.recover(creation, retry: retry)
    }
    guard !Task.isCancelled, let result else { return }
    onCreated(result)
    dismiss()
  }
}

@MainActor
@Observable
private final class ModelRegistration {
  private let active: ActiveClient
  var name = ""
  var key = ""
  var useKey = false
  private(set) var busy = false
  private(set) var device: ModelDeviceProgress?
  private(set) var error: String?

  init(active: ActiveClient) { self.active = active }

  var deviceFinished: Bool {
    if case .registered = device { return true }
    return false
  }

  func reset() { device = nil }

  var deviceID: String? {
    switch device {
    case .waiting(let attempt), .browser(let attempt, _, _, _): attempt
    case .registered, .ended, nil: nil
    }
  }

  func continueDeviceSignIn() async {
    while let device, !Task.isCancelled {
      let interval: TimeInterval
      switch device {
      case .waiting:
        interval = 2
      case .browser(_, _, _, let due):
        interval = max(due.timeIntervalSinceNow, 1)
      case .registered, .ended:
        return
      }
      do {
        try await Task.sleep(for: .seconds(interval))
        await poll()
      } catch {
        return
      }
    }
  }

  func connect() async {
    guard !busy else { return }
    busy = true
    defer { busy = false }
    error = nil
    let fallback = useKey ? "OpenAI API Key" : "ChatGPT"
    let displayName = name.isEmpty ? fallback : name
    do {
      if useKey {
        let submitted = key
        key = ""
        try await active.registerModelKey(
          name: displayName, key: submitted, requestID: UUID().uuidString)
        try Task.checkCancellation()
        device = .registered
      } else {
        let progress = try await active.startModelDevice(
          name: displayName, requestID: UUID().uuidString)
        try Task.checkCancellation()
        device = progress
      }
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  func poll() async {
    guard let attempt = deviceID, !busy else { return }
    busy = true
    defer { busy = false }
    do {
      let status = try await active.pollModelDevice(attempt)
      try Task.checkCancellation()
      guard attempt == deviceID else { return }
      device = status
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  func cancel() async -> Bool {
    if let attempt = deviceID {
      do {
        try await active.cancelModelDevice(attempt)
        try Task.checkCancellation()
      } catch {
        if !Task.isCancelled { self.error = ClientModel.message(error) }
        return false
      }
    }
    return true
  }
}

private struct ModelConnectionForm: View {
  @Environment(\.dismiss) private var dismiss
  @Environment(\.scenePhase) private var scenePhase
  @State private var registration: ModelRegistration

  init(active: ActiveClient) {
    _registration = State(initialValue: ModelRegistration(active: active))
  }

  var body: some View {
    NavigationStack {
      Form {
        Picker("Connection", selection: $registration.useKey) {
          Text("ChatGPT").tag(false)
          Text("API key").tag(true)
        }
        .disabled(registration.device != nil)
        TextField("Name", text: $registration.name).disabled(registration.device != nil)
        if registration.useKey {
          SecureField("API key", text: $registration.key)
        }
        if let error = registration.error { Text(error).foregroundStyle(.secondary) }
        switch registration.device {
        case .browser(_, let code, let url, _):
          LabeledContent("Code", value: code)
          Link("Open ChatGPT Sign-In", destination: url)
          Button("Check Sign-In") { Task { await registration.poll() } }
            .disabled(registration.busy)
        case .waiting:
          ProgressView("Waiting for sign-in…")
        case .registered:
          Text("Model connected")
        case .ended:
          Button("Start Again") { registration.reset() }
        case nil:
          Button(registration.useKey ? "Connect API Key" : "Start Sign-In") {
            Task { await registration.connect() }
          }
          .disabled(registration.busy || (registration.useKey && registration.key.isEmpty))
        }
      }
      .chapchooCanvas()
      .navigationTitle("Connect Model")
      .toolbar { Button("Close") { Task { if await registration.cancel() { dismiss() } } } }
      .task(id: scenePhase == .active ? registration.deviceID : nil) {
        if scenePhase == .active { await registration.continueDeviceSignIn() }
      }
      .onChange(of: registration.deviceFinished) {
        if registration.deviceFinished { dismiss() }
      }
    }
  }

}
