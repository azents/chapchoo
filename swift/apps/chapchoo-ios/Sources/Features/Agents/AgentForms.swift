import GRPCCore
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

struct AgentProfilePreview: View {
  let mascot: String
  let name: String
  let handle: String
  let palette: AgentColors
  var size: CGFloat = 136
  var reservesEditSpace = false

  var body: some View {
    HStack(spacing: 16) {
      AgentMascot(assetKey: mascot, size: size)
      VStack(alignment: .leading, spacing: 4) {
        Text(name.isEmpty ? String(localized: "Agent name") : name)
          .font(.title2.weight(.semibold))
          .fixedSize(horizontal: false, vertical: true)
        if !handle.isEmpty { Text("@\(handle)").font(.subheadline).opacity(0.8) }
      }
      Spacer(minLength: 0)
    }
    .padding(
      .trailing, reservesEditSpace ? ChapchooMetrics.touchTarget + ChapchooMetrics.smallSpacing : 0
    )
    .foregroundStyle(palette.ink)
    .padding(16)
    .chapchooCard(fill: palette.surface, border: palette.border, radius: 28)
  }
}

struct AgentProfileFields: View {
  @Binding var draft: AgentProfileDraft
  let mascots: [Chapchoo_Computers_AgentProfileImage]
  let allowsHandle: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 20) {
      AgentProfilePreview(
        mascot: mascots.first(where: { $0.id == draft.mascot })?.assetKey ?? "01-retriever",
        name: draft.name, handle: draft.handle, palette: AgentColors(draft.palette),
        size: allowsHandle ? 144 : 112
      )
      VStack(alignment: .leading, spacing: 8) {
        Text("Profile image").font(.subheadline.weight(.medium))
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 50), spacing: 4)], spacing: 4) {
          ForEach(mascots, id: \.id) { option in
            Button {
              draft.mascot = option.id
            } label: {
              AgentMascot(assetKey: option.assetKey, size: 44)
                .frame(maxWidth: .infinity, minHeight: 52)
                .chapchooCard(
                  fill: draft.mascot == option.id
                    ? AgentColors("butter").surface : ChapchooTheme.navigation,
                  border: draft.mascot == option.id
                    ? ChapchooTheme.accentText : ChapchooTheme.border,
                  radius: 8
                )
                .overlay(alignment: .bottomTrailing) {
                  if draft.mascot == option.id {
                    Image(systemName: "checkmark.circle.fill")
                      .font(.caption)
                      .foregroundStyle(ChapchooTheme.accentText)
                      .padding(2)
                  }
                }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(option.internalName)
            .accessibilityAddTraits(draft.mascot == option.id ? .isSelected : [])
          }
        }
      }
      VStack(alignment: .leading, spacing: 6) {
        Text("Agent name").font(.subheadline.weight(.medium))
        TextField("Name", text: $draft.name).chapchooField()
      }
      if allowsHandle {
        VStack(alignment: .leading, spacing: 6) {
          Text("Handle").font(.subheadline.weight(.medium))
          TextField("Handle", text: $draft.handle)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .chapchooField()
          Text("The handle stays with this Agent.")
            .font(.caption).foregroundStyle(ChapchooTheme.quiet)
        }
      }
      paletteChoices
    }
  }

  private var paletteChoices: some View {
    VStack(alignment: .leading, spacing: 8) {
      HStack {
        Text("Agent color").font(.subheadline.weight(.medium))
        Spacer()
        Button("Random", systemImage: "shuffle") {
          if let next = profilePalettes.filter({ $0 != draft.palette }).randomElement() {
            draft.palette = next
          }
        }
        .font(.caption)
        .buttonStyle(.plain)
        .foregroundStyle(ChapchooTheme.accentText)
        .frame(minHeight: 44)
      }
      LazyVGrid(columns: [GridItem(.adaptive(minimum: 50), spacing: 4)], spacing: 4) {
        ForEach(profilePalettes, id: \.self) { color in
          Button {
            draft.palette = color
          } label: {
            Circle()
              .fill(AgentColors(color).swatch)
              .frame(width: 30, height: 30)
              .overlay {
                if draft.palette == color {
                  Image(systemName: "checkmark").foregroundStyle(AgentColors(color).ink)
                }
              }
              .padding(4)
              .background(ChapchooTheme.surface, in: .circle)
              .overlay { Circle().strokeBorder(ChapchooTheme.border) }
              .frame(width: 44, height: 44)
              .overlay {
                if draft.palette == color {
                  Circle().strokeBorder(AgentColors(color).ink, lineWidth: 2)
                }
              }
          }
          .buttonStyle(.plain)
          .accessibilityLabel(color.capitalized)
          .accessibilityAddTraits(draft.palette == color ? .isSelected : [])
        }
      }
    }
  }
}

// The workspace view is replaced when the verified transport changes.
// Keep only the unresolved request, scoped to the original account and team.
@MainActor
final class PendingAgentCreations {
  private var values: [SessionScope: [String: AgentCreation]] = [:]

  subscript(_ active: ActiveClient) -> AgentCreation? {
    get { values[active.scope]?[active.workspace.id] }
    set { values[active.scope, default: [:]][active.workspace.id] = newValue }
  }

  func clear(_ scope: SessionScope) { values[scope] = nil }

  func finish(_ creation: AgentCreation, in active: ActiveClient) {
    if self[active]?.requestID == creation.requestID { self[active] = nil }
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

  private let creations: PendingAgentCreations

  init(active: ActiveClient, creations: PendingAgentCreations) {
    self.active = active
    self.creations = creations
    if let pending = creations[active] {
      pendingCreation = pending
      draft = pending.profile
      authenticationID = pending.authenticationID
      providerID = pending.providerID
      step = .profile
    }
  }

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
      creations[active] = creation
      do {
        let created = try await active.createAgent(creation)
        try Task.checkCancellation()
        creations.finish(creation, in: active)
        return created
      } catch is CancellationError {
        return nil
      } catch let failure as UnconfirmedAgentCreation where failure.requestID == creation.requestID
      {
        pendingCreation = creation
        error = String(localized: "The server has not confirmed this creation yet.")
        return nil
      } catch {
        if !Task.isCancelled { creations.finish(creation, in: active) }
        throw error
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
        creations.finish(creation, in: active)
        return id
      case .pending:
        if retry {
          do {
            let finished = try await active.createAgent(creation)
            try Task.checkCancellation()
            creations.finish(creation, in: active)
            return finished
          } catch let rejection as RPCError
            where
            [.invalidArgument, .alreadyExists, .failedPrecondition, .permissionDenied, .notFound]
            .contains(rejection.code)
          {
            try Task.checkCancellation()
            creations.finish(creation, in: active)
            pendingCreation = nil
            throw rejection
          }
        }
        error = String(localized: "The server has not confirmed this creation yet.")
        return nil
      case .removed:
        error = String(localized: "This Agent was created and has since been removed.")
        creations.finish(creation, in: active)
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

  init(
    active: ActiveClient, creations: PendingAgentCreations, onCreated: @escaping (String) -> Void
  ) {
    self.active = active
    self.onCreated = onCreated
    _flow = State(initialValue: AgentCreationModel(active: active, creations: creations))
  }

  var body: some View {
    NavigationStack {
      ChapchooSheetBody {
        VStack(alignment: .leading, spacing: 24) {
          Button("Agents", systemImage: "chevron.left") { dismiss() }
            .buttonStyle(ChapchooActionStyle(emphasis: .quiet))
          HStack(spacing: 6) {
            ForEach(Array(AgentCreationModel.Step.allCases.enumerated()), id: \.offset) {
              index, step in
              if index != 0 {
                Rectangle()
                  .fill(index <= stepIndex ? ChapchooTheme.accent : ChapchooTheme.border)
                  .frame(height: 1)
                  .frame(minWidth: 4)
              }
              wizardStep(index, step: step)
            }
          }
          stepHeading
          if let error = flow.error, flow.catalog != nil { ChapchooNotice(message: error) }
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
            Divider().padding(.top, 12)
            bottomActions
          } else if let error = flow.error {
            ChapchooRetryNotice(message: error) { Task { await flow.load() } }
          } else {
            ChapchooLoading("Loading environments…")
          }
        }
      }
      .navigationTitle("New Agent")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Close", systemImage: "xmark") { dismiss() }
            .labelStyle(.iconOnly)
            .accessibilityIdentifier("close-agent-creation")
        }
      }
      .sheet(isPresented: $modelSheet, onDismiss: { Task { await flow.loadConnections() } }) {
        ModelConnectionForm(active: active)
          .chapchooSheet()
      }
      .task {
        for await _ in active.changes.updates(.catalog) { await flow.load() }
      }
      .task {
        if let pending = flow.pendingCreation {
          await submit(.recover(pending, retry: false))
        }
      }
      .task(id: submissionRevision) {
        if let nextSubmission {
          self.nextSubmission = nil
          await submit(nextSubmission)
        }
      }
    }
  }

  private var stepIndex: Int { AgentCreationModel.Step.allCases.firstIndex(of: flow.step) ?? 0 }

  private var stepHeading: some View {
    let title: LocalizedStringKey
    let hint: LocalizedStringKey
    switch flow.step {
    case .environment:
      title = "Choose a computer."
      hint = "Choose a computer for your Agent."
    case .model:
      title = "Connect a model."
      hint = "Choose a connection for Codex."
    case .profile:
      title = "Name your Agent."
      hint = "Choose its profile image and color."
    }
    return VStack(alignment: .leading, spacing: 8) {
      Text(title).font(.title2.weight(.semibold))
      Text(hint).font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
    }
  }

  private func wizardStep(_ index: Int, step: AgentCreationModel.Step) -> some View {
    let title: LocalizedStringKey =
      switch step {
      case .environment: "Environment"
      case .model: "Model"
      case .profile: "Profile"
      }
    return HStack(spacing: 5) {
      Group {
        if index < stepIndex {
          Image(systemName: "checkmark").accessibilityHidden(true)
        } else {
          Text(index + 1, format: .number)
        }
      }
      .font(.subheadline.weight(.semibold))
      .foregroundStyle(index < stepIndex ? ChapchooTheme.onAccent : ChapchooTheme.ink)
      .frame(width: 34, height: 34)
      .background(index < stepIndex ? ChapchooTheme.accent : ChapchooTheme.selected, in: .circle)
      .overlay {
        if index == stepIndex { Circle().strokeBorder(ChapchooTheme.accent, lineWidth: 2) }
      }
      Text(title).font(.caption2.weight(.semibold))
    }
    .fixedSize(horizontal: true, vertical: false)
    .accessibilityElement(children: .combine)
    .accessibilityAddTraits(index == stepIndex ? .isSelected : [])
  }

  private func environments(_ catalog: AgentCatalog) -> some View {
    VStack(alignment: .leading, spacing: 16) {
      if !active.isMac { Label("Cloud", systemImage: "cloud").font(.subheadline) }
      if catalog.environments.isEmpty {
        Text("No Cloud computers are available.").foregroundStyle(ChapchooTheme.quiet)
      }
      ForEach(catalog.environments, id: \.id) { option in
        Button {
          flow.providerID = option.id
        } label: {
          HStack(spacing: 16) {
            Image(
              systemName: active.isMac
                ? "desktopcomputer" : (option.kind == .docker ? "shippingbox" : "hexagon")
            )
            .frame(width: 48, height: 48)
            .background(ChapchooTheme.surface, in: .rect(cornerRadius: 12))
            VStack(alignment: .leading, spacing: 4) {
              if !active.isMac { Text(providerTitle(option)).font(.body.weight(.semibold)) }
              Text(option.name).font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
            }
            Spacer(minLength: 0)
          }
          .padding(24)
          .chapchooCard(
            fill: flow.providerID == option.id ? ChapchooTheme.accentSoft : ChapchooTheme.canvas,
            border: ChapchooTheme.border
          )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(option.name)
        .accessibilityAddTraits(flow.providerID == option.id ? .isSelected : [])
      }
    }
  }

  private func providerTitle(_ option: Chapchoo_Computers_ProviderChoice) -> String {
    switch option.kind {
    case .docker: "Docker"
    case .kubernetes: "Kubernetes"
    default: String(localized: "Cloud Computer")
    }
  }

  private var models: some View {
    VStack(alignment: .leading, spacing: 16) {
      if let provider = flow.catalog?.environments.first(where: { $0.id == flow.providerID }) {
        Label(provider.name, systemImage: active.isMac ? "desktopcomputer" : "hexagon").font(
          .subheadline
        )
        .foregroundStyle(ChapchooTheme.quiet)
      }
      if active.isMac {
        Text("Manage model connections on your Mac.").font(.footnote).foregroundStyle(
          ChapchooTheme.quiet)
      } else {
        HStack {
          Spacer()
          Button("Connect Model", systemImage: "plus") { modelSheet = true }
            .buttonStyle(ChapchooActionStyle())
        }
      }
      ForEach(flow.connections) { connection in
        Button {
          flow.authenticationID = connection.id
        } label: {
          VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
              Image(.codexMark).resizable().scaledToFit().frame(width: 36, height: 36)
                .accessibilityHidden(true)
              Text(connection.kind == .openaiApiKey ? "Codex · API" : "Codex")
                .font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
            }
            Text(connection.name).font(.title3.weight(.semibold))
            if let createdAt = connection.createdAt {
              Text("Created: \(createdAt, format: .dateTime.year().month().day())")
                .font(.caption).foregroundStyle(ChapchooTheme.quiet)
            }
            Text(
              connection.email
                ?? (connection.kind == .openaiApiKey
                  ? String(localized: "OpenAI API key") : String(localized: "ChatGPT"))
            )
            .font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
            Text(connection.kind == .openaiApiKey ? "Unverified" : "Registered")
              .font(.caption.weight(.semibold))
              .padding(.horizontal, 8).padding(.vertical, 3)
              .foregroundStyle(
                connection.kind == .openaiApiKey ? ChapchooTheme.warning : AgentColors("sage").ink
              )
              .background(
                connection.kind == .openaiApiKey
                  ? ChapchooTheme.warningSoft : AgentColors("sage").surface, in: .capsule)
            if flow.authenticationID == connection.id {
              Label("Selected", systemImage: "checkmark")
                .font(.subheadline)
                .foregroundStyle(ChapchooTheme.quiet)
            }
          }
          .frame(maxWidth: .infinity, alignment: .leading)
          .padding(24)
          .chapchooCard(
            fill: ChapchooTheme.surface,
            border: flow.authenticationID == connection.id
              ? ChapchooTheme.accentText : ChapchooTheme.border
          )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(connection.name)
        .accessibilityAddTraits(flow.authenticationID == connection.id ? .isSelected : [])
      }
    }
  }

  @ViewBuilder private var bottomActions: some View {
    ChapchooActionPair {
      Button(flow.step == .environment ? "Cancel" : "Back") {
        switch flow.step {
        case .environment: dismiss()
        case .model: flow.step = .environment
        case .profile: flow.step = .model
        }
      }
      .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    } trailing: {
      switch flow.step {
      case .environment:
        Button("Continue", systemImage: "chevron.right") { flow.step = .model }
          .buttonStyle(ChapchooActionStyle()).disabled(flow.providerID.isEmpty)
      case .model:
        Button("Continue", systemImage: "chevron.right") { flow.step = .profile }
          .buttonStyle(ChapchooActionStyle()).disabled(flow.authenticationID.isEmpty)
      case .profile:
        if flow.creating {
          ProgressView("Creating Agent…")
        } else if let creation = flow.pendingCreation {
          ChapchooStack(gap: .related) {
            Button("Check Creation Result", systemImage: "arrow.clockwise") {
              request(.recover(creation, retry: false))
            }
            .buttonStyle(ChapchooActionStyle())
            Button("Retry This Creation") { request(.recover(creation, retry: true)) }
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          }
        } else {
          Button("Create Agent", systemImage: "chevron.right") { request(.create) }
            .buttonStyle(ChapchooActionStyle())
            .disabled(
              flow.draft.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                || flow.draft.handle.isEmpty
                || flow.draft.mascot.isEmpty)
        }
      }
    }
    .disabled(flow.creating)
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
      ChapchooSheetForm {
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
          ChapchooLoading("Waiting for sign-in…")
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
