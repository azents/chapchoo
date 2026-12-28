import Observation
import SwiftUI

@MainActor
@Observable
private final class ExecutionSettingsModel {
  private let active: ActiveClient
  var managesRuntime: Bool { !active.isMac }
  private let snapshot: ChatSnapshot
  private(set) var settings: AgentExecutionSettings?
  var modelID = ""
  var effort = ""
  var speed = Chapchoo_Conversations_ModelSpeed.unspecified
  var permission = Chapchoo_Conversations_PermissionMode.approveForMe
  var managed = true
  var path = ""
  private(set) var busy = false
  private(set) var error: String?

  init(active: ActiveClient, snapshot: ChatSnapshot) {
    self.active = active
    self.snapshot = snapshot
  }

  func selectedEfforts(_ settings: AgentExecutionSettings) -> [String] {
    settings.model.options.choices.first(where: { $0.id == modelID })?.capabilities.efforts ?? []
  }

  func selectedSpeeds(_ settings: AgentExecutionSettings)
    -> [Chapchoo_Conversations_ModelSpeed]
  {
    settings.model.options.choices.first(where: { $0.id == modelID })?.capabilities.speeds ?? []
  }

  func availablePermissions(_ settings: AgentExecutionSettings)
    -> [Chapchoo_Conversations_PermissionMode]
  {
    [.approveForMe, .fullAccess, .askForApproval].filter(
      settings.model.options.permissionModes.contains)
  }

  private func effectivePermission(_ settings: AgentExecutionSettings)
    -> Chapchoo_Conversations_PermissionMode
  {
    let model = settings.model
    return defaultPermission(
      saved: model.savedTuning.hasPermissionMode ? model.savedTuning.permissionMode : nil,
      options: model.options.permissionModes) ?? .approveForMe
  }

  @ObservationIgnored private var revision = 0
  @ObservationIgnored private var pending = false

  func observe() async {
    for await _ in active.changes.updates(.agent(snapshot.record.agent.id)) {
      if busy {
        pending = true
      } else {
        await load(preservingDraft: true)
      }
    }
  }

  func load(preservingDraft: Bool = false) async {
    revision += 1
    let request = revision
    error = nil
    do {
      let result = try await active.executionSettings(snapshot)
      guard request == revision else { return }
      try Task.checkCancellation()
      let keepDraft =
        preservingDraft && settings != nil
        && (modelID != settings?.model.current.id || effort != settings?.model.savedTuning.effort
          || speed != settings?.model.savedTuning.speed
          || path != settings?.supply.supply.existingCodexPath
          || managed != settings?.supply.supply.existingCodexPath.isEmpty
          || permission != settings.map(effectivePermission))
      settings = result
      if keepDraft { return }
      let model = result.model
      modelID = model.hasCurrent ? model.current.id : ""
      effort = model.savedTuning.effort
      speed = model.savedTuning.speed
      permission = effectivePermission(result)
      managed = result.supply.supply.existingCodexPath.isEmpty
      path = result.supply.supply.existingCodexPath
    } catch is CancellationError {
      return
    } catch {
      if request == revision { self.error = ClientModel.message(error) }
    }
  }

  func canSaveModel(_ settings: AgentExecutionSettings) -> Bool {
    let current = settings.model
    let tuning = current.savedTuning
    return !busy && current.hasTarget
      && current.options.choices.contains(where: { $0.id == modelID })
      && (modelID != current.current.id || effort != tuning.effort || speed != tuning.speed)
  }

  func canSavePermission(_ settings: AgentExecutionSettings) -> Bool {
    !busy && settings.model.hasTarget && availablePermissions(settings).contains(permission)
      && permission != effectivePermission(settings)
  }

  func saveModel(_ settings: AgentExecutionSettings) async {
    guard canSaveModel(settings) else { return }
    await save(
      .model(
        id: modelID, effort: effort.isEmpty ? nil : effort,
        speed: speed == .unspecified ? nil : speed), settings: settings)
  }

  func savePermission(_ settings: AgentExecutionSettings) async {
    guard canSavePermission(settings) else { return }
    await save(.permission(permission), settings: settings)
  }

  private func finishSave() async {
    busy = false
    if pending && !Task.isCancelled {
      pending = false
      await load(preservingDraft: true)
    }
  }

  private func save(_ edit: ExecutionModelEdit, settings: AgentExecutionSettings) async {
    busy = true
    error = nil
    revision += 1
    do {
      let model = try await active.saveExecutionModel(
        agent: snapshot.record.agent, model: settings.model, edit: edit)
      try Task.checkCancellation()
      self.settings = AgentExecutionSettings(
        model: model, supply: settings.supply, appliedSupply: settings.appliedSupply,
        instructions: settings.instructions)
    } catch {
      if !Task.isCancelled { self.error = ClientModel.message(error) }
    }
    await finishSave()
  }

  func saveSupply(_ settings: AgentExecutionSettings) async {
    busy = true
    revision += 1
    do {
      var supply = Chapchoo_Conversations_HarnessSupply()
      supply.choice = managed ? .managed(.init()) : .existingCodexPath(path)
      try await active.saveExecutionSupply(
        agent: snapshot.record.agent, settings: settings, supply: supply)
      await load()
    } catch {
      if !Task.isCancelled { self.error = ClientModel.message(error) }
    }
    await finishSave()
  }
}

struct ChatSettingsView: View {
  enum Page: Hashable {
    case all, model, permission, runtime, prompt

    var title: LocalizedStringKey {
      switch self {
      case .all: "Execution Settings"
      case .model: "Model"
      case .permission: "Permission Mode"
      case .runtime: "Codex Runtime"
      case .prompt: "Applied System Prompt"
      }
    }
  }

  let page: Page
  @Environment(\.dismiss) private var dismiss
  @State private var editor: ExecutionSettingsModel

  init(active: ActiveClient, snapshot: ChatSnapshot, page: Page = .all) {
    self.page = page
    _editor = State(initialValue: ExecutionSettingsModel(active: active, snapshot: snapshot))
  }

  var body: some View {
    NavigationStack {
      ChapchooSheetForm {
        if let error = editor.error, editor.settings != nil { ChapchooNotice(message: error) }
        if let settings = editor.settings {
          if page == .all || page == .model {
            modelSection(settings).listRowBackground(ChapchooTheme.surfaceWarm)
          }
          if page == .all || page == .permission {
            permissionSection(settings).listRowBackground(ChapchooTheme.surfaceWarm)
          }
          if editor.managesRuntime && (page == .all || page == .runtime) {
            supplySection(settings).listRowBackground(ChapchooTheme.surfaceWarm)
          }
          if page == .all || page == .prompt {
            Section("Applied System Prompt") {
              if let instructions = settings.instructions {
                Text(instructions).textSelection(.enabled)
              } else {
                Text("There is no applied prompt.").foregroundStyle(.secondary)
              }
            }
          }
        } else if let error = editor.error {
          ChapchooRetryNotice(message: error) { Task { await editor.load() } }
        } else {
          ChapchooLoading("Loading execution settings…")
        }
      }
      .navigationTitle(page.title)
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Done") { dismiss() } }
      .task { await editor.observe() }
    }
  }

  private func modelSection(_ settings: AgentExecutionSettings) -> some View {
    let selected = settings.model.options.choices.first { $0.id == editor.modelID }
    return Section("Model") {
      Picker("Model", selection: $editor.modelID) {
        if editor.modelID.isEmpty { Text("Default").tag("") }
        ForEach(settings.model.options.choices, id: \.id) { choice in
          Text(choice.label).tag(choice.id)
        }
      }
      .onChange(of: editor.modelID) {
        if !editor.selectedEfforts(settings).contains(editor.effort) { editor.effort = "" }
        if !editor.selectedSpeeds(settings).contains(editor.speed) { editor.speed = .unspecified }
      }
      if let selected, !selected.capabilities.efforts.isEmpty {
        Picker("Reasoning", selection: $editor.effort) {
          Text("Default").tag("")
          ForEach(selected.capabilities.efforts, id: \.self) { value in
            Text(value.capitalized).tag(value)
          }
        }
      }
      if let selected, !selected.capabilities.speeds.isEmpty {
        Picker("Speed", selection: $editor.speed) {
          Text("Default").tag(Chapchoo_Conversations_ModelSpeed.unspecified)
          ForEach(selected.capabilities.speeds, id: \.rawValue) { value in
            Text(speedTitle(value)).tag(value)
          }
        }
      }
      Button("Save Model Settings") { Task { await editor.saveModel(settings) } }
        .buttonStyle(ChapchooActionStyle())
        .disabled(!editor.canSaveModel(settings))
    }
    .disabled(editor.busy)
  }

  @ViewBuilder
  private func permissionSection(_ settings: AgentExecutionSettings) -> some View {
    let permissions = editor.availablePermissions(settings)
    if !permissions.isEmpty {
      Section("Permissions") {
        Picker("Permission Mode", selection: $editor.permission) {
          ForEach(permissions, id: \.rawValue) { value in
            Text(permissionTitle(value)).tag(value)
          }
        }
        Button("Save Permission Mode") { Task { await editor.savePermission(settings) } }
          .buttonStyle(ChapchooActionStyle())
          .disabled(!editor.canSavePermission(settings))
      }
      .disabled(editor.busy)
    }
  }

  private func supplySection(_ settings: AgentExecutionSettings) -> some View {
    Section("Codex Runtime") {
      if let applied = settings.appliedSupply {
        LabeledContent(
          "Applied",
          value: applied.existingCodexPath.isEmpty
            ? String(localized: "Managed Codex") : applied.existingCodexPath)
      }
      Toggle("Use Managed Codex", isOn: $editor.managed)
      if !editor.managed {
        TextField("Codex path on the Computer", text: $editor.path)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
      }
      Button("Save Runtime") { Task { await editor.saveSupply(settings) } }
        .buttonStyle(ChapchooActionStyle())
        .disabled(editor.busy || (!editor.managed && !editor.path.hasPrefix("/")))
    }
    .disabled(editor.busy)
  }

}

func defaultPermission(
  saved: Chapchoo_Conversations_PermissionMode?, options: [Chapchoo_Conversations_PermissionMode]
) -> Chapchoo_Conversations_PermissionMode? {
  if let saved, options.contains(saved) { return saved }
  return [.approveForMe, .fullAccess, .askForApproval].first(where: options.contains)
}

private func permissionTitle(_ value: Chapchoo_Conversations_PermissionMode) -> String {
  switch value {
  case .approveForMe: String(localized: "Approve for Me")
  case .fullAccess: String(localized: "Full Access")
  case .askForApproval: String(localized: "Ask for Approval")
  default: String(localized: "Default")
  }
}

private func speedTitle(_ value: Chapchoo_Conversations_ModelSpeed) -> String {
  switch value {
  case .standard: String(localized: "Standard")
  case .fast: String(localized: "Fast")
  case .ultrafast: String(localized: "Ultra Fast")
  default: String(localized: "Default")
  }
}
