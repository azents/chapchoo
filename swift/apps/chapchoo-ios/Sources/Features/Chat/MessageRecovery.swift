import SwiftUI

struct MessageRecovery: View {
  let item: OutgoingMessage
  let model: ChatModel
  @State private var choosing = false
  @Environment(\.dynamicTypeSize) private var textSize

  var body: some View {
    switch item.recovery {
    case nil:
      EmptyView()
    case .resume:
      if let input = item.input {
        Button("Resume", systemImage: "play") { model.resumePending(input) }
          .buttonStyle(ChapchooMessageActionStyle())
          .disabled(!model.connected || model.inputBusy(item))
      }
    case .choose:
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
      .disabled(model.inputBusy(item))
      .sheet(isPresented: $choosing, content: actions)
    }
  }

  private func actions() -> some View {
    NavigationStack {
      ChapchooSheetBody {
        VStack(spacing: ChapchooMetrics.mediumSpacing) {
          Text(item.text)
            .font(.subheadline).foregroundStyle(ChapchooTheme.muted)
            .lineLimit(2).frame(maxWidth: .infinity, alignment: .leading).padding(.bottom, 4)
          if item.input?.mayHaveBeenDelivered == true {
            Text("This message may have been delivered. Check the conversation history.").font(
              .footnote)
          }
          Button {
            choosing = false
            model.retryPending(item)
          } label: {
            Label("Send Again", systemImage: "arrow.up").frame(maxWidth: .infinity)
          }
          .buttonStyle(ChapchooActionStyle())
          .disabled(!model.canSend)
          Button(role: .destructive) {
            choosing = false
            model.deletePending(item)
          } label: {
            Label("Remove", systemImage: "trash").frame(maxWidth: .infinity)
          }
          .buttonStyle(ChapchooActionStyle(emphasis: .destructive))
          .disabled(item.stored == nil && !model.verifiedConnection)
        }
        .disabled(model.inputBusy(item))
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
