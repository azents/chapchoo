import SwiftUI
import UIKit

/// Observe completed taps in this window, including sheets, without consuming control actions.
struct KeyboardDismissal: UIViewRepresentable {
  func makeUIView(context: Context) -> Observer {
    Observer()
  }

  func updateUIView(_ uiView: Observer, context: Context) {}

  final class Observer: UIView, UIGestureRecognizerDelegate {
    private weak var editor: UIView?
    private weak var tappedEditor: UIView?
    private lazy var tap: UITapGestureRecognizer = {
      let gesture = UITapGestureRecognizer(target: self, action: #selector(dismissKeyboard))
      gesture.delegate = self
      gesture.cancelsTouchesInView = false
      gesture.delaysTouchesEnded = false
      return gesture
    }()

    override func didMoveToWindow() {
      super.didMoveToWindow()
      tap.view?.removeGestureRecognizer(tap)
      let center = NotificationCenter.default
      center.removeObserver(self)
      guard let window else { return }
      window.addGestureRecognizer(tap)
      for name in [
        UITextField.textDidBeginEditingNotification, UITextView.textDidBeginEditingNotification,
      ] {
        center.addObserver(self, selector: #selector(editingBegan), name: name, object: nil)
      }
    }

    @objc private func editingBegan(_ notification: Notification) {
      guard let input = notification.object as? UIView, input.window === window else { return }
      editor = input
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch)
      -> Bool
    {
      guard let editor, editor.isFirstResponder, editor.window === window else { return false }
      var target = touch.view
      while let view = target {
        // Selectable transcript text can also conform to UITextInput.
        if view === editor || view is UITextField { return false }
        if let text = view as? UITextView, text.isEditable { return false }
        target = view.superview
      }
      guard !KeyboardInputRegion.contains(touch, editing: editor) else { return false }
      tappedEditor = editor
      return true
    }

    func gestureRecognizer(
      _ gestureRecognizer: UIGestureRecognizer,
      shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
      true
    }

    @objc private func dismissKeyboard() {
      // Never dismiss an editor that gained focus as a result of this tap.
      if let tappedEditor, tappedEditor.isFirstResponder {
        tappedEditor.resignFirstResponder()
      }
    }
  }
}

/// Include field padding and the composer's send action in the input hit area.
struct KeyboardInputRegion: UIViewRepresentable {
  private static let regions = NSHashTable<UIView>.weakObjects()

  func makeUIView(context: Context) -> UIView {
    let view = UIView()
    view.isUserInteractionEnabled = false
    Self.regions.add(view)
    return view
  }

  func updateUIView(_ uiView: UIView, context: Context) {}

  static func contains(_ touch: UITouch, editing editor: UIView) -> Bool {
    regions.allObjects.contains { region in
      guard region.window === touch.window, region.bounds.contains(touch.location(in: region))
      else {
        return false
      }
      // A field behind a sheet may overlap the tap, but cannot own this editor.
      return region.bounds.intersects(editor.convert(editor.bounds, to: region))
        && controller(of: region) === controller(of: editor)
    }
  }

  private static func controller(of view: UIView) -> UIViewController? {
    var responder = view.next
    while let current = responder {
      if let controller = current as? UIViewController { return controller }
      responder = current.next
    }
    return nil
  }
}
