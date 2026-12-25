// MenuBarController.swift Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
import AppKit

enum MenuViewFailure: Error {
    case statusButtonUnavailable
    case assetsUnavailable
}

@MainActor
private final class EscapeCloseWindow: NSWindow {
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown && event.keyCode == 53 {
            performClose(nil)
        } else {
            super.sendEvent(event)
        }
    }
}

@MainActor
final class MenuContentView: NSView {
    override var acceptsFirstResponder: Bool { true }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        window?.initialFirstResponder = self
    }
}

private struct StatusPress {
    let window: Int
    let origin: NSPoint
    let timestamp: TimeInterval
}

@MainActor
private final class StatusPointerCell: NSButtonCell {
    var down: ((NSEvent) -> Void)?
    var finish: ((NSPoint, Bool) -> Void)?
    private(set) var performingClick = false

    override func performClick(_ sender: Any?) {
        performingClick = true
        defer { performingClick = false }
        super.performClick(sender)
    }

    override func trackMouse(with event: NSEvent, in cellFrame: NSRect, of controlView: NSView,
                             untilMouseUp flag: Bool) -> Bool {
        down?(event)
        return super.trackMouse(with: event, in: cellFrame, of: controlView, untilMouseUp: flag)
    }

    override func startTracking(at startPoint: NSPoint, in controlView: NSView) -> Bool { true }

    override func continueTracking(last lastPoint: NSPoint, current currentPoint: NSPoint,
                                   in controlView: NSView) -> Bool {
        return true
    }

    override func stopTracking(last lastPoint: NSPoint, current stopPoint: NSPoint,
                               in controlView: NSView, mouseIsUp flag: Bool) {
        finish?(stopPoint, flag)
    }
}

@MainActor
private final class StatusHoverLink: NSButton {
    let intent: NativeIntent
    private var pressed = false

    init(_ intent: NativeIntent) {
        self.intent = intent
        super.init(frame: .zero)
        isBordered = false
        setButtonType(.momentaryPushIn)
        setAccessibilityRole(.link)
    }

    required init?(coder: NSCoder) { nil }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        // Keep polling through a press without entering a nested tracking loop in the non-key panel.
        pressed = isEnabled && contains(event)
        highlight(pressed)
    }

    override func mouseDragged(with event: NSEvent) {
        highlight(pressed && isEnabled && contains(event))
    }

    override func mouseUp(with event: NSEvent) {
        let follow = pressed && isEnabled && contains(event)
        cancelMousePress()
        if follow { _ = sendAction(action, to: target) }
    }

    override func accessibilityPerformPress() -> Bool {
        guard isEnabled, !isHiddenOrHasHiddenAncestor, window?.isVisible == true else { return false }
        return sendAction(action, to: target)
    }

    func cancelMousePress() {
        pressed = false
        highlight(false)
    }

    private func contains(_ event: NSEvent) -> Bool {
        bounds.contains(convert(event.locationInWindow, from: nil))
    }
}

private struct StatusHoverRow: Equatable {
    let label: String
    let value: String
    var intent: NativeIntent? = nil
    var path: String? = nil
}

@MainActor
private final class StatusHoverPanel: NSPanel {
    private static let inset = NSSize(width: 8, height: 5)
    private let captions: [NSTextField]
    private let links = [StatusHoverLink(.installCorners), StatusHoverLink(.showLog), StatusHoverLink(.openInfo)]
    private let activate: (NativeIntent) -> Void
    private var rows: [StatusHoverRow] = []
    private var layoutWidth: CGFloat = 0
    private var layoutSize: NSSize = .zero

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    init(rowCount: Int, activate: @escaping (NativeIntent) -> Void) {
        self.activate = activate
        captions = (0..<rowCount).map { _ in NSTextField(wrappingLabelWithString: "") }
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel],
                   backing: .buffered, defer: true)
        isReleasedWhenClosed = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        hidesOnDeactivate = false
        animationBehavior = .none
        level = .popUpMenu
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        let background = NSVisualEffectView()
        background.material = .toolTip
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 6
        background.layer?.masksToBounds = true
        for caption in captions {
            caption.font = .toolTipsFont(ofSize: 0)
            caption.isEditable = false
            caption.isSelectable = false
            background.addSubview(caption)
        }
        for link in links {
            link.target = self
            link.action = #selector(follow(_:))
            background.addSubview(link)
        }
        contentView = background
    }

    @objc private func follow(_ link: StatusHoverLink) {
        if isVisible && !link.isHidden && link.isEnabled { activate(link.intent) }
    }

    func dismiss() {
        for link in links { link.cancelMousePress() }
        orderOut(nil)
    }

    func contains(_ point: NSPoint, below buttonFrame: NSRect) -> Bool {
        let left = min(buttonFrame.minX, frame.minX)
        let right = max(buttonFrame.maxX, frame.maxX)
        let gap = NSRect(x: left, y: frame.maxY, width: right - left,
                         height: max(0, buttonFrame.minY - frame.maxY))
        return buttonFrame.contains(point) || gap.contains(point) || frame.contains(point)
    }

    func place(rows: [StatusHoverRow], below buttonFrame: NSRect, in visibleFrame: NSRect) -> Bool {
        let inset = Self.inset
        let maxWidth = min(320, visibleFrame.width - 2 * inset.width)
        guard maxWidth > 4 else { return false }
        if self.rows != rows || layoutWidth != maxWidth {
            self.rows = rows
            layoutWidth = maxWidth
            layoutSize = layOutRows(maxWidth: maxWidth)
        }
        let width = layoutSize.width
        let height = layoutSize.height
        let top = min(buttonFrame.minY - 4, visibleFrame.maxY)
        guard top - height >= visibleFrame.minY else { return false }
        let x = min(max(buttonFrame.midX - width / 2, visibleFrame.minX), visibleFrame.maxX - width)
        let placement = NSRect(x: x, y: top - height, width: width, height: height)
        if frame != placement { setFrame(placement, display: false) }
        return true
    }

    private func layOutRows(maxWidth: CGFloat) -> NSSize {
        let inset = Self.inset
        let font = NSFont.toolTipsFont(ofSize: 0)
        for link in links {
            let present = rows.contains { $0.intent == link.intent }
            if !present { link.cancelMousePress() }
            link.isHidden = !present
            link.isEnabled = present
        }
        let measured = zip(rows, captions).map { row, caption in
            let link = links.first { $0.intent == row.intent }
            caption.stringValue = link == nil ? "• \(row.label) \(row.value)" : "• \(row.label)"
            if let link {
                let paragraph = NSMutableParagraphStyle()
                paragraph.alignment = link.intent == .showLog ? .right : .left
                paragraph.lineBreakMode = link.intent == .showLog ? .byTruncatingHead : .byTruncatingTail
                link.alignment = paragraph.alignment
                link.cell?.lineBreakMode = paragraph.lineBreakMode
                link.attributedTitle = NSAttributedString(string: row.value, attributes: [
                    .font: font, .foregroundColor: NSColor.linkColor,
                    .underlineStyle: NSUnderlineStyle.single.rawValue, .paragraphStyle: paragraph
                ])
                link.setAccessibilityLabel("\(row.label) \(row.value)")
                link.setAccessibilityHelp(row.path)
                link.toolTip = row.path
            }
            return (caption: caption, captionWidth: ceil(caption.attributedStringValue.size().width) + 4,
                    link: link, linkWidth: link.map { ceil($0.attributedTitle.size().width) + 4 } ?? 0)
        }
        let width = min(maxWidth, measured.map { $0.captionWidth + $0.linkWidth }.max() ?? 0)
        var y = inset.height
        for row in measured.reversed() {
            let captionWidth = row.link == nil ? width : min(width, row.captionWidth)
            let size = row.caption.attributedStringValue.boundingRect(
                with: NSSize(width: max(1, captionWidth - 4), height: .greatestFiniteMagnitude),
                options: [.usesLineFragmentOrigin, .usesFontLeading]
            ).integral.size
            let height = size.height + 3
            row.caption.preferredMaxLayoutWidth = captionWidth
            row.caption.frame = NSRect(x: inset.width, y: y, width: captionWidth, height: height)
            if let link = row.link {
                let linkWidth = min(row.linkWidth, width - captionWidth)
                let x = link.intent == .showLog ? width - linkWidth : captionWidth
                link.frame = NSRect(x: inset.width + x, y: y, width: linkWidth, height: height)
            }
            y += height
        }
        return NSSize(width: width + 2 * inset.width, height: y + inset.height)
    }
}

@MainActor
final class MenuBarController: NSObject, NSWindowDelegate, NSPopoverDelegate {
    private enum HoverQuit { case requested, admitted }

    private static let statusWidth = NSStatusItem.squareLength
    private static let pressPollInterval: TimeInterval = 0.015
    private static let holdDelay: TimeInterval = 0.45
    private static let idleHoverPollInterval: TimeInterval = 0.25
    private static let hoverPollInterval: TimeInterval = 0.06
    private static let hoverDelay: TimeInterval = 0.65
    // Mirrored status items require global press-origin travel, not one window's bounds.
    private static let pressTravelTolerance: CGFloat = 16

    let popover: NSPopover
    let preview = NSButton(frame: NSRect(x: 40, y: 70, width: 96, height: 96))
    let statusLine = NSTextField(labelWithString: "")
    let versionLine = NSTextField(labelWithString: "")
    let infoItem = NSButton(frame: NSRect(x: 144, y: 146, width: 20, height: 20))
    let cornerItem = NSButton(frame: NSRect(x: 12, y: 146, width: 20, height: 20))
    let showLogItem = NSButton(frame: NSRect(x: 12, y: 18, width: 94, height: 24))
    let quitItem = NSButton(frame: NSRect(x: 112, y: 18, width: 48, height: 24))
    let button: NSButton
    private let item: NSStatusItem?
    private let emit: (NativeIntent) -> Void
    private let terminate: () -> Void
    private let openURL: (URL) -> Bool
    private let displaySurfaces: Bool
    private let pressedMouseButtons: () -> Int
    private let mouseLocation: () -> NSPoint
    private let uptime: () -> TimeInterval
    private let orderStatusHover: @MainActor (NSPanel) -> Void
    private let scheduleHoverTimer: @MainActor (Timer) -> Void
    private let images: [String: NSImage]
    private var hasProjection = false
    private var toggleEnabled = false
    private var activePress: StatusPress?
    private var lastPressTimestamp: TimeInterval?
    private var lastPressWindow: Int?
    private var transientCloseDown: NSEvent?
    private var pressTimer: Timer?
    private var hoverTimer: Timer?
    private var hoverStarted: TimeInterval?
    private var hoverPanel: StatusHoverPanel?
    private var hoverRows: [StatusHoverRow] = []
    private var canInspectCorners = false
    private var cornerIntent: NativeIntent?
    private var hoverQuit: HoverQuit?
    private var eventMonitor: Any?
    private(set) var menuAnchor: NSRect?
    private(set) var logWindow: NSWindow?
    private(set) var logTextView: NSTextView?

    init(
        assets: URL?, displaySurfaces: Bool = true, popover suppliedPopover: NSPopover? = nil,
        makeStatusButton: ((CGFloat) -> (NSStatusItem?, NSButton?))? = nil,
        openURL: @escaping (URL) -> Bool = { NSWorkspace.shared.open($0) },
        pressedMouseButtons: @escaping () -> Int = { NSEvent.pressedMouseButtons },
        mouseLocation: @escaping () -> NSPoint = { NSEvent.mouseLocation },
        uptime: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
        orderStatusHover: @escaping @MainActor (NSPanel) -> Void = { $0.orderFrontRegardless() },
        scheduleHoverTimer: @escaping @MainActor (Timer) -> Void = { RunLoop.main.add($0, forMode: .common) },
        emit: @escaping (NativeIntent) -> Void, terminate: @escaping () -> Void
    ) throws {
        self.emit = emit
        self.terminate = terminate
        self.openURL = openURL
        self.displaySurfaces = displaySurfaces
        self.pressedMouseButtons = pressedMouseButtons
        self.mouseLocation = mouseLocation
        self.uptime = uptime
        self.orderStatusHover = orderStatusHover
        self.scheduleHoverTimer = scheduleHoverTimer
        self.popover = suppliedPopover ?? NSPopover()
        let factory = makeStatusButton ?? { width in
            if displaySurfaces {
                let item = NSStatusBar.system.statusItem(withLength: width)
                return (item, item.button)
            }
            let thickness = NSStatusBar.system.thickness
            let length = width == NSStatusItem.squareLength ? thickness : width
            let button = NSButton(frame: NSRect(x: 0, y: 0, width: length, height: thickness))
            button.isBordered = false
            return (nil, button)
        }
        let (item, button) = factory(Self.statusWidth)
        guard let button else {
            if let item { NSStatusBar.system.removeStatusItem(item) }
            emit(.rendererFailed)
            throw MenuViewFailure.statusButtonUnavailable
        }
        self.item = item
        self.button = button
        var images: [String: NSImage] = [:]
        for (name, logical) in [
            ("menu-off", 24), ("menu-on", 24), ("menu-error", 24),
            ("preview-off", 96), ("preview-on", 96), ("preview-error", 96),
        ] {
            let size = NSSize(width: CGFloat(logical), height: CGFloat(logical))
            let image = NSImage(size: size)
            for suffix in ["", "@2x"] {
                guard let url = assets?.appendingPathComponent(name + suffix + ".png") else {
                    emit(.rendererFailed)
                    throw MenuViewFailure.assetsUnavailable
                }
                let data: Data
                do {
                    data = try Data(contentsOf: url)
                } catch {
                    emit(.rendererFailed)
                    throw error
                }
                let pixels = suffix.isEmpty ? logical : logical * 2
                guard let representation = NSBitmapImageRep(data: data),
                      representation.pixelsWide == pixels, representation.pixelsHigh == pixels
                else {
                    emit(.rendererFailed)
                    throw MenuViewFailure.assetsUnavailable
                }
                representation.size = size
                image.addRepresentation(representation)
            }
            image.isTemplate = true
            if image.representations.count == 2 { images[name] = image }
        }
        self.images = images
        super.init()
        let content = MenuContentView(frame: NSRect(x: 0, y: 0, width: 176, height: 168))
        let controller = NSViewController()
        controller.view = content
        popover.contentViewController = controller
        popover.contentSize = content.frame.size
        popover.behavior = .transient
        popover.animates = false
        popover.delegate = self
        preview.setButtonType(.momentaryChange)
        preview.isBordered = false
        preview.setAccessibilityRole(.button)
        preview.imagePosition = .imageOnly
        preview.imageScaling = .scaleProportionallyDown
        preview.target = self
        preview.action = #selector(cyclePreview)
        statusLine.frame = NSRect(x: 12, y: 46, width: 152, height: 20)
        statusLine.alignment = .center
        statusLine.font = .systemFont(ofSize: 13, weight: .semibold)
        versionLine.frame = NSRect(x: 12, y: 3, width: 152, height: 11)
        versionLine.font = .monospacedDigitSystemFont(ofSize: 8, weight: .regular)
        versionLine.textColor = .secondaryLabelColor
        for (control, symbol) in [(infoItem, "info.circle"), (cornerItem, "viewfinder")] {
            control.isBordered = false
            control.imagePosition = .imageOnly
            control.imageScaling = .scaleProportionallyDown
            guard let image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
                .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 15, weight: .bold)) else {
                emit(.rendererFailed)
                throw MenuViewFailure.assetsUnavailable
            }
            control.image = image
        }
        infoItem.contentTintColor = .systemBlue
        infoItem.target = self
        infoItem.action = #selector(showInfo)
        cornerItem.target = self
        cornerItem.action = #selector(activateCorners)
        for child in [preview, statusLine, showLogItem, quitItem, versionLine, infoItem, cornerItem] {
            content.addSubview(child)
        }
        showLogItem.bezelStyle = .rounded
        quitItem.bezelStyle = .rounded
        showLogItem.keyEquivalent = "l"
        quitItem.keyEquivalent = "q"
        showLogItem.nextKeyView = quitItem
        quitItem.nextKeyView = preview
        preview.nextKeyView = infoItem
        infoItem.nextKeyView = cornerItem
        cornerItem.nextKeyView = showLogItem
        content.nextKeyView = preview
        showLogItem.target = self
        showLogItem.action = #selector(showLog)
        quitItem.target = self
        quitItem.action = #selector(quit)
        let pointer = StatusPointerCell(textCell: "")
        pointer.setButtonType(.momentaryChange)
        pointer.isBordered = false
        pointer.down = { [weak self] event in
            _ = self?.routePointer(event, fromButton: true)
        }
        pointer.finish = { [weak self] _, released in
            guard let self else { return }
            if released {
                self.button.highlight(self.activePress != nil)
            } else {
                self.cancelPress()
            }
        }
        button.cell = pointer
        button.imagePosition = .imageOnly
        button.imageScaling = .scaleProportionallyDown
        button.target = self
        button.action = #selector(statusPressed)
        button.sendAction(on: [])
        button.toolTip = nil
        button.isEnabled = false
        // Forwarded status-window events need not be NSApplication.currentEvent.
        eventMonitor = NSEvent.addLocalMonitorForEvents(
            matching: [.leftMouseDown, .leftMouseUp, .leftMouseDragged, .rightMouseDown, .rightMouseUp, .otherMouseDown]
        ) { [weak self] event in
            let forward = MainActor.assumeIsolated {
                guard let self else { return true }
                return self.routePointer(event) != nil
            }
            return forward ? event : nil
        }
        if images.count != 6 {
            emit(.rendererFailed)
        }
    }

    deinit {
        if let eventMonitor { NSEvent.removeMonitor(eventMonitor) }
        pressTimer?.invalidate()
        hoverTimer?.invalidate()
    }

    private func setHoverCadence(_ interval: TimeInterval) {
        guard displaySurfaces, hoverQuit == nil, hoverTimer?.timeInterval != interval else { return }
        hoverTimer?.invalidate()
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.pollStatusHover() }
        }
        timer.tolerance = interval / 10
        hoverTimer = timer
        scheduleHoverTimer(timer)
    }

    func suspendStatusHoverForQuit() {
        if hoverQuit == nil { hoverQuit = .requested }
        stopStatusHover()
    }

    func stopStatusHover() {
        hoverTimer?.invalidate()
        hoverTimer = nil
        hideStatusHover()
    }

    private func hideStatusHover() {
        hoverStarted = nil
        if let hoverPanel, hoverPanel.isVisible { hoverPanel.dismiss() }
        if hoverTimer != nil { setHoverCadence(Self.idleHoverPollInterval) }
    }

    private func pollStatusHover() {
        guard activePress == nil, !popover.isShown, let window = button.window,
              window.isVisible, !button.isHiddenOrHasHiddenAncestor else {
            hideStatusHover()
            return
        }
        let point = mouseLocation()
        let frame = window.convertToScreen(button.convert(button.bounds, to: nil))
        if let panel = hoverPanel, panel.isVisible {
            let otherPressOnTV = frame.contains(point) && (pressedMouseButtons() & ~0b11) != 0
            guard panel.contains(point, below: frame), !otherPressOnTV else {
                hideStatusHover()
                return
            }
        } else {
            guard frame.contains(point), pressedMouseButtons() == 0 else {
                hideStatusHover()
                return
            }
            let now = uptime()
            let started = hoverStarted ?? now
            hoverStarted = started
            setHoverCadence(Self.hoverPollInterval)
            guard now - started >= Self.hoverDelay else { return }
        }
        let anchor = NSPoint(x: frame.midX, y: frame.midY)
        guard let screen = NSScreen.screens.first(where: { $0.frame.contains(anchor) }) else {
            hideStatusHover()
            return
        }
        let panel = hoverPanel ?? StatusHoverPanel(rowCount: hoverRows.count) { [weak self] intent in
            guard let self else { return }
            self.hideStatusHover()
            self.emit(intent)
        }
        hoverPanel = panel
        if panel.place(rows: hoverRows, below: frame, in: screen.visibleFrame) {
            if !panel.isVisible {
                orderStatusHover(panel)
                if panel.isVisible && canInspectCorners { emit(.inspectCorners) }
            }
        } else {
            hideStatusHover()
        }
    }

    private func openMenu() {
        guard hasProjection else { return }
        hideStatusHover()
        emit(.queryCorners)
        menuAnchor = button.bounds
        transientCloseDown = nil
        if displaySurfaces {
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        }
    }

    func popoverShouldClose(_ popover: NSPopover) -> Bool {
        // AppKit can close a transient popover during dequeue, before the monitor or cell sees Down.
        let event = NSApplication.shared.currentEvent
        transientCloseDown = event?.type == .leftMouseDown ? event : nil
        return true
    }

    private func cancelPress() {
        pressTimer?.invalidate()
        pressTimer = nil
        activePress = nil
        button.highlight(false)
    }

    private func pollPress() {
        guard let press = activePress else { return }
        guard button.window?.windowNumber == press.window else {
            cancelPress()
            return
        }
        if pressedMouseButtons() & 1 == 0 {
            finishPress()
            return
        }
        let point = mouseLocation()
        if pressedMouseButtons() & 1 == 0 {
            finishPress()
            return
        }
        // Charge only travel observed while held, never movement after release.
        guard hypot(point.x - press.origin.x, point.y - press.origin.y) <= Self.pressTravelTolerance else {
            cancelPress()
            return
        }
        if uptime() - press.timestamp >= Self.holdDelay {
            cancelPress()
            openMenu()
        }
    }

    private func finishPress() {
        guard let press = activePress else { return }
        cancelPress()
        if button.window?.windowNumber == press.window, toggleEnabled {
            emit(.toggle)
        }
    }

    private func routePointer(_ event: NSEvent, fromButton: Bool = false) -> NSEvent? {
        let sameWindow = event.window != nil && event.window === button.window
        let location: NSPoint
        if fromButton, !sameWindow, let window = button.window {
            let screen = event.window?.convertPoint(toScreen: event.locationInWindow) ?? event.locationInWindow
            location = window.convertPoint(fromScreen: screen)
        } else {
            location = event.locationInWindow
        }
        let point = button.convert(location, from: nil)
        let inside = (sameWindow || fromButton) && button.bounds.contains(point)
        if event.type == .leftMouseUp, let timestamp = lastPressTimestamp,
           event.timestamp >= timestamp, event.windowNumber == lastPressWindow {
            return nil
        }
        guard activePress != nil || inside else { return event }
        switch event.type {
        case .leftMouseDown:
            guard inside, hasProjection else { return nil }
            let window = button.window?.windowNumber ?? event.windowNumber
            if lastPressTimestamp == event.timestamp, lastPressWindow == window { return nil }
            hideStatusHover()
            let controlClick = event.modifierFlags.contains(.control)
            let closedForDown = transientCloseDown?.timestamp == event.timestamp &&
                transientCloseDown?.windowNumber == event.windowNumber
            transientCloseDown = nil
            let dismissOnly = !controlClick && (popover.isShown || closedForDown)
            if !dismissOnly, let press = activePress, event.timestamp > press.timestamp {
                finishPress()
            }
            cancelPress()
            lastPressTimestamp = event.timestamp
            lastPressWindow = window
            if dismissOnly {
                if popover.isShown { popover.close() }
                return nil
            }
            activePress = StatusPress(
                window: window, origin: mouseLocation(), timestamp: event.timestamp
            )
            button.highlight(true)
            if controlClick {
                cancelPress()
                openMenu()
            } else {
                let timer = Timer(timeInterval: Self.pressPollInterval, repeats: true) { [weak self] _ in
                    MainActor.assumeIsolated {
                        self?.pollPress()
                    }
                }
                pressTimer = timer
                RunLoop.main.add(timer, forMode: .common)
                RunLoop.main.add(timer, forMode: .eventTracking)
            }
            return nil
        case .leftMouseDragged:
            return nil
        case .leftMouseUp:
            return nil
        case .rightMouseDown:
            hideStatusHover()
            cancelPress()
            return nil
        case .rightMouseUp:
            if inside { openMenu() }
            return nil
        case .otherMouseDown:
            if inside { hideStatusHover() }
            return event
        default:
            return event
        }
    }

    @objc private func cyclePreview() {
        if hasProjection && toggleEnabled { emit(.cyclePreview) }
    }

    @objc private func showInfo() { emit(.openInfo) }
    @objc private func activateCorners() {
        if let cornerIntent { emit(cornerIntent) }
    }

    @objc func showLog() {
        popover.performClose(nil)
        emit(.showLog)
    }
    @objc func quit() {
        suspendStatusHoverForQuit()
        popover.performClose(nil)
        emit(.quit)
    }
    @objc private func statusPressed() {
        guard activePress == nil else { return }
        guard (button.cell as? StatusPointerCell)?.performingClick == true else { return }
        hideStatusHover()
        if hasProjection && toggleEnabled { emit(.toggle) }
    }

    func render(text: [String: String], flags: [String: Bool]) {
        if flags["terminate"] == true {
            suspendStatusHoverForQuit()
            cancelPress()
            hasProjection = false
            cornerIntent = nil
            hideLog()
            terminate()
            return
        }
        if let logVisible = flags["log_visible"] {
            if logVisible {
                guard let title = text["log_title"], let body = text["log_text"] ?? text["log_error"] else {
                    emit(.rendererFailed)
                    return
                }
                presentLog(title: title, body: body, notice: text["log_text"] == nil ? nil : text["log_error"])
            } else {
                hideLog()
            }
            return
        }
        guard let status = text["status"], let asset = text["icon_asset"], let previewAsset = text["preview_asset"],
              let badge = text["badge"], let accessible = text["accessibility"],
              let showLog = text["show_log"], let quit = text["quit"], let openMenu = text["open_menu"],
              let cycle = text["cycle_preview"],
              let version = text["version"], let infoLabel = text["info_label"],
              let infoHelp = text["info_help"],
              text["error"] != nil, let tooltip = text["tooltip"],
              let quitEnabled = flags["quit_enabled"], let toggleEnabled = flags["toggle_enabled"]
        else {
            emit(.rendererFailed)
            return
        }
        guard let image = images[asset], let largeImage = images[previewAsset] else {
            emit(.rendererFailed)
            return
        }
        statusLine.stringValue = status
        statusLine.toolTip = tooltip
        statusLine.setAccessibilityHelp(tooltip)
        versionLine.stringValue = version
        infoItem.setAccessibilityLabel(infoLabel)
        infoItem.setAccessibilityHelp(infoHelp)
        infoItem.toolTip = infoHelp
        guard let cornerHelp = text["corner_help"],
              let protectionLabel = text["hover_protection_label"], let protection = text["hover_protection_value"],
              let cornerLabel = text["hover_corner_label"], let corners = text["hover_corner_value"],
              let versionLabel = text["hover_version_label"], let logLabel = text["hover_log_label"],
              let siteLabel = text["hover_site_label"],
              let installed = flags["corner_installed"], let enabled = flags["corner_on"] else {
            emit(.rendererFailed)
            return
        }
        guard let site = text["info_url"] else {
            emit(flags["open_info"] == true ? .infoFailed : .rendererFailed)
            return
        }
        let renderedCornerIntent: NativeIntent
        switch text["corner_intent"] {
        case "install": renderedCornerIntent = .installCorners
        case "toggle": renderedCornerIntent = .toggleCorners
        default:
            emit(.rendererFailed)
            return
        }
        canInspectCorners = flags["corner_enabled"] == true
        cornerIntent = canInspectCorners ? renderedCornerIntent : nil
        hoverRows = [
            StatusHoverRow(label: protectionLabel, value: protection),
            StatusHoverRow(label: cornerLabel, value: corners,
                           intent: cornerIntent == .installCorners ? .installCorners : nil),
            StatusHoverRow(label: versionLabel, value: version),
            StatusHoverRow(label: logLabel, value: text["hover_log_value"] ?? showLog,
                           intent: .showLog, path: text["hover_log_path"]),
            StatusHoverRow(label: siteLabel, value: site, intent: .openInfo)
        ]
        cornerItem.setAccessibilityLabel(cornerHelp)
        cornerItem.setAccessibilityHelp(cornerHelp)
        cornerItem.toolTip = cornerHelp
        cornerItem.contentTintColor = installed ? (enabled ? .systemGreen : .secondaryLabelColor) : .systemBlue
        cornerItem.isEnabled = canInspectCorners
        showLogItem.title = showLog
        showLogItem.isEnabled = true
        quitItem.title = quit
        quitItem.isEnabled = quitEnabled
        let quitWidth = max(44, ceil(quitItem.fittingSize.width))
        let contentWidth = max(176, ceil((30 + showLogItem.fittingSize.width + quitWidth) / 2) * 2)
        let showWidth = contentWidth - 30 - quitWidth
        guard let content = popover.contentViewController?.view else {
            emit(.rendererFailed)
            return
        }
        content.frame.size = NSSize(width: contentWidth, height: 168)
        popover.contentSize = content.frame.size
        preview.frame.origin.x = (contentWidth - 96) / 2
        statusLine.frame.size.width = contentWidth - 24
        showLogItem.frame.size.width = showWidth
        quitItem.frame = NSRect(x: 12 + showWidth + 6, y: 18, width: quitWidth, height: 24)
        infoItem.frame.origin.x = contentWidth - 32
        versionLine.frame.size.width = contentWidth - 24
        if self.toggleEnabled && !toggleEnabled {
            cancelPress()
        }
        self.toggleEnabled = toggleEnabled
        preview.isEnabled = toggleEnabled
        hasProjection = true
        button.isEnabled = true
        if button.image !== image { button.image = image }
        if preview.image !== largeImage { preview.image = largeImage }
        preview.setAccessibilityLabel(cycle)
        preview.setAccessibilityHelp(tooltip)
        preview.setAccessibilityValue(status)
        button.title = badge
        button.setAccessibilityHelp(tooltip)
        button.setAccessibilityLabel(accessible)
        button.setAccessibilityValue(status)
        if !quitEnabled {
            hoverQuit = .admitted
            stopStatusHover()
        } else {
            // Rust can repeat the previous failure until it admits the next Quit.
            if hoverQuit == .admitted && flags["termination_failed"] == true { hoverQuit = nil }
            if hoverTimer == nil { setHoverCadence(Self.idleHoverPollInterval) }
        }
        button.setAccessibilityCustomActions([
            NSAccessibilityCustomAction(name: openMenu, handler: { [weak self] in
                guard let self else { return false }
                self.openMenu()
                return true
            })
        ])
        if flags["open_info"] == true {
            guard site == "https://ai2sw.info", let url = URL(string: site) else {
                emit(.infoFailed)
                return
            }
            emit(openURL(url) ? .infoOpened : .infoFailed)
        }
    }

    private func hideLog() {
        logWindow?.orderOut(nil)
        logTextView?.string = ""
    }

    private func presentLog(title: String, body: String, notice: String?) {
        if logWindow == nil {
            let window = EscapeCloseWindow(
                contentRect: NSRect(x: 0, y: 0, width: 640, height: 420),
                styleMask: [.titled, .closable, .resizable], backing: .buffered, defer: false
            )
            window.delegate = self
            window.isReleasedWhenClosed = false
            window.minSize = NSSize(width: 320, height: 180)
            let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 640, height: 420))
            scroll.autoresizingMask = [.width, .height]
            scroll.hasVerticalScroller = true
            let view = NSTextView(frame: scroll.bounds)
            view.isEditable = false
            view.isSelectable = true
            view.isRichText = false
            view.isVerticallyResizable = true
            view.autoresizingMask = [.width]
            view.textContainer?.widthTracksTextView = true
            view.layoutManager?.allowsNonContiguousLayout = true
            view.font = .monospacedSystemFont(ofSize: 12, weight: .regular)
            view.setAccessibilityLabel("Action log")
            scroll.documentView = view
            window.contentView = scroll
            logWindow = window
            logTextView = view
        }
        logWindow?.title = title
        logWindow?.subtitle = notice ?? ""
        logTextView?.string = body
        let end = NSRange(location: (body as NSString).length, length: 0)
        logTextView?.setSelectedRange(end)
        logTextView?.scrollRangeToVisible(end)
        if displaySurfaces {
            if #available(macOS 14.0, *) {
                NSApplication.shared.activate()
            } else {
                NSApplication.shared.activate(ignoringOtherApps: true)
            }
            logWindow?.makeKeyAndOrderFront(nil)
        }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if sender === logWindow {
            emit(.closeLog)
        }
        return false
    }
}
// end MenuBarController.swift
