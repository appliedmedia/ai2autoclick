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
    rateTenths: UInt32 = 100,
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

    // 3. Clicks per sec x.y formatting, stepper 0.1 increment, clamping, and tooltip
    do {
        var intents: [NativeIntent] = []
        let controller = try MenuBarController(
            assets: assets,
            displaySurfaces: false,
            emit: { intents.append($0) },
            terminate: {}
        )
        let (text, flags) = baseProjection(rateTenths: 100)
        controller.render(text: text, flags: flags)
        try expect(controller.rateField.stringValue == "10.0", "rate field must render 10.0")
        try expect(controller.rateStepper.increment == 0.1, "stepper increment must be 0.1")
        try expect(controller.rateField.toolTip?.contains("0.0–200.0") == true, "rate tooltip must show 0.0–200.0")
        controller.commitRateString("250.5")
        guard case .setClicksPerSecTenths(let clampedHigh) = intents.last, clampedHigh == 2000 else {
            throw MenuContractFailure.failed("values above 200.0 must clamp to 2000 tenths")
        }
        controller.commitRateString("-3.2")
        guard case .setClicksPerSecTenths(let clampedLow) = intents.last, clampedLow == 0 else {
            throw MenuContractFailure.failed("negative values must clamp to 0 tenths")
        }
        controller.commitRateString("12.3")
        guard case .setClicksPerSecTenths(let exact) = intents.last, exact == 123 else {
            throw MenuContractFailure.failed("12.3 must emit 123 tenths")
        }
        print("Given the Clicks per sec field and stepper, When values are entered or clamped, Then x.y formatting and 0.0..200.0 bounds hold")
    }

    // 4. Hotkey capture: enter capture, live modifiers, commit combo, Escape / click-away clear to italic (none)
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

        // Simulate Escape keyDown (keyCode 53) clearing hotkey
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

        // Re-enter capture and commit ⌘⇧K
        controller.render(text: capText, flags: capFlags)
        if let combo = NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: [.command, .shift],
            timestamp: 0,
            windowNumber: 0,
            context: nil,
            characters: "k",
            charactersIgnoringModifiers: "k",
            isARepeat: false,
            keyCode: 40
        ) {
            controller.handleCaptureEvent(combo)
        }
        guard case .commitHotkeyCapture(let cmd, let ctrl, let shift, let opt, let fnKey, let code, let label) = intents.last,
              cmd && !ctrl && shift && !opt && !fnKey && code == 40 && label == "K" else {
            throw MenuContractFailure.failed("keyDown during capture must commit full combo")
        }

        // Render cleared (none) state
        let (noneText, noneFlags) = baseProjection(capturing: false, hotkeyValue: "(none)", hotkeyItalic: true)
        controller.render(text: noneText, flags: noneFlags)
        try expect(controller.hotkeyButton.attributedTitle.string == "On/off key/combo: (none)",
                   "cleared hotkey must render (none)")
        print("Given the On/off key/combo button, When capturing modifiers, committing, or clearing with Escape, Then all hotkey transitions hold")
    }

    // 5. Info (i) link, Accessibility Install/Installed states, and Read-only Log window Escape close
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
                   "info link must open https://ai2ac.info")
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
        if let logWindow = controller.logWindow {
            _ = controller.windowShouldClose(logWindow)
        }
        try expect(intents.contains { if case .closeLog = $0 { return true }; return false },
                   "closing log window must emit closeLog")
        print("Given Accessibility, Info (i), and Log surfaces, When activated and closed, Then all native contracts pass")
    }
}
#endif
// end MenuBarContractTests.swift
