# iPad sketching and modeling

## What changed

During sketching, **Tools** and **Finish Sketch** stay beside the scrollable ribbon. Tap Tools to open a ring of common commands. The highlighted tool is active. Tap outside to dismiss. Tapping the active tool leaves the current shape intact. Changing tools ends the unfinished preview, just as choosing a different ribbon tool does.

Open **Tools → Back** to remove the last unfinished point of an arc or spline. On a line chain, Back releases the current endpoint and leaves completed segments intact. Use Undo to remove a completed segment.

When looking straight along a pull handle, drag up to increase its signed depth and down to decrease it. Moving sideways leaves the depth unchanged. Turn the model to see the arrow from the side for a drag along its shaft.

With a compatible Apple Pencil, choose the contextual palette or previous tool in iPad Settings where available. In Design, the palette opens near the reported hover location or in the center if there is no location. It offers model commands outside a sketch and sketch tools inside one. A 3D sketch adds 3D Line and 3D Spline. Previous Tool switches between the last two sketch tools when no stroke or unfinished shape needs protecting. Trigon leaves disabled actions, system shortcuts and ink-specific actions alone.

A Pencil stroke keeps control until lift, even if a finger brushes the viewport. If both land together, the Pencil takes priority. A finger already drawing or navigating keeps control if the Pencil lands later. Lift the Pencil before starting a two-finger camera gesture.

## Research and design decisions

These are observations from published documentation. They do not represent hands-on comparisons with other apps.

| Source | Guidance or observed pattern | Trigon decision |
| --- | --- | --- |
| [Apple Pencil and Scribble](https://developer.apple.com/design/human-interface-guidelines/apple-pencil-and-scribble) | Allow fingers and Pencil to operate controls. Use hover for prediction, keep squeeze UI near the tip and make accidental gestures harmless. | Opening a palette never edits geometry. Hover exit clears the temporary preview while keeping the first point. |
| [Apple gestures](https://developer.apple.com/design/human-interface-guidelines/gestures) | Offer a discoverable control for shortcut gestures. Avoid competing with system gestures. | Keep the ribbon and add a visible Tools button. Preserve the existing two-finger camera controls. |
| [UIKit Pencil interaction](https://developer.apple.com/documentation/uikit/uipencilinteraction) and [hover preference](https://developer.apple.com/documentation/uikit/uipencilinteraction/prefershovertoolpreview) | Use the configured action for each gesture. Respect the hover preview setting. | Handle a completed squeeze once. Read tap and squeeze preferences separately. Distinguish Pencil hover from pointer hover. |
| [Shapr3D on iPad](https://www.shapr3d.com/download/ipad) and [sketch feedback](https://www.shapr3d.com/content-library/introducing-fully-defined-sketches) | Direct face manipulation, touch navigation and visible sketch state help people stay oriented. | Keep the model visible behind the ring. Highlight and announce the active tool. Constraint state remains separate from tool selection. |
| [Concepts manual](https://concepts.app/en/ios/manual/gestures/) | Stylus and finger roles can differ. The app exposes input choices. | Keep finger-only CAD usable. Pencil precision and shortcuts supplement the same tools. |
| [Procreate gestures](https://help.procreate.com/procreate/handbook/interface-gestures/gestures) | Pinch and twist navigate. A two-finger tap undoes. | Preserve pinch and twist. Trigon already uses two successive two-finger taps for Fit, so adding tap-to-undo would risk changing the design during navigation. |

## Verification

- `cargo test --locked -p trigon-core --lib --tests` covers the [practice projects](../examples/README.md), assembly behavior and STEP import.
- The TrigonNativeTests scheme checks palette contents, layout at two corners in portrait, landscape and a 320-point window, and installation rules for changed or deleted examples.
- The TrigonDeviceTests scheme exercises the installed assembly in a temporary folder, UIKit touch samples, hover cleanup, action routing and unfinished sketches. It calls the action handler directly for Pencil settings. It cannot certify hardware gesture recognition.

## Hands-on checks

1. On a paired iPad, open Fixture Plate and edit its sketch. Scroll to the last ribbon group. Check that Tools and Finish Sketch stay accessible in portrait and a narrow window.
2. With each hand, hover near a corner and squeeze with the contextual palette configured. Check reach, clipping, Pencil occlusion and dismissal. Repeat with hover previews disabled and a trackpad connected.
3. Switch between Line and Circle using Previous Tool. Start a line, then repeat. The first point should survive. Disable the gesture in Settings and confirm the app leaves it alone.
4. Use a finger alone to select a profile and pull it. Use two fingers to zoom during a sketch. Confirm no extra point appears. Check the command labels and selected state with VoiceOver.
