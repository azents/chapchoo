---
title: "Build iOS interaction with system SwiftUI or UIKit controls and apply Chapchoo's semantic tokens at the native design-system boundary."
---

# Native iOS Components

- Use system navigation, text entry, selection, sheets, and file or photo pickers. Start with SwiftUI and bridge UIKit for a platform capability or verified interaction gap.
- Keep color roles, spacing, shapes, and brand assets in the native design system. Use semantic text styles, Dynamic Type, and adaptive contrast.
- Give custom controls the same VoiceOver labels, roles, focus, and actions as the system controls they represent. Keep decorative artwork out of the accessibility tree.

## Bad

```swift
Text("Continue")
  .onTapGesture(perform: continueSetup)
```

## Good

```swift
Button("Continue", action: continueSetup)
  .buttonStyle(.borderedProminent)
```

References: [Designing for iOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-ios), [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility), and [UIKit integration](https://developer.apple.com/documentation/swiftui/uikit-integration).
