import Observation
import SwiftUI

@MainActor
@Observable
private final class AgentSystemPromptModel {
  enum ReadPhase: Equatable {
    case loading, failed, ready
  }

  private let active: ActiveClient
  private let agentID: String
  private(set) var phase = ReadPhase.loading
  private(set) var readAttempt = 0
  private(set) var saving = false
  private var saveFailed = false
  var draft = "" {
    didSet { saveFailed = false }
  }

  init(active: ActiveClient, agentID: String) {
    self.active = active
    self.agentID = agentID
  }

  private var validation: String? {
    if draft.utf8.count > 16 * 1024 {
      return String(localized: "The system prompt must be no more than 16 KiB of UTF-8 text.")
    }
    if draft.contains("\0") {
      return String(localized: "The system prompt cannot contain a null character.")
    }
    return nil
  }

  var canSave: Bool {
    phase == .ready && !saving && validation == nil
  }

  var notice: String? {
    if let validation { return validation }
    if saveFailed {
      return String(localized: "The system prompt could not be saved. Your text is retained.")
    }
    return nil
  }

  func retryRead() {
    readAttempt += 1
  }

  func read() async {
    phase = .loading
    do {
      let saved = try await active.systemPrompt(agentID: agentID)
      try Task.checkCancellation()
      draft = saved
      phase = .ready
    } catch {
      if !Task.isCancelled { phase = .failed }
    }
  }

  func save(onSaved: @escaping @MainActor () -> Void) {
    guard canSave else { return }
    saving = true
    saveFailed = false
    let content = draft
    Task {
      defer { saving = false }
      do {
        try await active.saveSystemPrompt(agentID: agentID, content: content)
        onSaved()
      } catch {
        saveFailed = true
      }
    }
  }
}

struct AgentSystemPromptEditor: View {
  @Environment(\.dismiss) private var dismiss
  @State private var model: AgentSystemPromptModel

  init(active: ActiveClient, agentID: String) {
    _model = State(initialValue: AgentSystemPromptModel(active: active, agentID: agentID))
  }

  var body: some View {
    @Bindable var editor = model
    NavigationStack {
      Group {
        switch model.phase {
        case .loading:
          ProgressView("Loading system prompt…")
        case .failed:
          VStack(spacing: ChapchooMetrics.smallSpacing) {
            ChapchooNotice(message: String(localized: "The system prompt could not be loaded."))
            Button("Try again", action: model.retryRead)
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          }
        case .ready:
          VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
            Text("Instructions").font(.subheadline.weight(.semibold))
            TextEditor(text: $editor.draft)
              .font(.body)
              .scrollContentBackground(.hidden)
              .padding(ChapchooMetrics.smallSpacing)
              .chapchooCard(fill: ChapchooTheme.surface)
              .background(KeyboardInputRegion())
              .accessibilityLabel("Instructions")
              .accessibilityIdentifier("system-prompt-instructions")
              .disabled(model.saving)
            if let notice = model.notice {
              ChapchooNotice(message: notice)
            }
          }
        }
      }
      .frame(maxWidth: ChapchooMetrics.readingMeasure, maxHeight: .infinity)
      .padding(ChapchooTheme.sheetInset)
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .chapchooCanvas()
      .navigationTitle("System prompt")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Close") { dismiss() }.disabled(model.saving)
        }
        ToolbarItem(placement: .confirmationAction) {
          if model.saving {
            ProgressView().accessibilityLabel("Saving system prompt")
          } else {
            Button("Save") { model.save { dismiss() } }
              .disabled(!model.canSave)
          }
        }
      }
      .task(id: model.readAttempt) { await model.read() }
    }
    .interactiveDismissDisabled(model.saving)
  }
}
