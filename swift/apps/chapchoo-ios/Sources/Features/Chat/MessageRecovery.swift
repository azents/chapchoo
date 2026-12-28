import SwiftUI

struct MessageRecovery: View {
  let item: OutgoingMessage
  let model: ChatModel
  @State private var choosing = false
  @Environment(\.dynamicTypeSize) private var textSize

  private var unavailable: Bool {
    model.working || !model.connected || model.activityReadFailed
  }

  var body: some View {
    switch item.recovery {
    case nil:
      EmptyView()
    case .edit:
      HStack(spacing: ChapchooMetrics.smallSpacing) {
        Label("Delivery failed", systemImage: "exclamationmark.circle")
          .font(.caption).foregroundStyle(ChapchooTheme.danger)
        Button("Edit", systemImage: "pencil") { model.editRejected(item) }
          .buttonStyle(ChapchooMessageActionStyle())
          .disabled(!model.draft.isEmpty || !model.uploads.isEmpty || model.working)
      }
    case .resume:
      if let input = item.input {
        Button("Resume", systemImage: "play") { model.resumePending(input) }
          .buttonStyle(ChapchooMessageActionStyle())
          .disabled(unavailable)
      }
    case .choose:
      if let input = item.input {
        if input.mayHaveBeenDelivered {
          Text("This message may have been delivered. Check the conversation history.")
            .font(.footnote).foregroundStyle(ChapchooTheme.muted)
        }
        Button {
          choosing = true
        } label: {
          HStack(spacing: 6) {
            Image(systemName: "exclamationmark.circle.fill").accessibilityHidden(true)
            Text("Delivery failed")
            Image(systemName: "chevron.down").font(.caption2.weight(.semibold))
              .accessibilityHidden(true)
          }
        }
        .buttonStyle(ChapchooMessageActionStyle(failure: true))
        .disabled(unavailable)
        .sheet(isPresented: $choosing) {
          actions(for: input)
        }
      }
    }
  }

  private func actions(for input: PendingChatInput) -> some View {
    NavigationStack {
      ChapchooSheetBody {
        VStack(spacing: ChapchooMetrics.mediumSpacing) {
          Text(item.text)
            .font(.subheadline).foregroundStyle(ChapchooTheme.muted)
            .lineLimit(2).frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 4)
          if input.mayHaveBeenDelivered {
            Text("This message may have been delivered. Check the conversation history.").font(
              .footnote)
          }
          Button {
            choosing = false
            model.retryPending(input)
          } label: {
            Label("Send Again", systemImage: "arrow.up").frame(maxWidth: .infinity)
          }
          .buttonStyle(ChapchooActionStyle())
          .disabled(!model.canSend)
          Button(role: .destructive) {
            choosing = false
            model.deletePending(input)
          } label: {
            Label("Remove", systemImage: "trash").frame(maxWidth: .infinity)
          }
          .buttonStyle(ChapchooActionStyle(emphasis: .destructive))
        }
        .disabled(unavailable)
      }
      .navigationTitle("Delivery failed")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        ToolbarItem(placement: .cancellationAction) {
          Button("Close", systemImage: "xmark") { choosing = false }
        }
      }
    }
    .presentationDetents(textSize.isAccessibilitySize ? [.large] : [.height(243), .large])
    .presentationDragIndicator(.visible)
    .chapchooSheet()
  }
}
