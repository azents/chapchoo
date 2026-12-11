import Observation
import SwiftUI

@MainActor
@Observable
private final class ExecutionSettingsModel {
  private let active: ActiveClient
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

  func load() async {
    error = nil
    do {
      let result = try await active.executionSettings(snapshot)
      try Task.checkCancellation()
      settings = result
      let model = result.model
      modelID = model.hasCurrent ? model.current.id : ""
      effort = model.savedTuning.effort
      speed = model.savedTuning.speed
      permission =
        defaultPermission(
          saved: model.savedTuning.hasPermissionMode ? model.savedTuning.permissionMode : nil,
          options: result.model.options.permissionModes) ?? .approveForMe
      managed = result.supply.supply.existingCodexPath.isEmpty
      path = result.supply.supply.existingCodexPath
    } catch is CancellationError {
      return
    } catch {
      self.error = ClientModel.message(error)
    }
  }

  func saveModel(_ settings: AgentExecutionSettings) async {
    busy = true
    defer { busy = false }
    do {
      var tuning = Chapchoo_Conversations_ModelTuning()
      if !effort.isEmpty { tuning.effort = effort }
      if speed != .unspecified { tuning.speed = speed }
      if availablePermissions(settings).contains(permission) { tuning.permissionMode = permission }
      try await active.saveExecutionModel(
        agent: snapshot.record.agent, settings: settings, modelID: modelID, tuning: tuning)
      await load()
    } catch {
      if !Task.isCancelled { self.error = ClientModel.message(error) }
    }
  }

  func saveSupply(_ settings: AgentExecutionSettings) async {
    busy = true
    defer { busy = false }
    do {
      var supply = Chapchoo_Conversations_HarnessSupply()
      supply.choice = managed ? .managed(.init()) : .existingCodexPath(path)
      try await active.saveExecutionSupply(
        agent: snapshot.record.agent, settings: settings, supply: supply)
      await load()
    } catch {
      if !Task.isCancelled { self.error = ClientModel.message(error) }
    }
  }
}

struct ChatSettingsView: View {
  @Environment(\.dismiss) private var dismiss
  @State private var editor: ExecutionSettingsModel

  init(active: ActiveClient, snapshot: ChatSnapshot) {
    _editor = State(initialValue: ExecutionSettingsModel(active: active, snapshot: snapshot))
  }

  var body: some View {
    NavigationStack {
      Form {
        if let error = editor.error { Text(error).foregroundStyle(.secondary) }
        if let settings = editor.settings {
          modelSection(settings)
          supplySection(settings)
          Section("Applied System Prompt") {
            if let instructions = settings.instructions {
              Text(instructions).textSelection(.enabled)
            } else {
              Text("There is no applied prompt.").foregroundStyle(.secondary)
            }
          }
        } else if editor.error != nil {
          Button("Try Again") { Task { await editor.load() } }
        } else {
          ProgressView("Loading execution settings…")
        }
      }
      .chapchooCanvas()
      .navigationTitle("Execution Settings")
      .toolbar { Button("Done") { dismiss() } }
      .task { await editor.load() }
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
      if !editor.availablePermissions(settings).isEmpty {
        Picker("Permission Mode", selection: $editor.permission) {
          ForEach(editor.availablePermissions(settings), id: \.rawValue) { value in
            Text(permissionTitle(value)).tag(value)
          }
        }
      }
      Button("Save Model Settings") { Task { await editor.saveModel(settings) } }
        .disabled(editor.busy || !settings.model.hasTarget)
    }
    .disabled(editor.busy)
  }

  private func supplySection(_ settings: AgentExecutionSettings) -> some View {
    Section("Codex Runtime") {
      if let applied = settings.appliedSupply {
        LabeledContent(
          "Applied",
          value: applied.existingCodexPath.isEmpty ? "Managed Codex" : applied.existingCodexPath)
      }
      Toggle("Use Managed Codex", isOn: $editor.managed)
      if !editor.managed {
        TextField("Codex path on the Computer", text: $editor.path)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
      }
      Button("Save Runtime") { Task { await editor.saveSupply(settings) } }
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
