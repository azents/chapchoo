import AVKit
import SwiftUI
import UniformTypeIdentifiers
import WebKit

@MainActor
@Observable
final class AttachmentPreview: Identifiable {
  enum Phase {
    case loading
    case ready(ChatOriginal)
    case failed
  }

  let files: [ChatAttachment]
  private(set) var index: Int
  private(set) var phase = Phase.loading
  private(set) var request = UUID()
  private let read: @MainActor (ChatAttachment) async throws -> ChatOriginal

  init?(
    files: [ChatAttachment], selected: ChatAttachment,
    read: @escaping @MainActor (ChatAttachment) async throws -> ChatOriginal
  ) {
    guard let index = files.firstIndex(of: selected) else { return nil }
    self.files = files
    self.index = index
    self.read = read
  }

  var file: ChatAttachment { files[index] }

  func move(_ offset: Int) {
    guard files.indices.contains(index + offset) else { return }
    remove()
    index += offset
  }

  func remove() {
    if case .ready(let original) = phase { original.remove() }
    phase = .loading
    request = UUID()
  }

  func load() async {
    guard case .loading = phase, !Task.isCancelled else { return }
    let current = request
    do {
      let original = try await read(file)
      guard !Task.isCancelled, current == request else {
        original.remove()
        return
      }
      phase = .ready(original)
    } catch {
      if !Task.isCancelled, current == request { phase = .failed }
    }
  }
}

struct ChatOriginalView: View {
  let original: AttachmentPreview
  @Environment(\.dismiss) private var dismiss
  @State private var zoom: ChatOriginal?

  var body: some View {
    NavigationStack {
      VStack(spacing: 12) {
        HStack(spacing: 8) {
          if original.files.count > 1 { arrow(-1) }
          stage
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
            .clipShape(RoundedRectangle(cornerRadius: 12))
          if original.files.count > 1 { arrow(1) }
        }
        if original.files.count > 1 {
          Text(verbatim: "\(original.index + 1) / \(original.files.count)")
            .font(.caption).foregroundStyle(.secondary)
        }
        Text(original.file.name).font(.headline).lineLimit(2).truncationMode(.middle)
        if case .ready(let file) = original.phase {
          Text(AttachmentInfo(name: original.file.name, size: file.bytes).details)
            .font(.caption).foregroundStyle(.secondary)
          ShareLink(item: file.url) { Label("Download", systemImage: "arrow.down.to.line") }
            .buttonStyle(.borderedProminent)
        } else {
          Text(AttachmentInfo(name: original.file.name).fileType).font(.caption)
        }
      }
      .padding(ChapchooTheme.sheetInset)
      .navigationTitle("Attachments")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar {
        Button("Close", systemImage: "xmark") { dismiss() }
      }
      .fullScreenCover(item: $zoom) { file in
        NavigationStack {
          if let image = UIImage(contentsOfFile: file.url.path()) {
            ZoomableOriginal(image: image)
              .navigationTitle(file.url.lastPathComponent)
              .navigationBarTitleDisplayMode(.inline)
              .toolbar { Button("Close", systemImage: "xmark") { zoom = nil } }
          }
        }
      }
    }
    .chapchooSheet()
    .task(id: original.request) { await original.load() }
    .onDisappear { if zoom == nil { original.remove() } }
  }

  private func arrow(_ offset: Int) -> some View {
    Button {
      original.move(offset)
    } label: {
      Image(systemName: offset < 0 ? "chevron.left" : "chevron.right")
        .frame(width: 44, height: 44)
    }
    .accessibilityLabel(offset < 0 ? Text("Previous file") : Text("Next file"))
    .disabled(!original.files.indices.contains(original.index + offset))
  }

  @ViewBuilder private var stage: some View {
    switch original.phase {
    case .loading:
      ProgressView("Loading preview")
    case .failed:
      VStack {
        Text("Preview unavailable")
        Button("Retry") { original.remove() }
      }
    case .ready(let file):
      if file.isImage, let image = UIImage(contentsOfFile: file.url.path()) {
        Button {
          zoom = file
        } label: {
          Image(uiImage: image).resizable().scaledToFit()
        }.accessibilityLabel("Open original")
      } else if file.url.pathExtension.lowercased() == "webm" {
        BrowserMoviePlayer(url: file.url).id(file.id)
      } else if let type = UTType(filenameExtension: file.url.pathExtension),
        type.conforms(to: .movie) || type.conforms(to: .video)
      {
        MoviePlayer(url: file.url, type: type).id(file.id)
      } else {
        OriginalQuickLook(url: file.url).id(file.id)
      }
    }
  }
}

private struct MoviePlayer: View {
  let url: URL
  let type: UTType
  @State private var player: AVPlayer?

  var body: some View {
    Group {
      if let mime = type.preferredMIMEType, AVURLAsset.isPlayableExtendedMIMEType(mime) {
        VideoPlayer(player: player)
          .onAppear { player = AVPlayer(url: url) }
          .onDisappear {
            player?.pause()
            player = nil
          }
      } else {
        BrowserMoviePlayer(url: url)
      }
    }
  }
}

struct BrowserMoviePlayer: UIViewRepresentable {
  let url: URL

  func makeUIView(context: Context) -> WKWebView {
    let configuration = WKWebViewConfiguration()
    configuration.allowsInlineMediaPlayback = true
    configuration.websiteDataStore = .nonPersistent()
    let view = WKWebView(frame: .zero, configuration: configuration)
    view.scrollView.isScrollEnabled = false
    do {
      let page = try Self.page(for: url)
      view.loadFileURL(page, allowingReadAccessTo: url.deletingLastPathComponent())
    } catch {
      view.loadHTMLString(String(localized: "Preview unavailable"), baseURL: nil)
    }
    return view
  }

  static func page(for url: URL) throws -> URL {
    let directory = url.deletingLastPathComponent()
    let page = directory.appending(path: UUID().uuidString + ".html")
    guard
      let source = url.lastPathComponent.addingPercentEncoding(
        withAllowedCharacters: .alphanumerics)
    else { throw ClientFailure.invalidResponse }
    let html = """
      <!doctype html>
      <meta name="viewport" content="width=device-width,initial-scale=1">
      <meta http-equiv="Content-Security-Policy" content="default-src 'none'; media-src file:; style-src 'unsafe-inline'">
      <style>body{margin:0;background:black}video{width:100%;height:100dvh;display:block}</style>
      <video controls playsinline preload="metadata" src="\(source)"></video>
      """
    try Data(html.utf8).write(to: page, options: [.withoutOverwriting, .completeFileProtection])
    return page
  }

  func updateUIView(_: WKWebView, context _: Context) {}

  static func dismantleUIView(_ view: WKWebView, coordinator _: ()) {
    view.pauseAllMediaPlayback()
    view.stopLoading()
  }
}
