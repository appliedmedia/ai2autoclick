// MenuBarContractTests.swift Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
#if AUTOCLICK_CONTRACT_TESTS
import AppKit

enum MenuContractFailure: Error, CustomStringConvertible {
    case failed(String)

    var description: String {
        switch self {
        case .failed(let message): return message
        }
    }
}

private func expect(_ condition: @autoclosure () -> Bool, _ message: String) throws {
    if !condition() { throw MenuContractFailure.failed(message) }
}

private func baseProjection(
    isOn: Bool = false,
    rateTenths: UInt32 = 10,
    installed: Bool = false,
    capturing: Bool = false,
    hotkeyValue: String = "⌃⌥C",
    hotkeyItalic: Bool = false,
    openInfo: Bool = false
) -> ([String: String], [String: Bool]) {
    let rateString = "\(rateTenths / 10).\(rateTenths % 10)"
    let text: [String: String] = [
        "status": isOn ? "Clicking: On (\(rateString)/s)" : "Clicking: Off",
        "icon_asset": isOn ? "menu-on" : "menu-off",
        "preview_asset": isOn ? "preview-on" : "preview-off",
        "toggle_help": "Click to toggle clicking on or off",
        "accessibility": "AI2AutoClick",
        "tooltip": "AI2AutoClick status",
        "error": "",
        "version": "v2026.12.24 (1)",
        "rate_label": "Clicks per sec:",
        "rate_value": rateString,
        "rate_tenths": String(rateTenths),
        "rate_tooltip": "0.0–200.0 clicks per second (0.1 increments; 0.0 pauses clicking)",
        "hotkey_prefix": "On/off key/combo: ",
        "hotkey_value": hotkeyValue,
        "accessibility_title": installed ? "Installed" : "Install",
        "accessibility_help": installed ? "Accessibility installed" : "Click to request Accessibility",
        "info_label": "AI2AutoClick website",
        "info_help": "Open https://ai2ac.info",
        "info_url": "https://ai2ac.info",
        "show_log": "Log...",
        "quit": "Quit",
        "open_menu": "Open AI2AutoClick menu",
        "hover_clicking_label": "Clicking:",
        "hover_clicking_value": isOn ? "On" : "Off",
        "hover_accessibility_label": "Accessibility:",
        "hover_accessibility_value": installed ? "Installed" : "Click to install",
        "hover_hotkey_label": "Hotkey:",
        "hover_hotkey_value": hotkeyValue == "(none)" ? "(none)" : "⌃⌥C",
        "hover_rate_label": "Clicks per sec:",
        "hover_rate_value": "\(rateString) (0.0–200.0)",
        "hover_log_label": "Log:",
        "hover_log_value": "…/AI2AutoClick/20261224th120000_ai2ac.log",
        "hover_log_path": "/Users/example/Library/Logs/AI2AutoClick/20261224th120000_ai2ac.log",
        "hover_version_label": "Version:",
        "hover_site_label": "Website:",
    ]
    let flags: [String: Bool] = [
        "is_on": isOn,
        "accessibility_installed": installed,
        "accessibility_actionable": !installed,
        "hotkey_capturing": capturing,
        "hotkey_italic": hotkeyItalic,
        "quit_enabled": true,
        "open_info": openInfo,
        "terminate": false,
    ]
    return (text, flags)
}

@MainActor
func runMenuBarContracts(assets: URL) throws {
    // 1. Menu-bar click stops and NEVER starts clicking
    do {
        var intents: [NativeIntent] = []
        let controller = try MenuBarController(
            assets: assets,
            displaySurfaces: false,
            emit: { intents.append($0) },
            terminate: {}
        )
        let (onText, onFlags) = baseProjection(isOn: true, installed: true)
        controller.render(text: onText, flags: onFlags)
        controller.statusIconClicked()
        guard case .stopFromMenuBar = intents.first else {
            throw MenuContractFailure.failed("menu-bar click while On must immediately emit stopFromMenuBar")
        }
        try expect(intents.contains { if case .queryAccessibility = $0 { return true }; return false },
                   "menu-bar click should emit non-prompting queryAccessibility")
        intents.removeAll()
        let (offText, offFlags) = baseProjection(isOn: false, installed: true)
        controller.render(text: offText, flags: offFlags)
        controller.statusIconClicked()
        guard case .stopFromMenuBar = intents.first else {
            throw MenuContractFailure.failed("menu-bar click while Off must still emit stopFromMenuBar and never start")
        }
        print("Given an AI2AutoClick status icon, When clicked while On or Off, Then it immediately stops and never starts clicking")
    }

    // 2. Hover panel displays all 7 rows and clickable links fire exact intents
    do {
        var intents: [NativeIntent] = []
        let controller = try MenuBarController(
            assets: assets,
            displaySurfaces: false,
            orderStatusHover: { _ in },
            emit: { intents.append($0) },
            terminate: {}
        )
        let (text, flags) = baseProjection(isOn: false, installed: false)
        controller.render(text: text, flags: flags)
        try expect(controller.hoverRows.count == 7, "hover panel must have 7 rows")
        try expect(controller.hoverRows.map(\.label) == [
            "Clicking:", "Accessibility:", "Hotkey:", "Clicks per sec:", "Log:", "Version:", "Website:"
        ], "hover row labels must match specification")
        controller.presentHoverPanel(
            below: NSRect(x: 400, y: 780, width: 24, height: 22),
            in: NSRect(x: 0, y: 0, width: 1280, height: 800)
        )
        try expect(intents.contains { if case .inspectAccessibility = $0 { return true }; return false },
                   "hover display must emit non-prompting inspectAccessibility")
        try expect(controller.hoverPanel?.triggerLinkForTesting(.installAccessibility) == true,
                   "untrusted Accessibility hover row must expose Install link")
        try expect(controller.hoverPanel?.triggerLinkForTesting(.showLog) == true,
                   "Log hover row must expose ShowLog link")
        try expect(controller.hoverPanel?.triggerLinkForTesting(.openInfo) == true,
                   "Website hover row must expose OpenInfo link")
        print("Given a rendered hover panel, When displayed and links activated, Then all 7 rows and Install/Log/Website links work")
    }

    // 3. Clicks per sec thin-UI raw input, stepper, Enter+end-editing deduplication, and delta rendering
    do {
        var intents: [NativeIntent] = []
        let controller = try MenuBarController(
            assets: assets,
            displaySurfaces: false,
            emit: { intents.append($0) },
            terminate: {}
        )
        let (text, flags) = baseProjection(rateTenths: 10)
        controller.render(text: text, flags: flags)
        try expect(controller.rateField.stringValue == "1.0", "rate field must render default 1.0")
        try expect(controller.rateStepper.increment == 0.1, "stepper increment must be 0.1")
        try expect(controller.rateField.toolTip?.contains("0.0–200.0") == true, "rate tooltip must show 0.0–200.0")

        // Pressing Return then losing focus must emit exactly ONE .setClicksPerSecInput intent
        controller.rateField.stringValue = "12.3"
        controller.rateFieldCommitted()
        controller.controlTextDidEndEditing(Notification(name: NSControl.textDidEndEditingNotification))
        let inputCount = intents.filter { if case .setClicksPerSecInput(let raw) = $0 { return raw == "12.3" }; return false }.count
        try expect(inputCount == 1, "Return followed by textDidEndEditing must emit exactly one rate input intent")

        // Stepper change forwards raw floating-point value to Rust
        controller.rateStepper.doubleValue = 15.6
        controller.rateStepperChanged()
        guard case .setClicksPerSecStepper(let stepVal) = intents.last, abs(stepVal - 15.6) < 0.001 else {
            throw MenuContractFailure.failed("rateStepperChanged must emit setClicksPerSecStepper with stepper value")
        }

        // Delta projection update merges only changed keys onto existing rendered state
        controller.render(text: ["rate_value": "15.6", "rate_tenths": "156"], flags: [:])
        try expect(controller.rateField.stringValue == "15.6", "delta render must update rateField to 15.6")
        try expect(controller.versionLine.stringValue == "v2026.12.24 (1)", "delta render must preserve unchanged version")
        print("Given the Clicks per sec field and stepper, When edited, stepped, or delta-updated, Then raw intents deduplicate and render cleanly")
    }

    // 4. Hotkey capture: live .flagsChanged, bare F6 strips implicit .function, commit, Escape/click-away/popoverWillClose clear, quit skips clear
    do {
        var intents: [NativeIntent] = []
        let controller = try MenuBarController(
            assets: assets,
            displaySurfaces: false,
            emit: { intents.append($0) },
            terminate: {}
        )
        let (text, flags) = baseProjection(capturing: false, hotkeyValue: "⌃⌥C", hotkeyItalic: false)
        controller.render(text: text, flags: flags)
        controller.hotkeyButtonPressed()
        guard case .beginHotkeyCapture = intents.last else {
            throw MenuContractFailure.failed("clicking hotkey button must emit beginHotkeyCapture")
        }
        let (capText, capFlags) = baseProjection(
            capturing: true,
            hotkeyValue: "(press a key/combo to use)",
            hotkeyItalic: true
        )
        controller.render(text: capText, flags: capFlags)
        try expect(controller.hotkeyButton.attributedTitle.string == "On/off key/combo: (press a key/combo to use)",
                   "capture button must display combined label and placeholder")

        // Simulate .flagsChanged with Command + Shift held
        if let modEvent = NSEvent.keyEvent(
            with: .flagsChanged,
            location: .zero,
            modifierFlags: [.command, .shift],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            characters: "",
            charactersIgnoringModifiers: "",
            isARepeat: false,
            keyCode: 55
        ) {
            controller.handleCaptureEvent(modEvent)
        }
        guard case .updateHotkeyModifiers(let cmd, let ctrl, let shift, let opt, let fnKey) = intents.last,
              cmd && !ctrl && shift && !opt && !fnKey else {
            throw MenuContractFailure.failed("flagsChanged during capture must emit updateHotkeyModifiers")
        }

        // Simulate bare F6 keyDown where macOS sets implicit .function flag -> MUST emit fnKey == false!
        if let f6 = NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: [.function],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            characters: "",
            charactersIgnoringModifiers: "",
            isARepeat: false,
            keyCode: 97
        ) {
            controller.handleCaptureEvent(f6)
        }
        guard case .commitHotkeyCapture(let fCmd, let fCtrl, let fShift, let fOpt, let fFn, let fCode, let fLabel) = intents.last,
              !fCmd && !fCtrl && !fShift && !fOpt && !fFn && fCode == 97 && fLabel == "F6" else {
            throw MenuContractFailure.failed("bare F6 must strip macOS implicit .function flag and commit F6 with fnKey=false")
        }

        // Re-enter capture -> click outside hotkeyButton clears hotkey
        controller.render(text: capText, flags: capFlags)
        if let clickAway = NSEvent.mouseEvent(
            with: .leftMouseDown,
            location: NSPoint(x: 2, y: 2),
            modifierFlags: [],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            eventNumber: 1,
            clickCount: 1,
            pressure: 1.0
        ) {
            controller.handleCaptureEvent(clickAway)
        }
        guard case .clearHotkeyCapture = intents.last else {
            throw MenuContractFailure.failed("click-away outside hotkeyButton during capture must emit clearHotkeyCapture")
        }

        // Re-enter capture -> popoverWillClose clears hotkey
        controller.render(text: capText, flags: capFlags)
        controller.popoverWillClose(Notification(name: NSPopover.willCloseNotification))
        guard case .clearHotkeyCapture = intents.last else {
            throw MenuContractFailure.failed("popoverWillClose during capture must emit clearHotkeyCapture")
        }

        // Re-enter capture -> Escape clears hotkey
        controller.render(text: capText, flags: capFlags)
        if let esc = NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: [],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            characters: "\u{1B}",
            charactersIgnoringModifiers: "\u{1B}",
            isARepeat: false,
            keyCode: 53
        ) {
            controller.handleCaptureEvent(esc)
        }
        guard case .clearHotkeyCapture = intents.last else {
            throw MenuContractFailure.failed("Escape during capture must emit clearHotkeyCapture")
        }

        // Re-enter capture -> quit() MUST NOT emit spurious clearHotkeyCapture before .quit!
        intents.removeAll()
        controller.render(text: capText, flags: capFlags)
        controller.quit()
        controller.popoverWillClose(Notification(name: NSPopover.willCloseNotification))
        try expect(!intents.contains { if case .clearHotkeyCapture = $0 { return true }; return false },
                   "quit() while capturing must not emit spurious clearHotkeyCapture")
        guard case .quit = intents.last else {
            throw MenuContractFailure.failed("quit() must emit .quit")
        }

        // Render cleared (none) state
        let (noneText, noneFlags) = baseProjection(capturing: false, hotkeyValue: "(none)", hotkeyItalic: true)
        controller.render(text: noneText, flags: noneFlags)
        try expect(controller.hotkeyButton.attributedTitle.string == "On/off key/combo: (none)",
                   "cleared hotkey must render (none)")
        print("Given the On/off key/combo button, When capturing flags, bare F6, click-away, popoverWillClose, Escape, or Quit, Then all hotkey transitions hold")
    }

    // 5. Info (i) link, Accessibility Install/Installed states, and Read-only Log window Escape keyCode 53 close
    do {
        var intents: [NativeIntent] = []
        var openedURLs: [URL] = []
        let controller = try MenuBarController(
            assets: assets,
            displaySurfaces: false,
            openURL: { url in openedURLs.append(url); return true },
            emit: { intents.append($0) },
            terminate: {}
        )
        let (infoText, infoFlags) = baseProjection(installed: false, openInfo: true)
        controller.render(text: infoText, flags: infoFlags)
        try expect(openedURLs.map(\.absoluteString) == ["https://ai2ac.info"],
                   "info link must open projected https://ai2ac.info")
        try expect(intents.contains { if case .infoOpened = $0 { return true }; return false },
                   "successful website open must emit infoOpened")

        try expect(controller.accessibilityButton.isEnabled == true, "Install button must be enabled when untrusted")
        controller.installAccessibilityPressed()
        try expect(intents.contains { if case .installAccessibility = $0 { return true }; return false },
                   "Install click must emit installAccessibility")

        let (trustedText, trustedFlags) = baseProjection(installed: true)
        controller.render(text: trustedText, flags: trustedFlags)
        try expect(controller.accessibilityButton.title == "Installed", "trusted state must display Installed")
        try expect(controller.accessibilityButton.isEnabled == false, "Installed button must be non-interactive")

        controller.render(
            text: ["log_title": "AI2AutoClick Log", "log_text": "1  Clicking:Session:Query:Begin\n"],
            flags: ["log_visible": true]
        )
        try expect(controller.logTextView?.isEditable == false, "log window must be read-only")
        try expect(controller.logTextView?.string.contains("Clicking:Session:Query:Begin") == true,
                   "log window must render readable log text")
        if let logWindow = controller.logWindow,
           let esc = NSEvent.keyEvent(
               with: .keyDown,
               location: .zero,
               modifierFlags: [],
               timestamp: 0,
               windowNumber: logWindow.windowNumber,
               context: nil,
               characters: "\u{1B}",
               charactersIgnoringModifiers: "\u{1B}",
               isARepeat: false,
               keyCode: 53
           ) {
            logWindow.sendEvent(esc)
        }
        try expect(intents.contains { if case .closeLog = $0 { return true }; return false },
                   "Escape keyDown (keyCode 53) in log window must emit closeLog")
        print("Given Accessibility, Info (i), and Log surfaces, When activated and Escape-closed, Then all native contracts pass")
    }

    // 6. Popup preview/status real click toggles clicking while synthetic clicks are ignored; cgScreenRect, UpdateUiSurfaces, screen params, AX bypass, interleaved presses, and RunLoop-pumped sparkle burst
    do {
        var intents: [NativeIntent] = []
        var injectedEvent: NSEvent? = nil
        var popupOpen = false
        var primaryHeight: CGFloat = 900
        let popupFrame = NSRect(x: 100, y: 584, width: 264, height: 276) // CG: x=100, y=900-(584+276)=40
        let statusFrame = NSRect(x: 1200, y: 876, width: 28, height: 24) // CG: x=1200, y=900-(876+24)=0

        // Verify pure AppKit -> CoreGraphics conversion (primary, secondary above, secondary right, invalid) and inverse point conversion
        let convertedPopup = MenuBarController.cgScreenRect(for: popupFrame, primaryScreenHeight: primaryHeight)
        try expect(convertedPopup == NativeScreenRect(x: 100, y: 40, width: 264, height: 276),
                   "cgScreenRect must flip AppKit bottom-left Y to CoreGraphics top-left Y")
        let convertedStatus = MenuBarController.cgScreenRect(for: statusFrame, primaryScreenHeight: primaryHeight)
        try expect(convertedStatus == NativeScreenRect(x: 1200, y: 0, width: 28, height: 24),
                   "cgScreenRect must map top menu-bar rect to CG y=0")
        let abovePrimary = MenuBarController.cgScreenRect(
            for: NSRect(x: 200, y: 950, width: 264, height: 276),
            primaryScreenHeight: primaryHeight
        )
        try expect(abovePrimary == NativeScreenRect(x: 200, y: -326, width: 264, height: 276),
                   "cgScreenRect must map secondary display above primary to negative CoreGraphics Y")
        let rightOfPrimary = MenuBarController.cgScreenRect(
            for: NSRect(x: 1500, y: 400, width: 264, height: 276),
            primaryScreenHeight: primaryHeight
        )
        try expect(rightOfPrimary == NativeScreenRect(x: 1500, y: 224, width: 264, height: 276),
                   "cgScreenRect must preserve positive X offset on secondary display to the right of primary")
        try expect(MenuBarController.cgScreenRect(for: NSRect(x: 0, y: 0, width: 0, height: 10), primaryScreenHeight: primaryHeight) == nil,
                   "cgScreenRect must reject zero-width rects")
        let inversePoint = MenuBarController.appKitScreenPoint(fromCGPoint: NSPoint(x: 180, y: 150), primaryScreenHeight: primaryHeight)
        try expect(inversePoint == NSPoint(x: 180, y: 750),
                   "appKitScreenPoint must convert CoreGraphics Y back to AppKit Y")

        let controller = try MenuBarController(
            assets: assets,
            displaySurfaces: false,
            currentEvent: { injectedEvent },
            primaryScreenHeight: { primaryHeight },
            popupScreenRect: { popupOpen ? popupFrame : nil },
            statusItemScreenRect: { statusFrame },
            emit: { intents.append($0) },
            terminate: {}
        )
        let (text, flags) = baseProjection(isOn: false, rateTenths: 10, installed: false)
        controller.render(text: text, flags: flags)
        try expect(controller.preview.toolTip == "Click to toggle clicking on or off",
                   "preview tooltip must come from Rust-projected toggle_help")

        // Initial render reports statusItem surface with popup=nil
        let initialSurface = intents.last { if case .updateUiSurfaces = $0 { return true }; return false }
        guard case .updateUiSurfaces(let initPopup, let initStatus) = initialSurface,
              initPopup == nil,
              initStatus == convertedStatus else {
            throw MenuContractFailure.failed("initial render must emit updateUiSurfaces with status item bounds and nil popup")
        }

        // Open popover -> emits UpdateUiSurfaces with popup bounds
        popupOpen = true
        controller.popoverDidShow(Notification(name: NSPopover.didShowNotification))
        let shownSurface = intents.last { if case .updateUiSurfaces = $0 { return true }; return false }
        guard case .updateUiSurfaces(let openPopup, let openStatus) = shownSurface,
              openPopup == convertedPopup,
              openStatus == convertedStatus else {
            throw MenuContractFailure.failed("popoverDidShow must emit updateUiSurfaces with converted popup bounds")
        }

        // Display reconfiguration updates UpdateUiSurfaces automatically (ARCH-4)
        primaryHeight = 1080
        NotificationCenter.default.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        let resizedSurface = intents.last { if case .updateUiSurfaces = $0 { return true }; return false }
        guard case .updateUiSurfaces(let resizedPopup, let resizedStatus) = resizedSurface,
              resizedPopup == NativeScreenRect(x: 100, y: 220, width: 264, height: 276),
              resizedStatus == NativeScreenRect(x: 1200, y: 180, width: 28, height: 24) else {
            throw MenuContractFailure.failed("didChangeScreenParametersNotification must refresh UpdateUiSurfaces")
        }
        primaryHeight = 900
        NotificationCenter.default.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)

        // Synthetic click helper (in-memory CGEvent with eventSourceUserData == syntheticClickUserData())
        func makeClickEvent(type: CGEventType = .leftMouseUp, synthetic: Bool) -> NSEvent? {
            guard let cg = CGEvent(
                mouseEventSource: nil,
                mouseType: type,
                mouseCursorPosition: CGPoint(x: 180, y: 150),
                mouseButton: .left
            ) else { return nil }
            if synthetic {
                cg.setIntegerValueField(.eventSourceUserData, value: syntheticClickUserData())
            }
            return NSEvent(cgEvent: cg)
        }

        let syntheticDown = makeClickEvent(type: .leftMouseDown, synthetic: true)
        let syntheticUp = makeClickEvent(type: .leftMouseUp, synthetic: true)
        let realEvent = makeClickEvent(type: .leftMouseUp, synthetic: false)
        try expect(syntheticUp != nil && MenuBarController.isSyntheticClick(syntheticUp),
                   "synthetic CGEvent stamped with syntheticClickUserData must be detected as synthetic")
        try expect(realEvent != nil && !MenuBarController.isSyntheticClick(realEvent),
                   "unstamped CGEvent must be treated as a real user click")

        // Synthetic clicks on status icon AND all mouse-driven popover actions MUST be ignored (QUAL-6)
        intents.removeAll()
        injectedEvent = syntheticUp
        controller.statusIconClicked()
        controller.handlePopupToggleClick(event: syntheticUp)
        controller.hotkeyButtonPressed()
        controller.installAccessibilityPressed()
        controller.showInfo()
        controller.showLog()
        controller.quit()
        controller.rateStepperChanged()
        try expect(intents.isEmpty, "synthetic clicks on status bar or popover controls must emit zero intents")

        // Accessibility actions MUST succeed even when currentEvent() is a stale synthetic event (QUAL-6)
        _ = controller.preview.accessibilityPerformPress()
        _ = controller.statusLine.accessibilityPerformPress()
        let axAction = controller.button.accessibilityCustomActions()?.first
        try expect(axAction?.handler?() == true, "status button AX custom action must succeed with stale synthetic currentEvent")
        let axToggles = intents.filter { if case .toggleFromPopup = $0 { return true }; return false }.count
        let axStops = intents.filter { if case .stopFromMenuBar = $0 { return true }; return false }.count
        try expect(axToggles == 2 && axStops == 1,
                   "AX presses on preview, statusLine, and status button must bypass synthetic currentEvent filtering")

        // Interleaved synthetic mouseDown/mouseUp during a real user press must NOT cancel the real click (QUAL-4)
        intents.removeAll()
        injectedEvent = realEvent
        if let realDown = NSEvent.mouseEvent(
            with: .leftMouseDown,
            location: NSPoint(x: 110, y: 180),
            modifierFlags: [],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            eventNumber: 10,
            clickCount: 1,
            pressure: 1.0
        ), let realUp = NSEvent.mouseEvent(
            with: .leftMouseUp,
            location: NSPoint(x: 110, y: 180),
            modifierFlags: [],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            eventNumber: 11,
            clickCount: 1,
            pressure: 0.0
        ), let synthDown = syntheticDown, let synthUp = syntheticUp {
            controller.preview.mouseDown(with: realDown)
            controller.preview.mouseDown(with: synthDown)
            controller.preview.mouseUp(with: synthUp)
            controller.preview.mouseUp(with: realUp)
        }
        let interleavedToggles = intents.filter { if case .toggleFromPopup = $0 { return true }; return false }.count
        try expect(interleavedToggles == 1,
                   "interleaved synthetic clicks during a real press on preview must not cancel the real click")

        // Sparkle delta projection persists across RunLoop tick (not 0ms!), clears on popoverWillClose, and auto-removes after animation (ARCH-2/QUAL-1)
        intents.removeAll()
        controller.render(
            text: ["sparkle_x": "180.00", "sparkle_y": "150.00", "sparkle_seq": "1"],
            flags: [:]
        )
        try expect(intents.isEmpty, "sparkle delta render must not emit any control or error intent")
        try expect(controller.sparkleBurstCount == 1, "sparkle delta must trigger one burst overlay")
        try expect(controller.lastSparkleLocalPoint == NSPoint(x: 80, y: 166),
                   "sparkle local point must convert CG (180,150) inside popup AppKit (100,584) to (80,166)")
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        let stillAliveMidAnimation = controller.popover.contentViewController?.view.layer?.sublayers?.contains(where: { $0.name == "ai2ac.sparkle" }) == true
        try expect(stillAliveMidAnimation, "sparkle CALayer must remain alive mid-animation after RunLoop tick (not removed at 0ms)")

        // Closing popover clears popup exclusion rect AND any in-flight sparkle sublayers immediately
        popupOpen = false
        controller.popoverWillClose(Notification(name: NSPopover.willCloseNotification))
        let closedSurface = intents.last { if case .updateUiSurfaces = $0 { return true }; return false }
        guard case .updateUiSurfaces(let closedPopup, let closedStatus) = closedSurface,
              closedPopup == nil,
              closedStatus == convertedStatus else {
            throw MenuContractFailure.failed("popoverWillClose must clear popup surface bounds")
        }
        let remainingAfterClose = controller.popover.contentViewController?.view.layer?.sublayers?.contains(where: { $0.name == "ai2ac.sparkle" }) == true
        try expect(!remainingAfterClose, "popoverWillClose must clear in-flight sparkle sublayers immediately")

        // Re-open and verify automatic post-animation sparkle cleanup after RunLoop runs past duration
        popupOpen = true
        controller.render(
            text: ["sparkle_x": "180.00", "sparkle_y": "150.00", "sparkle_seq": "2"],
            flags: [:]
        )
        RunLoop.main.run(until: Date().addingTimeInterval(0.55))
        let remainingAfterFinish = controller.popover.contentViewController?.view.layer?.sublayers?.contains(where: { $0.name == "ai2ac.sparkle" }) == true
        try expect(!remainingAfterFinish, "sparkle CALayer must auto-remove cleanly after animation completes")
        print("Given popup toggle, synthetic click filtering, AX bypass, multi-display bounds, and RunLoop-pumped sparkle bursts, When exercised, Then all contracts pass")
    }
}
#endif
// end MenuBarContractTests.swift
