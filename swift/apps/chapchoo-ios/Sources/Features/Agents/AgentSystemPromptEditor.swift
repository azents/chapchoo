import SwiftUI

struct AgentSystemPromptEditor: View {
  private enum ReadPhase: Equatable {
    case loading, failed, ready
  }

  let active: ActiveClient
  let agentID: String
  @Environment(\.dismiss) private var dismiss
  @State private var phase = ReadPhase.loading
  @State private var retry = 0
  @State private var draft = ""
  @State private var saving = false
  @State private var saveFailed = false

  private var validation: String? {
    if draft.utf8.count > 16 * 1024 {
      return String(localized: "The system prompt must be no more than 16 KiB of UTF-8 text.")
    }
    if draft.contains("\0") {
      return String(localized: "The system prompt cannot contain a null character.")
    }
    return nil
  }

  var body: some View {
    NavigationStack {
      Group {
        switch phase {
        case .loading:
          ProgressView("Loading system prompt…")
        case .failed:
          VStack(spacing: ChapchooMetrics.smallSpacing) {
            ChapchooNotice(message: String(localized: "The system prompt could not be loaded."))
            Button("Try again") { retry += 1 }
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          }
        case .ready:
          VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
            Text("Instructions").font(.subheadline.weight(.semibold))
            TextEditor(text: $draft)
              .font(.body)
              .scrollContentBackground(.hidden)
              .padding(ChapchooMetrics.smallSpacing)
              .chapchooCard(fill: ChapchooTheme.surface)
              .accessibilityLabel("Instructions")
              .accessibilityIdentifier("system-prompt-instructions")
              .disabled(saving)
              .onChange(of: draft) { saveFailed = false }
            if let validation {
              ChapchooNotice(message: validation)
            } else if saveFailed {
              ChapchooNotice(
                message: String(
                  localized: "The system prompt could not be saved. Your text is retained.")
              )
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
          Button("Close") { dismiss() }.disabled(saving)
        }
        ToolbarItem(placement: .confirmationAction) {
          if saving {
            ProgressView().accessibilityLabel("Saving system prompt")
          } else {
            Button("Save", action: save)
              .disabled(phase != .ready || validation != nil)
          }
        }
      }
      .task(id: retry) { await read() }
    }
    .interactiveDismissDisabled(saving)
  }

  private func read() async {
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

  private func save() {
    guard phase == .ready, !saving, validation == nil else { return }
    saving = true
    saveFailed = false
    let content = draft
    Task {
      defer { saving = false }
      do {
        try await active.saveSystemPrompt(agentID: agentID, content: content)
        dismiss()
      } catch {
        saveFailed = true
      }
    }
  }
}
