import SwiftUI
import UIKit
import UniformTypeIdentifiers

@MainActor
struct PastedFile {
  let provider: NSItemProvider
  let type: UTType
  nonisolated let name: String

  init?(_ provider: NSItemProvider) {
    let types = provider.registeredContentTypes
    let suggested = provider.suggestedName.map { ($0 as NSString).lastPathComponent } ?? ""
    let namedFile = !(suggested as NSString).pathExtension.isEmpty
    let fileURL = types.contains(.fileURL)
    // A copied link or rich text can also supply HTML and plain text.
    let content = types.first { type in
      guard type.conforms(to: .data), !type.conforms(to: .url) else { return false }
      if fileURL || namedFile { return true }
      if type.conforms(to: .text) || type.conforms(to: .rtf) { return false }
      return type.conforms(to: .image) || type.conforms(to: .audiovisualContent)
        || type.conforms(to: .pdf) || type.conforms(to: .archive) || type == .data
    }
    guard let type = content ?? (fileURL ? .fileURL : nil) else { return nil }
    self.provider = provider
    self.type = type
    let base = suggested.isEmpty ? (type.conforms(to: .image) ? "Photo" : "File") : suggested
    if !namedFile, let ext = type.preferredFilenameExtension, type != .fileURL {
      name = base + "." + ext
    } else {
      name = base
    }
  }

  func withFile<T: Sendable>(_ body: @Sendable (URL) async throws -> T) async throws -> T {
    if type == .fileURL {
      let url: URL = try await withCheckedThrowingContinuation { continuation in
        _ = provider.loadObject(ofClass: URL.self) { url, error in
          if let url, url.isFileURL {
            continuation.resume(returning: url)
          } else {
            continuation.resume(throwing: error ?? UploadIssue.failed)
          }
        }
      }
      try Task.checkCancellation()
      return try await AttachmentSelection.file(url).withFile(body)
    }
    let path = URL.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: path) }
    try await withCheckedThrowingContinuation {
      (continuation: CheckedContinuation<Void, any Error>) in
      provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, error in
        do {
          guard let url else { throw error ?? UploadIssue.failed }
          let values = try url.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
          guard values.isRegularFile == true, let size = values.fileSize else {
            throw UploadIssue.failed
          }
          guard size <= ChatUpload.byteLimit else { throw UploadIssue.tooLarge }
          // The provider deletes its file when this callback returns.
          try FileManager.default.copyItem(at: url, to: path)
          continuation.resume()
        } catch {
          continuation.resume(throwing: error)
        }
      }
    }
    try Task.checkCancellation()
    return try await body(path)
  }
}

final class ChatTextView: UITextView {
  var attach: ([AttachmentSelection]) -> Void = { _ in }

  var attachmentPasteboard = UIPasteboard.general

  override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
    // The keyboard suggestion and edit menu check this action before calling paste.
    // Check metadata only. Read the providers after the user chooses Paste.
    if action == #selector(paste(_:)), isEditable,
      attachmentPasteboard.hasImages
        || attachmentPasteboard.contains(pasteboardTypes: [UTType.fileURL.identifier])
    {
      return true
    }
    return super.canPerformAction(action, withSender: sender)
  }

  override func canPaste(_ itemProviders: [NSItemProvider]) -> Bool {
    (isEditable && itemProviders.contains { PastedFile($0) != nil })
      || super.canPaste(itemProviders)
  }

  override func paste(_ sender: Any?) {
    if !attachFiles(attachmentPasteboard.itemProviders) { super.paste(sender) }
  }

  override func paste(itemProviders: [NSItemProvider]) {
    if !attachFiles(itemProviders) { super.paste(itemProviders: itemProviders) }
  }

  private func attachFiles(_ providers: [NSItemProvider]) -> Bool {
    let files = providers.compactMap { PastedFile($0) }
    guard !files.isEmpty else { return false }
    attach(files.map(AttachmentSelection.pasted))
    return true
  }
}

struct ChatEditor: UIViewRepresentable {
  @Binding var text: String
  @Binding var focused: Bool
  let label: String
  let attach: ([AttachmentSelection]) -> Void

  func makeCoordinator() -> Coordinator { Coordinator(self) }

  func makeUIView(context: Context) -> ChatTextView {
    let view = ChatTextView()
    view.delegate = context.coordinator
    view.backgroundColor = .clear
    view.font = .preferredFont(forTextStyle: .body)
    view.adjustsFontForContentSizeCategory = true
    view.textContainerInset = .zero
    view.textContainer.lineFragmentPadding = 0
    view.pasteConfiguration = UIPasteConfiguration(acceptableTypeIdentifiers: [
      UTType.data.identifier
    ])
    view.accessibilityIdentifier = "message-composer"
    return view
  }

  func updateUIView(_ view: ChatTextView, context: Context) {
    context.coordinator.editor = self
    view.attach = attach
    view.accessibilityLabel = label
    if view.text != text, view.markedTextRange == nil { view.text = text }
    if !focused, view.isFirstResponder { view.resignFirstResponder() }
  }

  func sizeThatFits(_ proposal: ProposedViewSize, uiView: ChatTextView, context: Context) -> CGSize?
  {
    guard let width = proposal.width, let font = uiView.font else { return nil }
    let size = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude))
    return CGSize(
      width: width, height: min(ceil(font.lineHeight * 6), max(ceil(font.lineHeight), size.height)))
  }

  final class Coordinator: NSObject, UITextViewDelegate {
    var editor: ChatEditor
    init(_ editor: ChatEditor) { self.editor = editor }
    func textViewDidChange(_ textView: UITextView) { editor.text = textView.text }
    func textViewDidBeginEditing(_ textView: UITextView) { editor.focused = true }
    func textViewDidEndEditing(_ textView: UITextView) { editor.focused = false }
  }
}
