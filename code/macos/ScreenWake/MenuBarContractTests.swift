// MenuBarContractTests.swift Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
#if SCREENWAKE_CONTRACT_TESTS
import AppKit
import Darwin

@MainActor
final class MenuContractApplication: NSApplication {
    private final class EventWaits {
        let trackingWindow: Int?
        var onReleaseRequest: (@MainActor () -> Void)?
        var dequeuedRelease = false
        var unexpectedWait = false

        init(trackingWindow: Int?, onReleaseRequest: (@MainActor () -> Void)?) {
            self.trackingWindow = trackingWindow
            self.onReleaseRequest = onReleaseRequest
        }
    }

    private var eventWaits: EventWaits?

    func observeEventWaits(
        _ name: String, trackingWindow: Int? = nil, onReleaseRequest: (@MainActor () -> Void)? = nil,
        _ deliver: () -> Void
    ) -> (dequeuedRelease: Bool, unexpectedWait: Bool) {
        let observation = EventWaits(trackingWindow: trackingWindow, onReleaseRequest: onReleaseRequest)
        let watchdog = DispatchWorkItem {
            FileHandle.standardError.write(Data("AppKit event delivery did not return in \(name)\n".utf8))
            exit(EXIT_FAILURE)
        }
        DispatchQueue.global().asyncAfter(deadline: .now() + .seconds(10), execute: watchdog)
        eventWaits = observation
        defer {
            eventWaits = nil
            watchdog.cancel()
        }
        deliver()
        return (observation.dequeuedRelease, observation.unexpectedWait)
    }

    override func nextEvent(matching mask: NSEvent.EventTypeMask, until expiration: Date?,
                            inMode mode: RunLoop.Mode, dequeue flag: Bool) -> NSEvent? {
        // A nil or distant-past deadline polls the queue without waiting.
        if let observation = eventWaits {
            if let expiration, expiration > .distantPast,
               observation.trackingWindow == nil || observation.dequeuedRelease {
                observation.unexpectedWait = true
            }
            if flag, mask.contains(.leftMouseUp), let postRelease = observation.onReleaseRequest {
                observation.onReleaseRequest = nil
                postRelease()
            }
        }
        let event = super.nextEvent(matching: mask, until: expiration, inMode: mode, dequeue: flag)
        if flag, let event, event.type == .leftMouseUp,
           let observation = eventWaits, event.windowNumber == observation.trackingWindow {
            observation.dequeuedRelease = true
        }
        return event
    }
}

@MainActor
final class MenuContractPointer {
    var buttons = 0
    var buttonReads = 0
    var location = NSPoint(x: 3000, y: 4000)
    var uptime: TimeInterval = 0

    func readButtons() -> Int {
        buttonReads += 1
        return buttons
    }
}

enum MenuContractFailure: Error {
    case failed(String)
}

private func hoverFixtureCopy(protection: String = "Off") -> [String: String] {
    [
        "hover_protection_label": "No Sleep:", "hover_protection_value": protection,
        "hover_corner_label": "Block Sleep Corners:", "hover_corner_value": "Click to install",
        "corner_intent": "install",
        "hover_version_label": "Version:", "hover_log_label": "Log:", "hover_site_label": "Website:",
    ]
}

@MainActor
func runLogWindowContract(assets: URL) throws {
    _ = MenuContractApplication.shared
    var inputs: [NativeIntent] = []
    let view = try MenuBarController(
        assets: assets, displaySurfaces: false, makeStatusButton: { _ in (nil, NSButton()) },
        emit: { inputs.append($0) }, terminate: {}
    )
    let basename = "20261117tu100720_ai2sw.log"
    let path = "/private/example/Library/Logs/AI2ScreenWake/\(basename)"
    let rows = (0..<320).map { "\($0)  Log:Session:History:Query" }
    let content = ([path] + rows).joined(separator: "\n") + "\n"
    let observed = ObservedMenu()
    observed.attach(view)
    observed.observed(text: ["log_title": basename, "log_text": content], flags: ["log_visible": true])
    let started = DispatchTime.now()
    let deadline = started + .seconds(120)
    while view.logTextView == nil {
        guard DispatchTime.now() < deadline else {
            let seconds = Double(DispatchTime.now().uptimeNanoseconds - started.uptimeNanoseconds) / 1e9
            throw MenuContractFailure.failed("The log render did not arrive after \(seconds) seconds")
        }
        _ = CFRunLoopRunInMode(.defaultMode, 0.01, true)
    }
    guard let log = view.logTextView, let scroll = log.enclosingScrollView, let window = view.logWindow,
          let layout = log.layoutManager, let container = log.textContainer,
          window.title == basename, log.string == content, log.isSelectable, !log.isEditable else {
        throw MenuContractFailure.failed("The viewer did not show the complete selectable log from Rust")
    }
    func bounds(of line: String) -> NSRect {
        let range = (content as NSString).range(of: line)
        let glyphs = layout.glyphRange(forCharacterRange: range, actualCharacterRange: nil)
        return layout.boundingRect(forGlyphRange: glyphs, in: container)
            .offsetBy(dx: log.textContainerOrigin.x, dy: log.textContainerOrigin.y)
    }
    let newest = bounds(of: rows[319])
    guard !newest.isEmpty, scroll.documentVisibleRect.intersects(newest),
          !scroll.documentVisibleRect.intersects(bounds(of: path)) else {
        throw MenuContractFailure.failed("LogOpensAtNewest: the newest line at the bottom is not visible on open")
    }
    let selected = "\(rows[0])\n\(rows[1])"
    let selection = (content as NSString).range(of: selected)
    log.setSelectedRange(selection)
    log.scrollRangeToVisible(selection)
    let pasteboard = NSPasteboard.withUniqueName()
    defer { pasteboard.releaseGlobally() }
    let wroteSelection = log.writeSelection(to: pasteboard, types: log.writablePasteboardTypes)
    let copied = pasteboard.string(forType: .string)
    guard wroteSelection, copied == selected else {
        throw MenuContractFailure.failed(
            "LogTextSelection: selection \(log.selectedRange()) expected \(selection); " +
            "write=\(wroteSelection) copied=\(String(describing: copied))"
        )
    }
    let menu = [
        "status": "Mode: Can Sleep", "icon_asset": "menu-off", "preview_asset": "preview-off", "badge": "",
        "accessibility": "AI2ScreenWake protection: Off", "show_log": "Log...", "open_menu": "Open menu",
        "quit": "Quit", "error": "", "tooltip": "Off", "cycle_preview": "Cycle TV",
        "version": buildVersion(), "info_label": "About AI2ScreenWake",
        "info_help": "Open the AI2ScreenWake website", "info_url": "https://ai2sw.info",
        "corner_help": "Block Sleep Corners: Install",
    ].merging(hoverFixtureCopy()) { current, _ in current }
    let previousOrigin = scroll.contentView.bounds.origin
    observed.receive(text: menu, flags: [
        "quit_enabled": true, "toggle_enabled": true, "corner_installed": false, "corner_on": true,
    ])
    guard view.showLogItem.title == "Log...", log.selectedRange() == selection,
          scroll.contentView.bounds.origin == previousOrigin else {
        throw MenuContractFailure.failed("An unrelated render changed the reader's selection or scroll position")
    }
    print("Given a log longer than the viewport, When it opens, Then the newest line is visible")
    print("Given a read-only log, When a selection crosses a newline, Then copy preserves both lines")

    guard !view.windowShouldClose(window), inputs.last == .closeLog else {
        throw MenuContractFailure.failed("Window close must report the typed log dismissal")
    }
    orderInvisible(window)
    defer { window.orderOut(nil) }
    guard window.isVisible, window.makeFirstResponder(log), window.firstResponder === log else {
        throw MenuContractFailure.failed("The read-only log must take focus before the Escape test")
    }
    let beforeEscape = inputs.count
    try sendEscape(to: window)
    guard Array(inputs.dropFirst(beforeEscape)) == [.closeLog], window.isVisible else {
        throw MenuContractFailure.failed("LogEscapeRequestsClose: Escape must emit one CloseLog and wait for Rust")
    }
    observed.receive(text: [:], flags: ["log_visible": false])
    guard !window.isVisible, log.string.isEmpty else {
        throw MenuContractFailure.failed("The Rust render must hide the log and release its text")
    }
    print("Given a focused read-only log, When the window receives Escape, Then it sends CloseLog once")
}

@MainActor
private func orderInvisible(_ window: NSWindow) {
    window.alphaValue = 0
    window.ignoresMouseEvents = true
    window.orderBack(nil)
}

@MainActor
private func sendEscape(to window: NSWindow) throws {
    guard let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
        context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
        isARepeat: false, keyCode: 53
    ) else {
        throw MenuContractFailure.failed("Cannot construct the Escape event")
    }
    window.sendEvent(event)
}

@MainActor
private func drainMainQueue(after action: String) throws {
    let sentinel = DispatchSemaphore(value: 0)
    DispatchQueue.main.async { sentinel.signal() }
    let timeout = 5
    let deadline = DispatchTime.now() + .seconds(timeout)
    while DispatchTime.now() < deadline {
        if sentinel.wait(timeout: .now()) == .success { return }
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.001))
    }
    throw MenuContractFailure.failed("Main queue did not drain within \(timeout) seconds after \(action)")
}

@MainActor
final class MenuImageButton: NSButton {
    var imageWrites = 0
    override var image: NSImage? {
        get { super.image }
        set {
            imageWrites += 1
            super.image = newValue
        }
    }
}

@MainActor
final class MenuContractPopover: NSPopover {
    let host = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 176, height: 188),
        styleMask: .borderless, backing: .buffered, defer: false
    )
    var presentations = 0

    override func show(relativeTo positioningRect: NSRect, of positioningView: NSView, preferredEdge: NSRectEdge) {
        host.isReleasedWhenClosed = false
        host.contentView = contentViewController?.view
        host.makeFirstResponder(host.initialFirstResponder)
        presentations += 1
    }
}

@MainActor
private final class InvisiblePopoverContent: NSView {
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        window?.alphaValue = 0
        window?.ignoresMouseEvents = true
    }
}

@MainActor
func runMenuBarContracts(assets: URL) throws {
    try runLogWindowContract(assets: assets)
    guard let nativeApplication = MenuContractApplication.shared as? MenuContractApplication else {
        throw MenuContractFailure.failed("The native event delivery witness must use the shared contract application")
    }
    NSApplication.shared.setActivationPolicy(.prohibited)
    var inputs: [NativeIntent] = []
    var exits = 0
    var requestedWidths: [CGFloat] = []
    let view = try MenuBarController(
        assets: assets, displaySurfaces: false,
        makeStatusButton: { width in
            requestedWidths.append(width)
            let thickness = NSStatusBar.system.thickness
            let length = width == NSStatusItem.squareLength ? thickness : width
            let button = MenuImageButton(frame: NSRect(x: 0, y: 0, width: length, height: thickness))
            button.isBordered = false
            return (nil, button)
        },
        emit: { inputs.append($0) },
        terminate: { exits += 1 }
    )
    func require(_ value: @autoclosure () -> Bool, _ why: String) throws {
        if !value() { throw MenuContractFailure.failed(why) }
    }
    var nativeFailures: [String] = []
    let routePopover = MenuContractPopover()
    var routeInputs: [NativeIntent] = []
    let pointer = MenuContractPointer()
    var toggleButtonStates: [Int] = []
    var openedURLs: [String] = []
    var acceptURL = true
    let routeView = try MenuBarController(
        assets: assets, displaySurfaces: true, popover: routePopover,
        makeStatusButton: { _ in
            let size = NSStatusBar.system.thickness
            return (nil, NSStatusBarButton(frame: NSRect(x: 0, y: 0, width: size, height: size)))
        },
        openURL: { url in openedURLs.append(url.absoluteString); return acceptURL },
        pressedMouseButtons: { pointer.readButtons() },
        mouseLocation: { pointer.location }, uptime: { pointer.uptime },
        emit: {
            routeInputs.append($0)
            if $0 == .toggle { toggleButtonStates.append(pointer.buttons) }
        }, terminate: {}
    )
    let routeWindow = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 100, height: 100),
        styleMask: .borderless, backing: .buffered, defer: false
    )
    routeWindow.isReleasedWhenClosed = false
    routeWindow.contentView?.addSubview(routeView.button)
    defer { routeView.button.removeFromSuperview(); routeWindow.close(); routePopover.host.close() }
    let routeText = [
        "status": "Mode: Can Sleep", "icon_asset": "menu-off", "preview_asset": "preview-off", "badge": "",
        "accessibility": "AI2ScreenWake protection: Off", "show_log": "Log...", "open_menu": "Open menu",
        "quit": "Quit", "error": "", "tooltip": "Off", "cycle_preview": "Cycle TV",
        "version": buildVersion(),
        "info_label": "About AI2ScreenWake", "info_help": "Open the AI2ScreenWake website",
        "info_url": "https://ai2sw.info",
        "corner_help": "Block Sleep Corners: Install",
    ].merging(hoverFixtureCopy()) { current, _ in current }
    let routeFlags = ["terminate": false, "quit_enabled": true,
                      "toggle_enabled": true, "corner_enabled": true,
                      "corner_installed": false, "corner_on": true]
    routeView.render(text: routeText, flags: routeFlags)
    func routed(_ type: NSEvent.EventType, x: CGFloat = 11, control: Bool = false,
                timestamp: TimeInterval? = nil, statusButton: NSButton? = nil) -> NSEvent {
        let button = statusButton ?? routeView.button
        return NSEvent.mouseEvent(
            with: type, location: button.convert(NSPoint(x: x, y: 11), to: nil),
            modifierFlags: control ? .control : [], timestamp: timestamp ?? ProcessInfo.processInfo.systemUptime,
            windowNumber: button.window!.windowNumber, context: nil, eventNumber: 1,
            clickCount: 1, pressure: type == .leftMouseUp ? 0 : 1
        )!
    }
    func pumpRoute(_ boundary: String, until observed: () -> Bool) throws {
        let timeout = DispatchTime.now() + .seconds(10)
        while !observed() {
            try require(DispatchTime.now() < timeout, "AppKit did not reach \(boundary)")
            if let event = NSApplication.shared.nextEvent(
                matching: .any, until: Date(timeIntervalSinceNow: 0.005), inMode: .default, dequeue: true
            ) {
                NSApplication.shared.sendEvent(event)
            }
            RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.001))
        }
    }
    func observePollOpportunity(in name: String) throws {
        var fired = false
        // This marker is due after the next 15-ms press poll, if that poll is still active.
        let marker = Timer(timeInterval: 0.02, repeats: false) { _ in
            MainActor.assumeIsolated { fired = true }
        }
        RunLoop.main.add(marker, forMode: .common)
        defer { marker.invalidate() }
        try pumpRoute("the poll marker in \(name)") { fired }
    }
    func dequeueOwn(_ event: NSEvent) throws -> NSEvent {
        NSApplication.shared.postEvent(event, atStart: true)
        guard let next = NSApplication.shared.nextEvent(
            matching: NSEvent.EventTypeMask(rawValue: UInt64(1) << event.type.rawValue),
            until: Date(timeIntervalSinceNow: 10), inMode: .default, dequeue: true
        ) else {
            throw MenuContractFailure.failed("The own-process queue did not return \(event.type)")
        }
        try require(next.type == event.type && next.windowNumber == event.windowNumber,
                    "Own queue expected \(event), got \(next), current \(String(describing: NSApplication.shared.currentEvent))")
        return next
    }
    func dismissOpenMenuCase() throws {
        var intents: [NativeIntent] = []
        let hardware = MenuContractPointer()
        let menu = try MenuBarController(
            assets: assets,
            makeStatusButton: { width in
                let size = width == NSStatusItem.squareLength ? NSStatusBar.system.thickness : width
                return (nil, NSStatusBarButton(frame: NSRect(x: 0, y: 0, width: size, height: size)))
            },
            pressedMouseButtons: { hardware.readButtons() },
            mouseLocation: { hardware.location }, uptime: { hardware.uptime },
            emit: { intents.append($0) }, terminate: {}
        )
        let anchor = NSWindow(
            contentRect: NSRect(x: -20000, y: -20000, width: 100, height: 100),
            styleMask: .borderless, backing: .buffered, defer: false
        )
        anchor.isReleasedWhenClosed = false
        anchor.alphaValue = 0
        anchor.ignoresMouseEvents = true
        anchor.contentView?.addSubview(menu.button)
        // An ordered, invisible anchor lets the real transient popover process own-queue events.
        menu.popover.contentViewController?.view.addSubview(InvisiblePopoverContent(frame: .zero))
        anchor.orderBack(nil)
        defer { menu.popover.close(); menu.button.removeFromSuperview(); anchor.close() }

        for enabled in [false, true] {
            var text = routeText
            let mode = enabled ? "on" : "off"
            let name = "dismiss-open-menu-\(mode)"
            text["status"] = enabled ? "Mode: No Sleep" : "Mode: Can Sleep"
            text["icon_asset"] = "menu-\(mode)"
            text["preview_asset"] = "preview-\(mode)"
            menu.render(text: text, flags: routeFlags)
            let icon = menu.button.image
            let face = menu.preview.image
            NSApplication.shared.sendEvent(routed(.rightMouseUp, statusButton: menu.button))
            try require(menu.popover.isShown && menu.popover.contentViewController?.view.window?.alphaValue == 0,
                        "Given a shown, invisible real transient menu, with protection \(mode)")
            let before = intents.count
            hardware.buttons = 1
            let down = try dequeueOwn(routed(.leftMouseDown, statusButton: menu.button))
            hardware.uptime = down.timestamp
            let closedDuringDequeue = !menu.popover.isShown
            NSApplication.shared.sendEvent(down)
            let closedOnDown = !menu.popover.isShown
            let syntheticUp = routed(.leftMouseUp, timestamp: down.timestamp, statusButton: menu.button)
            NSApplication.shared.postEvent(syntheticUp, atStart: true)
            _ = nativeApplication.observeEventWaits(name, trackingWindow: anchor.windowNumber) {
                menu.button.mouseDown(with: down)
            }
            if enabled { hardware.uptime = down.timestamp + 0.46 }
            let buttonReads = hardware.buttonReads
            try observePollOpportunity(in: name)
            hardware.buttons = 0
            NSApplication.shared.sendEvent(routed(.leftMouseUp, statusButton: menu.button))
            try observePollOpportunity(in: name)
            let passed = closedDuringDequeue && closedOnDown && !menu.popover.isShown && intents.count == before &&
                hardware.buttonReads == buttonReads &&
                menu.button.image === icon && menu.preview.image === face && menu.statusLine.stringValue == text["status"]
            if !passed {
                nativeFailures.append("DismissOpenStatusMenu: \(mode), closedDuringDequeue=\(closedDuringDequeue), closedOnDown=\(closedOnDown), shownAfterRelease=\(menu.popover.isShown), intents=\(Array(intents.dropFirst(before)))")
                menu.popover.close()
            }
            print("Given a real transient menu with protection \(mode), When status Down reaches monitor and cell, Then it only dismisses")
            print("ACTUAL_STATUS_ROUTE case=\(name) closedDuringDequeue=\(closedDuringDequeue) held=\(enabled) passed=\(passed)")

            let afterDismissal = intents.count
            hardware.buttons = 1
            let nextDown = try dequeueOwn(routed(.leftMouseDown, statusButton: menu.button))
            hardware.uptime = nextDown.timestamp
            NSApplication.shared.sendEvent(nextDown)
            try require(intents.count == afterDismissal, "The next closed-menu click must wait for actual release")
            hardware.buttons = 0
            try pumpRoute("the closed-menu release in \(name)") { intents.count > afterDismissal }
            try require(Array(intents.dropFirst(afterDismissal)) == [.toggle] && !menu.popover.isShown,
                        "The next closed-menu click must toggle once without reopening")
        }
    }
    func releaseRaceCase(_ name: String, nextPress: Bool) throws {
        routeView.render(text: routeText, flags: routeFlags)
        let before = routeInputs.count
        let opened = routePopover.presentations
        let togglesBefore = toggleButtonStates.count
        let image = routeView.button.image
        pointer.buttons = 1
        pointer.location = NSPoint(x: 3000, y: 4000)
        let down = routed(.leftMouseDown)
        pointer.uptime = down.timestamp
        NSApplication.shared.sendEvent(down)
        NSApplication.shared.sendEvent(routed(.leftMouseUp, timestamp: down.timestamp))
        try require(routeInputs.count == before, "Synthetic Up never resolves the first press in \(name)")
        let reads = pointer.buttonReads
        pointer.buttons = 0
        if nextPress {
            let nextDown = routed(.leftMouseDown, timestamp: down.timestamp + 0.001)
            pointer.uptime = nextDown.timestamp
            pointer.buttons = 1
            NSApplication.shared.sendEvent(nextDown)
            NSApplication.shared.sendEvent(nextDown)
            NSApplication.shared.sendEvent(routed(.leftMouseUp, timestamp: nextDown.timestamp))
            try require(pointer.buttonReads == reads && Array(routeInputs.dropFirst(before)) == [.toggle],
                        "A distinct Down must resolve the first release once with no intervening poll")
            pointer.buttons = 0
        } else {
            pointer.location.x += 20
        }
        let expected = nextPress ? 2 : 1
        try pumpRoute("the last release in \(name)") { routeInputs.count - before >= expected }
        let actual = Array(routeInputs.dropFirst(before))
        let passed = actual == Array(repeating: NativeIntent.toggle, count: expected) &&
            routePopover.presentations == opened && routeView.button.image === image
        if !passed {
            nativeFailures.append("ReleaseBoundaryRace: \(name), expected=\(expected), actual=\(actual)")
        }
        let settled = routeInputs.count
        NSApplication.shared.sendEvent(routed(.leftMouseUp))
        NSApplication.shared.sendEvent(routed(.leftMouseUp))
        try require(routeInputs.count == settled, "Late Up cannot duplicate a resolved click in \(name)")
        print("Given \(name), When release transitions occur before the next poll, Then each completed press toggles once")
        print("ACTUAL_STATUS_ROUTE class=\(type(of: routeView.button)) case=\(name) expected=\(expected) inputs=\(actual.count) toggleButtonStates=\(Array(toggleButtonStates.dropFirst(togglesBefore))) passed=\(passed)")
        pointer.location = NSPoint(x: 3000, y: 4000)
        routeView.render(text: routeText, flags: routeFlags)
    }
    let pressSanity = ProcessInfo.processInfo.environment["AI2SW_NATIVE_PRESS_SANITY"] == "1"
    func routeCase(_ name: String, held: Bool = false, control: Bool = false, tracking: Bool = true,
                   forwarded: Bool = false,
                   dragX: CGFloat? = nil, outside: Bool = false,
                   disable: Bool = false, refreshDisabled: Bool = false,
                   realMouseUp: Bool = false, closing: Bool = false) throws {
        if pressSanity && ![
            "synthetic-up-hold", "synthetic-up-short", "real-up-short", "within-16-point-release",
            "deliberate-drag", "control", "disabled", "closing",
        ].contains(name) { return }
        let before = routeInputs.count
        let opened = routePopover.presentations
        let togglesBefore = toggleButtonStates.count
        var noDownToggle = false
        var openedBeforeUp = false
        let cancelled = disable || outside || closing || (dragX.map { abs($0 - 11) > 16 } ?? false)
        let context = control || (held && !cancelled)
        pointer.buttons = 1
        pointer.location = NSPoint(x: 3000, y: 4000)
        let pointerOrigin = pointer.location
        let originalImage = routeView.button.image
        defer { pointer.buttons = 0 }
        func release() {
            noDownToggle = routeInputs.dropFirst(before).allSatisfy { $0 == .queryCorners }
            openedBeforeUp = pointer.buttons == 1 && routePopover.presentations == opened + 1
            pointer.buttons = 0
            if realMouseUp { NSApplication.shared.postEvent(routed(.leftMouseUp), atStart: false) }
        }
        let down: NSEvent
        if forwarded {
            _ = try dequeueOwn(NSEvent.otherEvent(
                with: .applicationDefined, location: .zero, modifierFlags: [],
                timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: routeWindow.windowNumber,
                context: nil, subtype: 0, data1: 0, data2: 0
            )!)
            down = routed(.leftMouseDown, control: control)
        } else {
            down = try dequeueOwn(routed(.leftMouseDown, control: control))
        }
        pointer.uptime = down.timestamp
        let syntheticUp = routed(.leftMouseUp, timestamp: down.timestamp)
        try require(syntheticUp.timestamp == down.timestamp,
                    "Given the macOS 27 status stream, Then synthetic Up has the exact Down timestamp")
        print("Given \(name) with button-state 1, When status Down and synthetic Up arrive, Then only polled hardware release may toggle")
        if !realMouseUp && (tracking || forwarded) {
            NSApplication.shared.postEvent(syntheticUp, atStart: false)
        }
        if tracking || forwarded {
            try require(routeWindow.contentView?.hitTest(down.locationInWindow) === routeView.button,
                        "The native event must hit the actual status button")
            let waits = nativeApplication.observeEventWaits(
                name, trackingWindow: routeWindow.windowNumber, onReleaseRequest: {
                    if realMouseUp { release() }
                }
            ) {
                routeView.button.mouseDown(with: down)
            }
            try require(waits.dequeuedRelease, "Inherited native tracking did not dequeue its own queued release in \(name)")
            try require(!waits.unexpectedWait,
                        "Inherited native tracking requested a blocking event wait after its queued release in \(name)")
        } else {
            let waits = nativeApplication.observeEventWaits(name) { NSApplication.shared.sendEvent(down) }
            try require(!waits.unexpectedWait, "ActualStatusButtonRoute: Down requested a nested event wait in \(name)")
            if !realMouseUp { NSApplication.shared.sendEvent(try dequeueOwn(syntheticUp)) }
        }
        if !realMouseUp {
            try require(pointer.buttons == 1 &&
                        routeInputs.dropFirst(before).allSatisfy { $0 == .queryCorners } &&
                        routeView.button.image === originalImage,
                        "SyntheticUpWhilePressed: \(name) must retain button state/icon and permit only the menu's typed corner query before release: \(Array(routeInputs.dropFirst(before)))")
            if let x = outside ? -20 : dragX {
                let reads = pointer.buttonReads
                pointer.location.x = pointerOrigin.x + x - 11
                NSApplication.shared.sendEvent(routed(.leftMouseDragged, x: x))
                try pumpRoute("held travel in \(name)") { pointer.buttonReads > reads }
            }
            if disable || refreshDisabled {
                var disabled = routeFlags
                disabled["toggle_enabled"] = false
                routeView.render(text: routeText, flags: disabled)
            }
            if closing { routeView.render(text: [:], flags: ["terminate": true]) }
            if held {
                if !cancelled {
                    pointer.uptime = down.timestamp + 0.44
                    let reads = pointer.buttonReads
                    try pumpRoute("the press poll before the hold threshold in \(name)") { pointer.buttonReads > reads }
                    try require(routePopover.presentations == opened, "The menu opened before the hold threshold in \(name)")
                }
                pointer.uptime = down.timestamp + 0.46
                if cancelled {
                    try observePollOpportunity(in: name)
                } else {
                    try pumpRoute("the menu presentation while held in \(name)") { routePopover.presentations > opened }
                }
            }
            release()
        }
        let expected: [NativeIntent] = context ? [.queryCorners] : (cancelled ? [] : [.toggle])
        if expected == [.toggle] {
            try pumpRoute("the observed release in \(name)") { routeInputs.count > before }
        } else {
            try observePollOpportunity(in: name)
        }
        if !noDownToggle || Array(routeInputs.dropFirst(before)) != expected ||
            (context && !openedBeforeUp) || routePopover.presentations != opened + (context ? 1 : 0) {
            nativeFailures.append("ActualStatusButtonRoute: \(name), downUnchanged=\(noDownToggle), before=\(before), after=\(routeInputs.count), openedBeforeUp=\(openedBeforeUp)")
        }
        let settled = routeInputs.count
        NSApplication.shared.sendEvent(try dequeueOwn(routed(.leftMouseUp)))
        NSApplication.shared.sendEvent(try dequeueOwn(routed(.leftMouseUp)))
        try require(routeInputs.count == settled &&
                    toggleButtonStates.dropFirst(togglesBefore).allSatisfy { $0 == 0 } &&
                    routeView.button.image === originalImage,
                    "Only detected hardware release may toggle once, and repeated late Up or held release never changes the icon after \(name)")
        routeView.render(text: routeText, flags: routeFlags)
        print("ACTUAL_STATUS_ROUTE class=\(type(of: routeView.button)) case=\(name) syntheticUp=\(!realMouseUp) downUnchanged=\(noDownToggle) inputs=\(routeInputs.count - before) beforeUp=\(openedBeforeUp) toggleButtonStates=\(Array(toggleButtonStates.dropFirst(togglesBefore)))")
    }
    try dismissOpenMenuCase()
    try releaseRaceCase("post-release-travel", nextPress: false)
    try releaseRaceCase("between-poll-clicks", nextPress: true)
    try routeCase("synthetic-up-hold", held: true)
    try routeCase("synthetic-up-short")
    try routeCase("real-up-short", realMouseUp: true)
    try routeCase("inside-jitter-hold", held: true, dragX: 12)
    try routeCase("control", control: true)
    try routeCase("deliberate-drag", held: true, dragX: 28)
    try routeCase("within-16-point-release", dragX: 26)
    try routeCase("leave-bounds", held: true, dragX: -20)
    try routeCase("outside-release", outside: true)
    try routeCase("disabled", held: true, disable: true)
    try routeCase("closing", held: true, closing: true)
    try routeCase("recovered")
    var menuOnlyFlags = routeFlags
    menuOnlyFlags["toggle_enabled"] = false
    routeView.render(text: routeText, flags: menuOnlyFlags)
    try routeCase("disabled-new-control", control: true)
    routeView.render(text: routeText, flags: menuOnlyFlags)
    try routeCase("disabled-new-hold", held: true, refreshDisabled: true)
    try routeCase("application-window-short", tracking: false)
    try routeCase("application-window-hold", held: true, tracking: false)
    try routeCase("forwarded-window-short", forwarded: true)
    try routeCase("forwarded-window-hold", held: true, forwarded: true)
    routeView.render(text: routeText, flags: routeFlags)
    let beforeActivation = routeInputs.count
    let beforeActivationMenu = routePopover.presentations
    routeView.button.performClick(nil)
    try require(Array(routeInputs.dropFirst(beforeActivation)) == [.toggle] &&
                routePopover.presentations == beforeActivationMenu,
                "One enabled programmatic button activation toggles once without opening the pointer menu: \(Array(routeInputs.dropFirst(beforeActivation)))")
    routeView.render(text: routeText, flags: menuOnlyFlags)
    routeView.button.performClick(nil)
    try require(routeInputs.count == beforeActivation + 1,
                "Programmatic button activation respects disabled Toggle while menu access remains available")
    routeView.render(text: routeText, flags: routeFlags)
    if routeView.popover.contentSize.height > 222 {
        nativeFailures.append("CompactTopSlack: actual menu height \(routeView.popover.contentSize.height) exceeds the requested setup-action layout")
    }
    let footer = routeView.versionLine.stringValue
    if routeView.versionLine.superview !== routeView.popover.contentViewController?.view ||
        footer != buildVersion() ||
        (footer != "Development" && footer.range(of: #"\Av[0-9]{4}\.[0-9]{2}\.[0-9]{2} \([1-9][0-9]{0,3}\)\z"#,
                                                 options: .regularExpression) == nil) {
        nativeFailures.append("FrozenVersionFooter: expected the Rust-projected version with one space before the revision, got '\(footer)'")
    }
    let beforeInfo = routeInputs.count
    routeView.infoItem.performClick(nil)
    try require(Array(routeInputs.dropFirst(beforeInfo)) == [.openInfo] && openedURLs.isEmpty,
                "Information activation emits intent before any URL side effect")
    try require(routeView.infoItem.accessibilityLabel() == routeText["info_label"] &&
                routeView.infoItem.accessibilityHelp() == routeText["info_help"] &&
                routeView.infoItem.contentTintColor == .systemBlue,
                "The native info-circle has accessible name/help and semantic blue tint")
    guard let infoCell = routeView.infoItem.cell as? NSButtonCell else {
        throw MenuContractFailure.failed("Missing native information button cell")
    }
    let infoRect = infoCell.imageRect(forBounds: routeView.infoItem.bounds)
    try require(routeView.infoItem.bounds.contains(infoRect) && infoRect.width > 0 && infoRect.height > 0,
                "The full native information symbol fits its measured top-right frame")
    print("NATIVE_INFO_FOOTER symbol=\(infoRect) footer=\(routeView.versionLine.stringValue) fitting=\(routeView.versionLine.fittingSize) frame=\(routeView.versionLine.frame)")
    var effectFlags = routeFlags
    effectFlags["open_info"] = true
    routeView.render(text: routeText, flags: effectFlags)
    try require(openedURLs == ["https://ai2sw.info"] && routeInputs.last == .infoOpened,
                "Only a logged rendering effect opens the exact website and reports actual acceptance")
    acceptURL = false
    routeView.render(text: routeText, flags: effectFlags)
    try require(openedURLs == ["https://ai2sw.info", "https://ai2sw.info"] && routeInputs.last == .infoFailed,
                "Native workspace refusal reports typed failure instead of successful opening")
    var invalidInfo = routeText
    invalidInfo["info_url"] = "https://example.invalid"
    routeView.render(text: invalidInfo, flags: effectFlags)
    try require(openedURLs.count == 2 && routeInputs.last == .infoFailed,
                "An unexpected target never becomes an unlogged or substituted external side effect")
    if requestedWidths != [NSStatusItem.squareLength] {
        nativeFailures.append("NativeSquareStatusFootprint: actual factory requested \(requestedWidths), expected native squareLength")
    }
    func pixels(_ representation: NSBitmapImageRep) throws -> Data {
        guard let source = representation.cgImage,
              let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(
                data: nil, width: source.width, height: source.height, bitsPerComponent: 8,
                bytesPerRow: source.width * 4, space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
              ), let data = context.data else {
            throw MenuContractFailure.failed("Cannot decode canonical preview pixels")
        }
        context.draw(source, in: CGRect(x: 0, y: 0, width: source.width, height: source.height))
        return Data(bytes: data, count: source.width * source.height * 4)
    }
    func requirePreview(_ state: String) throws {
        guard let image = view.preview.image else {
            throw MenuContractFailure.failed("Missing observed preview")
        }
        for (suffix, width) in [("", 96), ("@2x", 192)] {
            let data = try Data(contentsOf: assets.appendingPathComponent("preview-\(state)\(suffix).png"))
            guard let expected = NSBitmapImageRep(data: data),
                  let actual = image.representations.compactMap({ $0 as? NSBitmapImageRep })
                    .first(where: { $0.pixelsWide == width && $0.pixelsHigh == width }) else {
                throw MenuContractFailure.failed("Missing canonical preview density")
            }
            let matches = try pixels(actual) == pixels(expected)
            try require(matches,
                        "Given observed \(state), Then rendered \(width)-pixel preview matches the corresponding canonical asset")
        }
    }
    try require(view.button.menu == nil,
                "Given first open, Then no automatic context menu can race the anchored surface")
    view.button.performClick(nil)
    try require(inputs.isEmpty && !view.button.isEnabled,
                "Given no observed frame, Then opening waits for truthful complete content")
    let initialButtonSize = view.button.frame.size
    let text = [
        "status": "Mode: Can Sleep", "icon_asset": "menu-off", "preview_asset": "preview-off", "badge": "",
        "accessibility": "AI2ScreenWake protection: Pending", "show_log": "Log...", "open_menu": "Open menu",
        "quit": "Quit", "error": "", "tooltip": "Pending. Screensaver protection is unverified.",
        "cycle_preview": "Cycle TV: No Sleep, Can Sleep, Error preview",
        "version": buildVersion(), "info_label": "About AI2ScreenWake",
        "info_help": "Open the AI2ScreenWake website", "info_url": "https://ai2sw.info",
        "corner_help": "Block Sleep Corners: Install",
    ].merging(hoverFixtureCopy(protection: "Pending")) { current, _ in current }
    var flags = ["terminate": false, "quit_enabled": true,
                 "toggle_enabled": true, "corner_enabled": true,
                 "corner_installed": false, "corner_on": true]
    let observed = ObservedMenu()
    observed.onTermination = { exits += 1 }
    observed.receive(text: text, flags: flags)
    observed.attach(view)
    let initialSize = view.popover.contentSize
    try require(view.statusLine.stringValue == "Mode: Can Sleep" && !view.statusLine.isEditable,
                "Given observed Pending, Then the native status is truthful and non-actionable")
    print("SLEEP_MENU_RENDER inputs=\(inputs) fitting=\(view.showLogItem.fittingSize)/\(view.quitItem.fittingSize) value=\(String(describing: view.button.accessibilityValue())) template=\(String(describing: view.button.image?.isTemplate)) title=\(view.button.title)")
    try require(view.button.title.isEmpty && view.button.image?.isTemplate == true &&
                view.button.accessibilityValue() as? String == "Mode: Can Sleep",
                "Given observed Pending, Then explicit accessible status replaces moving punctuation")
    try require(view.button.image?.representations.count == 2,
                "Given canonical assets, Then both native density representations exist")
    try require(view.preview.image?.size == NSSize(width: 96, height: 96) &&
                view.preview.image?.representations.map { $0.pixelsWide }.sorted() == [96, 192],
                "Given observed Pending, Then the same asleep TV has crisp large native densities")
    try requirePreview("off")
    let asleep = view.preview.image
    guard let content = view.popover.contentViewController?.view,
          let cell = view.button.cell as? NSButtonCell,
          let counted = view.button as? MenuImageButton else {
        throw MenuContractFailure.failed("Missing actual native content/button cell")
    }
    let firstImageRect = cell.imageRect(forBounds: view.button.bounds)
    guard let previewCell = view.preview.cell as? NSButtonCell else {
        throw MenuContractFailure.failed("Missing actual large-TV native cell")
    }
    let previewRect = previewCell.imageRect(forBounds: view.preview.bounds)
    try require(view.preview.bounds.contains(previewRect) && previewRect.size == NSSize(width: 96, height: 96),
                "The actual preview cell fits the full 96-point image without clipping: \(previewRect)")
    if view.button.frame.width != view.button.frame.height ||
        !view.button.bounds.contains(firstImageRect) ||
        abs(firstImageRect.midX - view.button.bounds.midX) >= 0.5 ||
        abs(firstImageRect.midY - view.button.bounds.midY) >= 0.5 ||
        firstImageRect.width < min(24, NSStatusBar.system.thickness) ||
        firstImageRect.height < min(24, NSStatusBar.system.thickness) {
        nativeFailures.append("NativeSquareStatusFootprint: actual frame \(view.button.frame), image \(firstImageRect)")
    }
    try require(!routeWindow.isVisible && !routePopover.host.isVisible &&
                routePopover.host.firstResponder === routePopover.contentViewController?.view &&
                routeView.popover === routePopover &&
                routePopover.contentViewController?.view.nextKeyView === routeView.preview &&
                routeView.preview.nextKeyView === routeView.infoItem &&
                routeView.infoItem.nextKeyView === routeView.cornerItem &&
                routeView.cornerItem.nextKeyView === routeView.showLogItem &&
                routeView.showLogItem.nextKeyView === routeView.quitItem &&
                routeView.quitItem.nextKeyView === routeView.preview,
                "Neutral first focus and TV/info/setup/Log/Quit navigation use one never-visible native surface")
    for action in [routeView.preview, routeView.infoItem, routeView.cornerItem, routeView.showLogItem, routeView.quitItem] {
        try require(routePopover.host.makeFirstResponder(action) && action.focusRingType == .default,
                    "All five native controls retain actual responder eligibility and focus rings")
    }
    let beforePreview = routeInputs.count
    routeView.preview.performClick(nil)
    try require(Array(routeInputs.dropFirst(beforePreview)) == [.cyclePreview],
                "One large TV click forwards exactly one generated cycle intent")
    try require(routeView.preview.accessibilityRole() == .button,
                "The large TV retains native accessible button semantics")
    print("NATIVE_STATUS_FOCUS_TRACE requested=\(requestedWidths) frame=\(view.button.frame) image=\(firstImageRect) neutralInitialResponder=\(String(describing: routePopover.host.initialFirstResponder)) fullKeyboardAccess=\(NSApplication.shared.isFullKeyboardAccessEnabled)")
    try require(nativeFailures.isEmpty, nativeFailures.joined(separator: "\n"))
    let firstWrites = counted.imageWrites
    view.render(text: text, flags: flags)
    var legacyPending = text
    legacyPending["badge"] = "..."
    view.render(text: legacyPending, flags: flags)
    let pendingImageRect = cell.imageRect(forBounds: view.button.bounds)
    let repeatedWrites = counted.imageWrites - firstWrites
    view.render(text: text, flags: flags)
    let orderedControls: [NSView] = [view.showLogItem, view.statusLine, view.preview]
    let gaps = zip(orderedControls, orderedControls.dropFirst()).map { $1.frame.minY - $0.frame.maxY }
    let compact = content.subviews.count == 7 &&
        content.bounds.width <= view.preview.frame.width + 80 &&
        content.bounds.height == 168 &&
        content.bounds.maxY - view.preview.frame.maxY == 2 &&
        orderedControls.allSatisfy { content.bounds.contains($0.frame) } &&
        content.bounds.contains(view.quitItem.frame) &&
        view.showLogItem.frame.maxX + 6 <= view.quitItem.frame.minX &&
        view.showLogItem.frame.minY == view.quitItem.frame.minY &&
        gaps.allSatisfy { $0 >= 4 && $0 <= 12 } &&
        [view.statusLine, view.preview].allSatisfy { abs($0.frame.midX - content.bounds.midX) < 0.5 } &&
        content.bounds.contains(view.infoItem.frame) &&
        content.bounds.contains(view.versionLine.frame) &&
        view.versionLine.frame.minY == 3 &&
        view.versionLine.font?.pointSize == 8 &&
        content.bounds.contains(view.cornerItem.frame) &&
        view.cornerItem.frame.size == NSSize(width: 20, height: 20) &&
        view.infoItem.frame.size == view.cornerItem.frame.size &&
        [view.statusLine, view.showLogItem, view.quitItem, view.versionLine].allSatisfy {
            $0.fittingSize.width <= $0.frame.width && $0.fittingSize.height <= $0.frame.height
        }
    print("NATIVE_COMPACT_TRACE size=\(initialSize) subviews=\(content.subviews.count) gaps=\(gaps) image=\(firstImageRect) pendingTitleImage=\(pendingImageRect) repeatedImageWrites=\(repeatedWrites)")
    try require(compact && firstImageRect == pendingImageRect && repeatedWrites == 0 &&
                abs(firstImageRect.midX - view.button.bounds.midX) < 0.5 &&
                view.popover.contentSize == initialSize &&
                view.popover.behavior == .transient && !view.popover.animates,
                "Given actual native frames and repeated Pending observations, Then compact complete content has no error row/gap, images stay centered and cached without redundant assignments")
    print("Given observed Pending, When AppKit renders, Then compact geometry and stable cached image contracts pass")
    let recognitionWindow = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 120, height: 100),
        styleMask: .borderless, backing: .buffered, defer: false
    )
    recognitionWindow.isReleasedWhenClosed = false
    recognitionWindow.contentView?.addSubview(view.button)
    defer {
        view.button.removeFromSuperview()
        recognitionWindow.close()
    }
    let point = view.button.convert(NSPoint(x: view.button.bounds.midX, y: view.button.bounds.midY), to: nil)
    for type in [NSEvent.EventType.rightMouseDown, .rightMouseUp] {
        guard let event = NSEvent.mouseEvent(
            with: type, location: point, modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: recognitionWindow.windowNumber, context: nil,
            eventNumber: type == .rightMouseDown ? 1 : 2, clickCount: 1,
            pressure: type == .rightMouseDown ? 1 : 0
        ) else { throw MenuContractFailure.failed("Cannot construct local recognition event") }
        NSApplication.shared.sendEvent(event)
    }
    try require(view.menuAnchor == view.button.bounds && inputs == [.queryCorners],
                "Given a standalone right-click, When the real recognizer receives local window events, Then one corner query accompanies presentation without a toggle")
    try require(!recognitionWindow.isVisible,
                "Recognition proof must never present or activate a status item or test window")
    try require(view.menuAnchor == view.button.bounds,
                "The native upward-beak popover is positioned from the actual status-button bounds, not a screen origin")
    view.button.performClick(nil)
    try require(inputs == [.queryCorners, .toggle],
                "Own-process AppKit keyboard/accessibility activation must reach the generated toggle")
    try require(view.button.menu == nil &&
                view.button.accessibilityCustomActions()?.first?.handler?() == true,
                "The native menu must remain reachable through context and accessibility actions")
    print("Given native hit testing and tracking-mode timing, When short held and cancelled input resolves, Then no double-toggle occurs")
    flags["toggle_enabled"] = false
    view.render(text: text, flags: flags)
    let beforeDisabledClick = inputs.count
    view.button.performClick(nil)
    view.preview.performClick(nil)
    try require(inputs.count == beforeDisabledClick,
                "Keyboard/accessibility activation must also respect observed primary availability")
    var awake = text
    awake["status"] = "Mode: No Sleep"
    awake["icon_asset"] = "menu-on"
    awake["preview_asset"] = "preview-on"
    awake["badge"] = ""
    awake["accessibility"] = "AI2ScreenWake protection: On"
    view.render(text: awake, flags: flags)
    try requirePreview("on")
    try require(view.preview.image !== asleep && view.button.title.isEmpty &&
                view.preview.image?.isTemplate == true && view.popover.contentSize == initialSize &&
                view.button.frame.size == initialButtonSize,
                "Later observed On selects a large template without moving the reserved first-open layout")
    var error = text
    error["badge"] = ""
    error["icon_asset"] = "menu-error"
    error["preview_asset"] = "preview-error"
    error["status"] = "Off: Error"
    error["error"] = "Protection could not be confirmed."
    error["accessibility"] = "AI2ScreenWake status: Error. Observed protection: On. Protection could not be confirmed."
    error["tooltip"] = error["accessibility"]
    view.render(text: error, flags: flags)
    try requirePreview("error")
    try require(view.button.title.isEmpty && view.statusLine.stringValue == "Off: Error" &&
                view.button.accessibilityLabel() == error["accessibility"] &&
                view.button.toolTip == nil &&
                view.statusLine.toolTip == error["tooltip"] &&
                view.button.accessibilityHelp() == error["tooltip"] &&
                view.statusLine.accessibilityHelp() == error["tooltip"],
                "Observed attention retains core-owned error and power detail in tooltip/AX help without a separate error row")
    var off = text
    off["status"] = "Mode: Can Sleep"
    off["badge"] = ""
    off["accessibility"] = "AI2ScreenWake protection: Off"
    for (frame, state) in [(error, "error"), (text, "off"), (awake, "on"), (off, "off")] {
        view.render(text: frame, flags: flags)
        try require(view.button.title == frame["badge"] &&
                    view.button.frame.size == initialButtonSize &&
                    view.popover.contentSize == initialSize &&
                    cell.imageRect(forBounds: view.button.bounds) == firstImageRect,
                    "Observed ordinary, Pending and Error faces cannot resize the production-configured anchor")
        try requirePreview(state)
        try require(view.statusLine.stringValue == frame["status"] &&
                    view.statusLine.fittingSize.width <= view.statusLine.frame.width &&
                    view.statusLine.fittingSize.height <= view.statusLine.frame.height &&
                    initialSize == NSSize(width: 176, height: 168),
                    "LiteralModeLabelsFit: exact Rust copy must fit the approved native menu without resizing")
        print("MODE_LABEL_FIT text=\(view.statusLine.stringValue) fitting=\(view.statusLine.fittingSize) frame=\(view.statusLine.frame.size) menu=\(initialSize)")
    }
    try require(view.preview.image === asleep, "Returning Off must restore the matching asleep preview")
    view.showLog()
    view.quit()
    try require(inputs.suffix(2) == [.showLog, .quit],
                "Menu actions must remain generated typed inputs")
    try require(view.showLogItem.title == "Log..." &&
                view.showLogItem.keyEquivalent == "l" && view.quitItem.keyEquivalent == "q",
                "Native menu keyboard actions must be present")
    print("Given the observed menu, When native log and Quit actions run, Then typed keyboard routes stay available")
    observed.receive(text: [:], flags: ["terminate": true])
    try require(exits == 1, "Only the Rust observed terminal instruction may approve application termination")
    var replies: [Bool] = []
    let application = ScreenWakeApplication(reply: { replies.append($0) })
    observed.onTerminationRejected = { application.cancelTermination() }
    observed.onTermination = { application.finishTermination() }
    try require(application.applicationShouldTerminate(NSApplication.shared) == .terminateLater,
                "Given a native termination request, Then cleanup is deferred")
    observed.receive(text: text, flags: ["termination_failed": true])
    try require(replies == [false],
                "Given failed cleanup, Then the pending AppKit termination is explicitly denied")
    observed.receive(text: text, flags: ["termination_failed": true])
    try require(replies == [false], "A settled failure cannot reply again without a new termination request")
    try require(application.applicationShouldTerminate(NSApplication.shared) == .terminateLater,
                "Given a denied termination, When requested again, Then cleanup can retry")
    observed.receive(text: [:], flags: ["terminate": true])
    try require(replies == [false, true], "Only a later successful observed cleanup may approve the retry")
    print("Given observed Rust termination, When rendered, Then native termination is requested once")
    try runCornerControlContracts(assets: assets)
    try runStatusHoverContracts(assets: assets)
}

@MainActor
private final class HoverContractAnchor: NSWindow {
    private(set) var otherDown: NSEvent?

    override func sendEvent(_ event: NSEvent) {
        if event.type == .otherMouseDown {
            otherDown = event
        } else {
            super.sendEvent(event)
        }
    }
}

@MainActor
func runStatusHoverContracts(assets: URL) throws {
    guard let application = MenuContractApplication.shared as? MenuContractApplication else {
        throw MenuContractFailure.failed("Status hover contracts require the nonpresenting contract application")
    }
    NSApplication.shared.setActivationPolicy(.prohibited)
    guard let display = NSScreen.screens.first else {
        throw MenuContractFailure.failed("Status hover contracts require an AppKit display")
    }
    let pointer = MenuContractPointer()
    var samples = 0
    var inputs: [NativeIntent] = []
    var userInputs: [NativeIntent] { inputs.filter { $0 != .inspectCorners } }
    var linkDismissals: [Bool] = []
    var openedURLs: [URL] = []
    weak var orderedPanel: NSPanel?
    var exits = 0
    var hoverTimer: Timer?
    var runHoverTimer = true
    let view = try MenuBarController(
        assets: assets,
        makeStatusButton: { _ in
            (nil, NSStatusBarButton(frame: NSRect(x: 0, y: 0, width: 24, height: 28)))
        },
        openURL: { openedURLs.append($0); return true },
        pressedMouseButtons: { pointer.readButtons() },
        mouseLocation: { samples += 1; return pointer.location }, uptime: { pointer.uptime },
        orderStatusHover: { panel in
            orderedPanel = panel
            panel.alphaValue = 0
            panel.orderFrontRegardless()
        },
        scheduleHoverTimer: { timer in
            hoverTimer = timer
            if runHoverTimer { RunLoop.main.add(timer, forMode: .common) }
        },
        emit: {
            inputs.append($0)
            if [.openInfo, .installCorners, .showLog].contains($0) {
                linkDismissals.append(orderedPanel?.isVisible == false)
            }
        }, terminate: { exits += 1 }
    )
    let anchor = HoverContractAnchor(
        contentRect: NSRect(x: display.visibleFrame.maxX - 24, y: display.frame.maxY - 28, width: 24, height: 28),
        styleMask: .borderless, backing: .buffered, defer: false
    )
    anchor.isReleasedWhenClosed = false
    anchor.contentView?.addSubview(view.button)
    view.popover.contentViewController?.view.addSubview(InvisiblePopoverContent(frame: .zero))
    orderInvisible(anchor)
    defer {
        view.stopStatusHover()
        view.popover.close()
        view.button.removeFromSuperview()
        anchor.close()
    }
    let existing = Set(NSApplication.shared.windows.map(ObjectIdentifier.init))
    func visiblePopup() -> NSPanel? {
        NSApplication.shared.windows.compactMap { $0 as? NSPanel }.first {
            $0.isVisible && !existing.contains(ObjectIdentifier($0))
        }
    }
    func require(_ value: @autoclosure () -> Bool, _ why: String) throws {
        if !value() { throw MenuContractFailure.failed("StatusHoverPopup: \(why)") }
    }
    func sample(after elapsed: TimeInterval = 0) throws {
        guard let hoverTimer, hoverTimer.isValid else {
            throw MenuContractFailure.failed("StatusHoverPopup: no active timer to sample the fixture pointer")
        }
        pointer.uptime += elapsed
        hoverTimer.fire()
    }
    let tooltip = """
        \u{2022} No Sleep: Off
        \u{2022} Block Sleep Corners: Not installed
        \u{2022} Version: \(buildVersion())
        \u{2022} Website: https://ai2sw.info
        """
    let website = "https://ai2sw.info"
    let logName = "20261214mo125054_ai2sw.log"
    let logPath = "/private/fixture/Library/Logs/AI2ScreenWake/\(logName)"
    let logLink = "…/AI2ScreenWake/\(logName)"
    let text = [
        "status": "Mode: Can Sleep", "icon_asset": "menu-off", "preview_asset": "preview-off", "badge": "",
        "accessibility": "AI2ScreenWake protection: Off", "show_log": "Log...", "open_menu": "Open menu",
        "quit": "Quit", "error": "", "tooltip": tooltip, "cycle_preview": "Cycle TV",
        "version": buildVersion(),
        "info_label": "About AI2ScreenWake", "info_help": "Open the AI2ScreenWake website", "info_url": website,
        "corner_help": "Block Sleep Corners: Install",
        "hover_log_value": logLink, "hover_log_path": logPath,
    ].merging(hoverFixtureCopy()) { current, _ in current }
    let flags = ["terminate": false, "quit_enabled": true,
                 "toggle_enabled": true, "corner_enabled": true,
                 "corner_installed": false, "corner_on": true]
    view.render(text: text, flags: flags)
    let buttonFrame = anchor.convertToScreen(view.button.convert(view.button.bounds, to: nil))
    let center = NSPoint(x: buttonFrame.midX, y: buttonFrame.midY)
    let outside = NSPoint(x: buttonFrame.minX - 5, y: center.y)
    pointer.location = outside
    let beforeIdle = samples
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.32))
    let idleSamples = samples - beforeIdle
    try require((1...2).contains(idleSamples), "HoverIdleCadence: expected one or two outside samples in 320 ms, got \(idleSamples)")
    guard let idleTimer = hoverTimer, idleTimer.isValid else {
        throw MenuContractFailure.failed("StatusHoverPopup: outside sampling must stay available")
    }
    let idleInterval = idleTimer.timeInterval
    // Measure real idle callbacks, then drive the same timer handler without waiting for its cadence.
    runHoverTimer = false
    idleTimer.fireDate = .distantFuture
    let keyBefore = NSApplication.shared.keyWindow
    let activeBefore = NSApplication.shared.isActive
    pointer.location = center
    try sample()
    try require((hoverTimer?.timeInterval ?? .infinity) < idleInterval,
                "entering the TV must switch to responsive polling")
    try sample(after: 0.3)
    try require(visiblePopup() == nil, "a popup appeared before the hover dwell")
    try sample(after: 0.55)
    guard let panel = visiblePopup() else {
        throw MenuContractFailure.failed("StatusHoverPopup: no AppKit popup appeared after the fixture pointer dwelled over the TV")
    }
    func visibleLinks() -> [NSButton] {
        (panel.contentView?.subviews.compactMap { $0 as? NSButton } ?? [])
            .filter { !$0.isHidden }
            .sorted { $0.frame.midY > $1.frame.midY }
    }
    func link(named name: String) throws -> NSButton {
        guard let link = visibleLinks().first(where: { $0.attributedTitle.string == name }) else {
            throw MenuContractFailure.failed("StatusHoverPopup: no visible link named \(name)")
        }
        return link
    }
    let top = min(buttonFrame.minY, display.visibleFrame.maxY)
    try require(display.visibleFrame.contains(panel.frame) && panel.frame.maxX == display.visibleFrame.maxX &&
                panel.frame.maxY <= top && top - panel.frame.maxY <= 4,
                "popup \(panel.frame) must stay just below the button \(buttonFrame), inside the display")
    let shownRequests = inputs
    pointer.location = NSPoint(x: center.x, y: (buttonFrame.minY + panel.frame.maxY) / 2)
    try sample()
    let gapRetained = panel.isVisible
    pointer.location = NSPoint(x: panel.frame.midX, y: panel.frame.midY)
    try sample()
    try require(gapRetained && panel.isVisible && shownRequests == [.inspectCorners] && inputs == shownRequests,
                "crossing the gap into the popup must retain it and refresh trust once on show; " +
                "gap retained: \(gapRetained), panel retained: \(panel.isVisible), requests: \(shownRequests)/\(inputs)")
    pointer.location = center
    let captions = panel.contentView?.subviews.compactMap { $0 as? NSTextField } ?? []
    try require(captions.map(\.stringValue) == [
        "• No Sleep: Off", "• Block Sleep Corners:", "• Version: \(buildVersion())", "• Log:", "• Website:"
    ], "the popup must lay out the labeled projection rather than use the status help as content")
    try require(captions.allSatisfy { !$0.isEditable && !$0.isSelectable &&
                panel.contentView?.bounds.contains($0.frame) == true },
                "the popup captions must be read-only and fit")
    try require(visibleLinks().map { $0.attributedTitle.string } == ["Click to install", logLink, website] &&
                visibleLinks().allSatisfy { $0.accessibilityRole() == .link && $0.isEnabled &&
                panel.contentView?.bounds.contains($0.frame) == true },
                "the three usable links must fit and place the website last")
    let file = try link(named: logLink)
    try require(file.alignment == .right && file.cell?.lineBreakMode == .byTruncatingHead &&
                file.accessibilityLabel() == "Log: \(logLink)" &&
                file.accessibilityHelp() == logPath && file.toolTip == logPath,
                "the file's name must stay at the right and its full path must be discoverable")
    try require(view.button.accessibilityHelp() == tooltip && view.button.toolTip == nil &&
                view.statusLine.toolTip == tooltip, "the TV must keep the same AX help without a native tooltip")
    try require(panel.alphaValue == 0 && !panel.ignoresMouseEvents && !panel.canBecomeKey &&
                !panel.canBecomeMain && !panel.isKeyWindow && !panel.isMainWindow &&
                NSApplication.shared.keyWindow === keyBefore && NSApplication.shared.isActive == activeBefore,
                "the link panel must handle its own mouse events without activating or taking focus")
    print("Given projected status rows, When the pointer dwells and crosses the gap, Then the panel stays visible and trust refreshes once")

    var updated = text
    let updatedTooltip = tooltip.replacingOccurrences(of: "No Sleep: Off", with: "No Sleep: On")
    updated["tooltip"] = updatedTooltip
    updated["hover_protection_value"] = "On"
    view.render(text: updated, flags: flags)
    try sample()
    try require(visiblePopup() === panel && captions.first?.stringValue == "• No Sleep: On" &&
                view.button.accessibilityHelp() == updatedTooltip,
                "an open popup must follow the latest projected text")
    pointer.location = outside
    try sample()
    try require(!panel.isVisible && hoverTimer?.timeInterval == idleInterval,
                "leaving the TV must hide the popup and return to idle cadence")
    pointer.location = center
    pointer.buttons = 2
    try sample(after: 1)
    try sample(after: 1)
    try require(!panel.isVisible, "the popup must not show while a button is held")
    pointer.buttons = 0
    try sample()
    try require(!panel.isVisible, "release must start a fresh dwell")
    try sample(after: 0.85)
    try require(panel.isVisible, "the popup must return after a fresh dwell")

    guard let middleDown = NSEvent.mouseEvent(
        with: .otherMouseDown, location: anchor.convertPoint(fromScreen: center), modifierFlags: [],
        timestamp: pointer.uptime, windowNumber: anchor.windowNumber, context: nil,
        eventNumber: 4, clickCount: 1, pressure: 1
    ) else {
        throw MenuContractFailure.failed("Cannot construct the local middle-button press")
    }
    let beforeMiddle = inputs
    pointer.buttons = 4
    application.sendEvent(middleDown)
    try require(!panel.isVisible && anchor.otherDown === middleDown && inputs == beforeMiddle,
                "HoverOtherButton: a middle-button Down must dismiss before forwarding unchanged")
    pointer.buttons = 0
    try sample()
    try sample(after: 0.85)
    try require(panel.isVisible, "the popup must return after the middle button is released")
    pointer.buttons = 4
    try sample()
    try require(!panel.isVisible && userInputs.isEmpty,
                "HoverOtherButton: the TV must also dismiss on a polled other press")
    pointer.buttons = 0
    try sample()
    try sample(after: 0.85)

    guard let down = NSEvent.mouseEvent(
        with: .leftMouseDown, location: anchor.convertPoint(fromScreen: center), modifierFlags: [],
        timestamp: pointer.uptime, windowNumber: anchor.windowNumber, context: nil,
        eventNumber: 1, clickCount: 1, pressure: 1
    ) else {
        throw MenuContractFailure.failed("Cannot construct the local status press")
    }
    pointer.buttons = 1
    NSApplication.shared.sendEvent(down)
    try require(!panel.isVisible, "status Down must hide the popup before the next timer sample")
    pointer.buttons = 0
    let releaseDeadline = DispatchTime.now() + .seconds(1)
    while userInputs.isEmpty && DispatchTime.now() < releaseDeadline {
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.01))
    }
    try sample()
    try require(!panel.isVisible && userInputs == [.toggle], "release must toggle once and leave the popup hidden")
    try sample(after: 0.85)
    try require(panel.isVisible, "the popup must return after the click")
    try require(view.button.accessibilityCustomActions()?.first?.handler?() == true &&
                view.popover.isShown && view.popover.contentViewController?.view.window?.alphaValue == 0 &&
                !panel.isVisible, "opening the invisible dropdown must hide the popup")
    try sample()
    try sample(after: 1)
    try require(view.popover.isShown && !panel.isVisible, "the popup must stay hidden while the dropdown is open")
    view.popover.close()
    try sample()
    try sample(after: 0.85)
    try require(panel.isVisible && userInputs == [.toggle, .queryCorners],
                "hover must resume after dismissal without sending another user action")

    let observed = ObservedMenu()
    observed.attach(view)
    var rejected = flags
    rejected["termination_failed"] = true
    rejected["corner_enabled"] = false
    var beforeQuit = rejected
    beforeQuit["corner_enabled"] = true
    observed.observed(text: updated, flags: flags)
    observed.observed(text: updated, flags: beforeQuit)
    view.quit()
    try require(!panel.isVisible && userInputs == [.toggle, .queryCorners, .quit], "Quit must hide the panel and send one intent")
    let beforePending = samples
    try drainMainQueue(after: "a pre-Quit render and an earlier rejection")
    try require(hoverTimer?.isValid != true && samples == beforePending && !panel.isVisible,
                "HoverPendingQuit: pre-Quit renders must not schedule a timer")

    var admitted = flags
    admitted["quit_enabled"] = false
    observed.receive(text: updated, flags: admitted)
    observed.receive(text: updated, flags: rejected)
    let afterRejected = inputs.count
    try sample()
    try require(!panel.isVisible, "Rust's rejection of the current Quit must start a fresh dwell")
    try sample(after: 0.85)
    try require(panel.isVisible && inputs.count == afterRejected,
                "hover must resume after a rejected Quit without querying unavailable corner controls")
    view.render(text: updated, flags: flags)
    try sample()

    func reopen() throws {
        let before = inputs.count
        pointer.location = center
        try sample()
        try require(!panel.isVisible, "a dismissed panel must wait for a fresh dwell")
        try sample(after: 0.85)
        try require(panel.isVisible && Array(inputs.dropFirst(before)) == [.inspectCorners],
                    "each newly shown panel must refresh trust once")
    }

    func click(_ link: NSButton, sends intent: NativeIntent?, beforeRelease: () -> Void = {}) throws {
        let point = link.convert(NSPoint(x: link.bounds.midX, y: link.bounds.midY), to: nil)
        let released = intent != nil ? point : NSPoint(x: 2, y: point.y)
        pointer.location = panel.convertPoint(toScreen: point)
        try sample()
        let before = inputs.count
        let timestamp = ProcessInfo.processInfo.systemUptime
        guard let down = NSEvent.mouseEvent(
            with: .leftMouseDown, location: point, modifierFlags: [], timestamp: timestamp,
            windowNumber: panel.windowNumber, context: nil, eventNumber: 2, clickCount: 1, pressure: 1
        ), let up = NSEvent.mouseEvent(
            with: .leftMouseUp, location: released, modifierFlags: [], timestamp: timestamp + 0.01,
            windowNumber: panel.windowNumber, context: nil, eventNumber: 3, clickCount: 1, pressure: 0
        ) else {
            throw MenuContractFailure.failed("Cannot construct local hover link events")
        }
        try require(panel.contentView?.hitTest(point) === link && link.acceptsFirstMouse(for: down),
                    "the inactive panel must hit the link and accept its first click")
        pointer.buttons = 1
        let waits = application.observeEventWaits("Hover link Down") { panel.sendEvent(down) }
        try sample()
        try require(!waits.unexpectedWait && panel.isVisible && link.isHighlighted && inputs.count == before,
                    "the inactive panel must accept Down and stay visible without dispatching before Up")
        beforeRelease()
        pointer.buttons = 0
        pointer.location = panel.convertPoint(toScreen: released)
        panel.sendEvent(up)
        if let intent {
            try require(Array(inputs.dropFirst(before)) == [intent] && !panel.isVisible &&
                        linkDismissals.last == true,
                        "link \(intent) must dismiss before emitting only its typed intent")
        } else {
            try require(inputs.count == before && panel.isVisible && !link.isHighlighted,
                        "releasing beside the link must cancel the press without leaving the panel")
        }
        try require(NSApplication.shared.keyWindow === keyBefore &&
                    NSApplication.shared.isActive == activeBefore,
                    "native link input must not take focus or activate the app")
    }

    let install = try link(named: "Click to install")
    try click(install, sends: nil)
    try click(install, sends: .installCorners)
    let afterInstall = inputs.count
    _ = install.accessibilityPerformPress()
    try require(inputs.count == afterInstall, "a dismissed link must not dispatch")
    try reopen()
    try click(link(named: logLink), sends: .showLog)
    try reopen()
    try click(link(named: website), sends: .openInfo)
    try require(openedURLs.isEmpty && view.logWindow == nil,
                "hover links only send typed intents to Rust")
    var effect = flags
    effect["open_info"] = true
    view.render(text: updated, flags: effect)
    try require(openedURLs.map(\.absoluteString) == [website] && inputs.last == .infoOpened,
                "the website link must use the existing render effect and completion")

    try reopen()
    var installed = flags
    installed["corner_installed"] = true
    updated["corner_intent"] = "toggle"
    updated["hover_corner_value"] = "Installed, On"
    updated.removeValue(forKey: "hover_log_value")
    updated.removeValue(forKey: "hover_log_path")
    try click(install, sends: .installCorners) {
        view.render(text: updated, flags: installed)
    }
    try require(openedURLs.map(\.absoluteString) == [website],
                "a queued Install click asks Rust rather than opening a URL or toggling locally")
    try reopen()
    try require(visibleLinks().map { $0.attributedTitle.string } == ["Log...", website],
                "installed corners must not offer Install and an unavailable path must leave Log reachable")
    let showLogLink = try link(named: "Log...")
    try require(showLogLink.accessibilityPerformPress() && userInputs.last == .showLog &&
                linkDismissals.last == true && !panel.isVisible,
                "the fallback log link must support native accessibility Press")
    try reopen()

    view.render(text: [:], flags: ["terminate": true])
    try require(!panel.isVisible && hoverTimer?.isValid != true && exits == 1,
                "the terminal render must hide the popup and stop the timer")
    print("Given a pointer outside the TV, When the native run loop idles, Then it samples only at the slower cadence (\(idleSamples) in 320 ms)")
    print("Given a pending Quit, When pre-Quit renders arrive, Then hover stays suspended until Rust rejects the current Quit")
    print("Given a shown panel, When its links receive native input, Then each dismisses before the existing typed action")
    print("Given a shown status popup, When the pointer leaves, presses, opens the dropdown, or the renderer shuts down, Then the popup hides without changing intent routing")
}

@MainActor
func runCornerControlContracts(assets: URL) throws {
    guard MenuContractApplication.shared is MenuContractApplication else {
        throw MenuContractFailure.failed("Corner controls require the nonpresenting contract application")
    }
    NSApplication.shared.setActivationPolicy(.prohibited)
    var failures: [String] = []
    func check(_ value: @autoclosure () -> Bool, _ requirement: String) {
        if !value() { failures.append(requirement) }
    }
    var openedURLs: [URL] = []
    var inputs: [NativeIntent] = []
    let view = try MenuBarController(
        assets: assets, displaySurfaces: false,
        openURL: { openedURLs.append($0); return false },
        emit: { inputs.append($0) }, terminate: {}
    )
    let text = [
        "status": "Mode: Can Sleep", "icon_asset": "menu-off", "preview_asset": "preview-off",
        "badge": "", "accessibility": "AI2ScreenWake protection: Off", "show_log": "Log...",
        "open_menu": "Open menu", "quit": "Quit", "error": "", "tooltip": "Off",
        "cycle_preview": "Cycle TV", "version": buildVersion(), "info_label": "About AI2ScreenWake",
        "info_help": "Open the AI2ScreenWake website", "info_url": "https://ai2sw.info",
        "corner_help": "Block Sleep Corners: Install",
    ].merging(hoverFixtureCopy()) { current, _ in current }
    let flags = ["terminate": false, "quit_enabled": true,
                 "toggle_enabled": true, "corner_enabled": true,
                 "corner_installed": false, "corner_on": true]
    let windows = Set(NSApplication.shared.windows.map(ObjectIdentifier.init))
    view.render(text: text, flags: flags)
    check(inputs.isEmpty && openedURLs.isEmpty,
          "Ordinary renders must not request permission or open a URL")
    check(view.popover.contentSize == NSSize(width: 176, height: 168),
          "CompactCornerControls: the approved controls must fit 176 x 168")
    guard let menu = view.popover.contentViewController?.view else {
        throw MenuContractFailure.failed("Corner controls require the native menu")
    }
    check(view.cornerItem.frame.size == NSSize(width: 20, height: 20) &&
          view.infoItem.frame.size == view.cornerItem.frame.size &&
          view.cornerItem.frame.minX == 12 &&
          menu.bounds.maxX - view.infoItem.frame.maxX == 12 &&
          view.cornerItem.frame.maxY == view.infoItem.frame.maxY &&
          view.cornerItem.frame.maxX < view.preview.frame.minX &&
          view.infoItem.frame.minX > view.preview.frame.maxX,
          "BoldCornerSymbols: equal 20-point controls must fit symmetrically clear of the TV")
    let symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 15, weight: .bold)
    for (control, symbol) in [(view.infoItem, "info.circle"), (view.cornerItem, "viewfinder")] {
        let expected = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(symbolConfiguration)
        check(!control.isBordered && control.image != nil && expected != nil &&
              control.image?.tiffRepresentation != nil &&
              control.image?.tiffRepresentation == expected?.tiffRepresentation,
              "BoldCornerSymbols: actual configured native image must be \(symbol) at the common bold weight")
    }
    for (state, installed, on, tint) in [
        ("Install", false, true, NSColor.systemBlue),
        ("On", true, true, NSColor.systemGreen),
        ("Off", true, false, NSColor.secondaryLabelColor),
    ] {
        var packet = text
        packet["corner_help"] = "Block Sleep Corners: \(state)"
        packet["corner_intent"] = installed ? "toggle" : "install"
        var rendered = flags
        rendered["corner_installed"] = installed
        rendered["corner_on"] = on
        view.render(text: packet, flags: rendered)
        check(view.cornerItem.toolTip == packet["corner_help"] &&
              view.cornerItem.accessibilityLabel() == packet["corner_help"] &&
              view.cornerItem.accessibilityHelp() == packet["corner_help"] &&
              view.cornerItem.contentTintColor == tint,
              "CornerControlProjection: \(state) tint, tooltip and accessibility must follow Rust")
        let before = inputs.count
        view.cornerItem.performClick(nil)
        let expected: NativeIntent = installed ? .toggleCorners : .installCorners
        check(Array(inputs.dropFirst(before)) == [expected] && openedURLs.isEmpty &&
              Set(NSApplication.shared.windows.map(ObjectIdentifier.init)) == windows,
              "CornerControlRouting: \(state) must emit \(expected), with no Swift window or URL effect")
    }
    if !failures.isEmpty { throw MenuContractFailure.failed(failures.joined(separator: "\n")) }
    print("Given Block Sleep Corners in each trust and preference state, When clicked, Then the bracket control emits one typed input without opening a window or URL")
}
#endif
// end MenuBarContractTests.swift
