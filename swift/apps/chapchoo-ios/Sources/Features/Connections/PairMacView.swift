import AVFoundation
import SwiftUI
import VisionKit

@MainActor
@Observable
private final class PairingFlow {
  enum Phase {
    case entry
    case connecting(MacPairingRequest)
    case comparing(PairingComparison)
    case verifying(PendingMac)
    case failed(String, PendingMac?)
  }

  private(set) var phase = Phase.entry
  private(set) var attempt = UUID()

  func start(_ request: MacPairingRequest) {
    phase = .connecting(request)
    attempt = UUID()
  }

  func reset() {
    phase = .entry
    attempt = UUID()
  }

  func connect(model: ClientModel, id: UUID) async -> Bool {
    guard id == attempt, case .connecting(let request) = phase else { return false }
    do {
      try await model.pairMac(
        request: request, phone: UIDevice.current.name,
        pending: { value in await self.update(.verifying(value), id: id) },
        display: { match in await self.update(.comparing(match), id: id) }
      )
      return !Task.isCancelled && attempt == id
    } catch {
      let pending: PendingMac?
      switch phase {
      case .verifying(let value), .connecting(.verify(let value)): pending = value
      case .entry, .connecting(.invitation), .comparing, .failed: pending = nil
      }
      update(.failed(ClientModel.message(error), pending), id: id)
      return false
    }
  }

  private func update(_ next: Phase, id: UUID) {
    guard !Task.isCancelled, id == attempt else { return }
    phase = next
  }
}

struct PairMacView: View {
  let model: ClientModel
  @Environment(\.dismiss) private var dismiss
  @State private var flow = PairingFlow()

  private var contentAnchor: UnitPoint {
    switch flow.phase {
    case .connecting, .verifying: .center
    case .entry, .failed, .comparing: .top
    }
  }

  var body: some View {
    NavigationStack {
      ChapchooSheetBody {
        VStack(alignment: .leading, spacing: ChapchooTheme.contentSpacing) {
          switch flow.phase {
          case .entry:
            PairingEntry { url in flow.start(.invitation(url)) }
          case .failed(let message, let pending):
            ChapchooNotice(message: message)
            if let pending {
              Button("Check Connection") { flow.start(.verify(pending)) }
                .buttonStyle(ChapchooActionStyle())
            }
            Button("Try Again") { flow.reset() }
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          case .connecting, .verifying:
            ProgressView("Connecting to your Mac…")
              .multilineTextAlignment(.center)
              .frame(maxWidth: .infinity)
          case .comparing(let comparison):
            Text(comparison.name).font(.title2.bold())
            Text("Check that these digits match on your Mac, then choose Allow there.")
            Text(verbatim: comparison.digits).font(.largeTitle.monospacedDigit().bold())
              .frame(maxWidth: .infinity).padding(.vertical)
              .chapchooCard(fill: ChapchooTheme.surface, border: ChapchooTheme.border, radius: 18)
            Text(
              "This iPhone can access all current and future Agents on this Mac, including history, attachments, sending messages and making work decisions."
            )
            .foregroundStyle(ChapchooTheme.quiet)
            ProgressView("Waiting for your Mac…")
          }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
      }
      .defaultScrollAnchor(contentAnchor, for: .alignment)
      .navigationTitle("Pair a Mac")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
      .task(id: flow.attempt) { [id = flow.attempt] in
        if await flow.connect(model: model, id: id) { dismiss() }
      }
    }
  }
}

private struct PairingEntry: View {
  let submit: (String) -> Void
  @Environment(\.openURL) private var openURL
  @State private var url = ""
  @State private var scanning = false
  @State private var permission = AVCaptureDevice.authorizationStatus(for: .video)
  @State private var cameraFailed = false

  var body: some View {
    Text("On your Mac, open Settings → Paired devices → Pair device.")
      .accessibilityIdentifier("pairing-instructions")
    if scanning {
      scanner
      Button("Use Pairing URL") { scanning = false }
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    } else {
      VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
        Text("Pairing URL").font(.subheadline.weight(.semibold))
        TextField("Paste the URL from your Mac", text: $url, axis: .vertical)
          .lineLimit(2...5)
          .keyboardType(.URL)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .privacySensitive()
          .chapchooField()
          .accessibilityIdentifier("pairing-url")
        Text("The URL includes the relay address. Keep it private.")
          .font(.footnote).foregroundStyle(ChapchooTheme.quiet)
      }
      HStack {
        if DataScannerViewController.isSupported {
          Button("Scan QR Code", systemImage: "qrcode.viewfinder") {
            cameraFailed = false
            scanning = true
          }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
        }
        Spacer()
        Button("Continue") { submit(url) }
          .buttonStyle(ChapchooActionStyle())
          .disabled(url.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
      }
    }
  }

  private var scanner: some View {
    Group {
      if permission == .denied || permission == .restricted {
        Text("Allow camera access to scan a QR code, or use the pairing URL.")
        Button("Open Settings") {
          if let settings = URL(string: UIApplication.openSettingsURLString) { openURL(settings) }
        }.buttonStyle(ChapchooActionStyle())
      } else if permission == .notDetermined {
        ProgressView("Requesting camera access…")
      } else if !cameraFailed && DataScannerViewController.isAvailable {
        MacCodeScanner { value in
          guard scanning else { return }
          scanning = false
          submit(value)
        } failed: {
          cameraFailed = true
        }
        .aspectRatio(1, contentMode: .fit)
        .clipShape(.rect(cornerRadius: ChapchooMetrics.surfaceRadius))
      } else {
        ChapchooNotice(message: String(localized: "The camera is unavailable."), warning: true)
      }
    }
    .task {
      if permission == .notDetermined {
        _ = await AVCaptureDevice.requestAccess(for: .video)
        permission = AVCaptureDevice.authorizationStatus(for: .video)
      }
    }
    .onReceive(NotificationCenter.default.publisher(for: UIApplication.didBecomeActiveNotification))
    { _ in
      permission = AVCaptureDevice.authorizationStatus(for: .video)
    }
  }
}

private struct MacCodeScanner: UIViewControllerRepresentable {
  let scanned: (String) -> Void
  let failed: () -> Void

  func makeCoordinator() -> Coordinator { Coordinator(scanned: scanned) }

  func makeUIViewController(context: Context) -> DataScannerViewController {
    let scanner = DataScannerViewController(
      recognizedDataTypes: [.barcode(symbologies: [.qr])],
      recognizesMultipleItems: false, isHighlightingEnabled: true)
    scanner.delegate = context.coordinator
    return scanner
  }

  func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {
    guard !scanner.isScanning else { return }
    Task { @MainActor in
      do { try scanner.startScanning() } catch { failed() }
    }
  }

  static func dismantleUIViewController(
    _ scanner: DataScannerViewController, coordinator: Coordinator
  ) {
    scanner.stopScanning()
    scanner.delegate = nil
  }

  @MainActor
  final class Coordinator: NSObject, DataScannerViewControllerDelegate {
    private let scanned: (String) -> Void
    init(scanned: @escaping (String) -> Void) { self.scanned = scanned }
    func dataScanner(
      _ dataScanner: DataScannerViewController, didAdd addedItems: [RecognizedItem],
      allItems: [RecognizedItem]
    ) {
      for case .barcode(let barcode) in addedItems {
        if let code = barcode.payloadStringValue {
          dataScanner.stopScanning()
          scanned(code)
          return
        }
      }
    }
  }
}
