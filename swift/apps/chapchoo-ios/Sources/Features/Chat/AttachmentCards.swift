import SwiftUI
import UniformTypeIdentifiers

struct AttachmentCards<Item, Row: View>: View {
  let files: [Item]
  let title: LocalizedStringKey
  var onDismiss: () -> Void = {}
  @ViewBuilder let row: (Item, Bool) -> Row
  @State private var expanded = false

  private var visibleCount: Int { 2 }

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      ForEach(Array(files.prefix(visibleCount).enumerated()), id: \.offset) { _, file in
        row(file, false)
      }
      if files.count > visibleCount {
        Button("+\(files.count - visibleCount) more") { expanded = true }
          .font(.subheadline.weight(.semibold))
          .frame(minHeight: ChapchooMetrics.touchTarget)
      }
    }
    .frame(maxWidth: 288, alignment: .leading)
    .sheet(isPresented: $expanded, onDismiss: onDismiss) {
      NavigationStack {
        ScrollView {
          LazyVStack(spacing: 8) {
            ForEach(Array(files.enumerated()), id: \.offset) { _, file in
              row(file, true)
            }
          }
          .padding(ChapchooTheme.sheetInset)
        }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
          ToolbarItem(placement: .confirmationAction) {
            Button("Close") { expanded = false }
          }
        }
        .chapchooCanvas()
      }
      .chapchooSheet()
    }
    .onChange(of: files.isEmpty) { if files.isEmpty { expanded = false } }
  }
}

struct AttachmentCard<Trailing: View>: View {
  let info: AttachmentInfo
  var failed = false
  @ViewBuilder let trailing: () -> Trailing

  var body: some View {
    HStack(spacing: 12) {
      Group {
        if let data = info.thumbnail, let image = UIImage(data: data) {
          Image(uiImage: image).resizable().scaledToFill()
        } else {
          let image = UTType(filenameExtension: info.fileType)?.conforms(to: .image) == true
          Image(systemName: failed ? "exclamationmark.triangle" : (image ? "photo" : "doc"))
            .foregroundStyle(failed ? ChapchooTheme.danger : ChapchooTheme.quiet)
        }
      }
      .frame(width: 32, height: 32)
      .background(ChapchooTheme.surface)
      .clipShape(.rect(cornerRadius: 6))
      .accessibilityHidden(true)
      VStack(alignment: .leading, spacing: 2) {
        Text(verbatim: info.name)
          .font(.subheadline.weight(.semibold))
          .foregroundStyle(ChapchooTheme.ink)
          .lineLimit(1).truncationMode(.middle)
        if failed {
          Text("Upload failed").font(.caption).foregroundStyle(ChapchooTheme.danger)
        } else if !info.details.isEmpty {
          Text(verbatim: info.details).font(.caption).foregroundStyle(ChapchooTheme.muted)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
      trailing()
    }
    .frame(minHeight: ChapchooMetrics.touchTarget)
    .padding(.vertical, 8)
    .padding(.leading, 12)
    .padding(.trailing, 6)
    .chapchooCard(
      fill: ChapchooTheme.surfaceWarm, border: failed ? ChapchooTheme.danger : ChapchooTheme.border,
      radius: ChapchooMetrics.controlRadius)
  }
}

struct DraftAttachments: View {
  let model: ChatModel

  var body: some View {
    if !model.uploads.isEmpty {
      AttachmentCards(files: model.uploads, title: "Selected attachments") { upload, _ in
        let failed = upload.issue != nil
        AttachmentCard(info: upload.info, failed: failed) {
          Button {
            model.removeUpload(upload)
          } label: {
            Image(systemName: "xmark")
              .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
              .contentShape(Rectangle())
          }
          .buttonStyle(.plain)
          .accessibilityLabel("Remove \(upload.info.name)")
          .disabled(model.working || model.unconfirmed != nil)
        }
      }
    }
    if let issue = model.attachmentIssue {
      Text(issue.message).font(.footnote).foregroundStyle(ChapchooTheme.danger)
    }
    if let progress = model.uploadProgress {
      VStack(alignment: .leading, spacing: 4) {
        HStack(spacing: 4) {
          if progress.completed == progress.total {
            Text("Uploads complete")
          } else {
            Text("Uploading attachments")
          }
          Text(verbatim: "· \(progress.completed) / \(progress.total)")
        }
        .font(.caption)
        ProgressView(value: progress.fraction).accessibilityLabel("Files uploaded")
      }
      .frame(maxWidth: 288)
    }
  }
}

struct ReceivedAttachments: View {
  let files: [ChatAttachment]
  let preview: (ChatAttachment) async -> Data?
  let open: (ChatAttachment) -> Void
  @State private var selected: ChatAttachment?

  var body: some View {
    AttachmentCards(files: files, title: "Attachments", onDismiss: openSelection) {
      file, expanded in
      ReceivedCard(file: file, preview: preview, fromList: expanded) {
        if expanded { selected = file } else { open(file) }
      }
      .id(file.id)
    }
  }

  private func openSelection() {
    guard let selected else { return }
    self.selected = nil
    open(selected)
  }

  private struct ReceivedCard: View {
    let file: ChatAttachment
    let preview: (ChatAttachment) async -> Data?
    let fromList: Bool
    let select: () -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var thumbnail: Data?

    var body: some View {
      Button {
        select()
        if fromList { dismiss() }
      } label: {
        AttachmentCard(info: AttachmentInfo(name: file.name, thumbnail: thumbnail)) {
          Image(systemName: "arrow.up.right.square").padding(.horizontal, 8)
        }
      }
      .buttonStyle(.plain)
      .task(id: file.id) {
        if file.hasPreview, let data = await preview(file), !Task.isCancelled {
          thumbnail = data
        }
      }
    }
  }
}
