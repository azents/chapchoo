import Foundation
import GRPCCore
import Testing
import UIKit
import UniformTypeIdentifiers

@testable import Chapchoo

@Test func uploadsKeepSelectionOrderAndBlockPartialSend() {
  let info = AttachmentInfo(name: "Photo.png", size: 1024)
  var files = [ChatUpload(info: info), ChatUpload(info: info), ChatUpload(info: info)]
  #expect(Set(files.map(\.id)).count == 3)
  #expect(files.readyIDs == nil)
  files[0].phase = .ready(ChatUploadReceipt(id: "one", conversationID: "chat"))
  files[1].phase = .failed(.tooLarge)
  files[2].phase = .uploading(99)
  let progress = UploadProgress(files[...])
  #expect(progress.completed == 1)
  #expect(progress.total == 3)
  #expect(progress.fraction > 0.66 && progress.fraction < 0.67)
  #expect(files.uploadIssue == .tooLarge)
  #expect(files.readyIDs == nil)
  files[2].phase = .ready(ChatUploadReceipt(id: "three", conversationID: "chat"))
  #expect(files.readyIDs == nil)
  files.remove(at: 1)
  #expect(files.readyIDs == ["one", "three"])
  #expect(UploadProgress(files[...]).fraction == 1)
  #expect(files.uploadIssue == nil)
  var state = ChatReadState()
  state.uploads = files
  state.enqueue(
    PreparedInput(
      requestID: "req", conversationID: "chat", text: "Hi", uploads: files.readyIDs ?? []))
  #expect(state.outgoing.first?.fileDetails.map(\.size) == [1024, 1024])
  #expect(state.uploads.isEmpty)
}

@Test func interruptedUploadsKeepCompletedFiles() {
  let info = AttachmentInfo(name: "draft.pdf")
  var files = [
    ChatUpload(info: info, phase: .ready(ChatUploadReceipt(id: "a", conversationID: "chat"))),
    ChatUpload(info: info, phase: .uploading(30)),
    ChatUpload(info: info),
  ]
  for index in files.indices { files[index].interrupt() }
  #expect(files[0].receipt?.id == "a")
  #expect(files[1].issue == .failed)
  #expect(files[2].issue == .failed)
  #expect(files.readyIDs == nil)
}

@Test func fileLabelsUseDecimalSizesAndSafeExtensions() {
  #expect(AttachmentInfo(name: "notes.pdf", size: 1000).details == "PDF · 1 KB")
  #expect(AttachmentInfo(name: "report.PnG", size: 2_000_000).details == "PNG · 2 MB")
  #expect(AttachmentInfo(name: "LICENSE", size: 0).details == "0 B")
  #expect(AttachmentInfo(name: "a.no space").details.isEmpty)
}

@Test func attachmentLimitErrorsStayDistinct() {
  let reasons: [(String, UploadIssue)] = [
    ("FILE_BYTES", .tooLarge), ("MESSAGE_BYTES", .totalSize), ("COUNT", .count),
    ("RESELECTION_REQUIRED", .reselect),
  ]
  for (suffix, expected) in reasons {
    let error = RPCError(
      code: .invalidArgument, message: "Rejected",
      metadata: ["chapchoo-domain-reason": "DOMAIN_REASON_ATTACHMENT_\(suffix)"])
    #expect(UploadIssue.reason(error) == expected)
  }
}

@MainActor
@Test func imageCardsReadSmallPreviewsFromExtensionlessPhotoFiles() async throws {
  let url = URL.temporaryDirectory.appending(path: UUID().uuidString)
  defer { try? FileManager.default.removeItem(at: url) }
  let data = UIGraphicsImageRenderer(size: CGSize(width: 240, height: 160)).pngData { context in
    UIColor.blue.setFill()
    context.fill(CGRect(x: 0, y: 0, width: 240, height: 160))
  }
  try data.write(to: url)
  let info = try await AttachmentInfo.read(url, name: "Photo.png")
  #expect(info.size == data.count)
  let thumbnail = try #require(info.thumbnail)
  let image = try #require(UIImage(data: thumbnail))
  #expect(image.size.width == 96)
  #expect(image.size.height == 64)
  try Data("plain text".utf8).write(to: url)
  let document = try await AttachmentInfo.read(url, name: "report.txt")
  #expect(document.thumbnail == nil)
}

@Test func expiredBatchKeepsTheCardsAndRequiresReselection() {
  let info = AttachmentInfo(name: "photo.png", size: 200)
  var files = [
    ChatUpload(info: info, phase: .ready(ChatUploadReceipt(id: "a", conversationID: "chat"))),
    ChatUpload(info: info, phase: .uploading(50)),
    ChatUpload(info: info),
  ]
  files.invalidateReceipts()
  #expect(files.count == 3)
  #expect(files.allSatisfy { $0.issue == .reselect })
  #expect(files.readyIDs == nil)
}

@Test func oversizedSelectionFailsBeforePreviewOrTransfer() async throws {
  let url = URL.temporaryDirectory.appending(path: UUID().uuidString)
  defer { try? FileManager.default.removeItem(at: url) }
  try Data().write(to: url)
  let handle = try FileHandle(forWritingTo: url)
  try handle.truncate(atOffset: UInt64(ChatUpload.byteLimit + 1))
  try handle.close()
  await #expect(throws: UploadIssue.tooLarge) {
    try await AttachmentInfo.read(url, name: "big.png")
  }
}

@MainActor
@Test func pasteActionAcceptsAScreenshotWithoutReplacingDraftText() throws {
  let board = UIPasteboard.withUniqueName()
  defer { UIPasteboard.remove(withName: board.name) }
  let image = UIGraphicsImageRenderer(size: CGSize(width: 12, height: 12)).image { context in
    UIColor.red.setFill()
    context.fill(CGRect(x: 0, y: 0, width: 12, height: 12))
  }
  board.image = image
  let view = ChatTextView()
  view.attachmentPasteboard = board
  view.text = "Draft"
  var selections: [AttachmentSelection] = []
  view.attach = { selections.append(contentsOf: $0) }
  #expect(
    view.canPerformAction(#selector(UIResponderStandardEditActions.paste(_:)), withSender: nil))
  #expect(view.canPaste(board.itemProviders))
  #expect(selections.isEmpty)
  view.paste(nil)
  #expect(selections.count == 1)
  #expect(view.text == "Draft")
}

@MainActor
@Test func pasteKeepsTextAndAddsOneAttachmentPerProvider() async throws {
  let view = ChatTextView()
  view.text = "Draft"
  var selections: [AttachmentSelection] = []
  view.attach = { selections = $0 }
  let text = NSItemProvider(object: "Text" as NSString)
  #expect(PastedFile(text) == nil)
  let link = try #require(NSURL(string: "https://example.com"))
  #expect(PastedFile(NSItemProvider(object: link)) == nil)
  let image = NSItemProvider(item: Data([1, 2]) as NSData, typeIdentifier: "public.png")
  image.registerDataRepresentation(forTypeIdentifier: "public.jpeg", visibility: .all) { done in
    done(Data([3]), nil)
    return nil
  }
  let file = NSItemProvider(item: Data("hello".utf8) as NSData, typeIdentifier: "public.plain-text")
  file.suggestedName = "notes.txt"
  #expect(view.canPaste([file]))
  view.paste(itemProviders: [image, file])
  #expect(view.text == "Draft")
  #expect(selections.map(\.name) == ["Photo.png", "notes.txt"])
  let first = try #require(selections.first)
  let url = try await first.withFile { url in
    let bytes = try Data(contentsOf: url)
    #expect(bytes == Data([1, 2]))
    return url
  }
  #expect(!FileManager.default.fileExists(atPath: url.path))
}

@MainActor
@Test func pasteReadsAnAlreadyAccessibleFileURL() async throws {
  let url = URL.temporaryDirectory.appending(path: UUID().uuidString)
  let bytes = Data("Local file".utf8)
  try bytes.write(to: url)
  defer { try? FileManager.default.removeItem(at: url) }
  let provider = NSItemProvider(object: url as NSURL)
  provider.suggestedName = "notes.txt"
  let file = try #require(PastedFile(provider))
  #expect(file.type == .fileURL)
  let contents = try await file.withFile { try Data(contentsOf: $0) }
  #expect(contents == bytes)
  #expect(FileManager.default.fileExists(atPath: url.path))
}
