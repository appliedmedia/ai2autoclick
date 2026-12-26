// MenuBarController.swift Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
import AppKit
import QuartzCore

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

@MainActor
final class ClickableImageView: NSImageView {
    var onClick: ((NSEvent?, Bool) -> Void)?
    private var pressed = false

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setAccessibilityRole(.button)
    }

    required init?(coder: NSCoder) { nil }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func isAccessibilityElement() -> Bool { true }

    override func accessibilityRole() -> NSAccessibility.Role? { .button }

    override func mouseDown(with event: NSEvent) {
        if MenuBarController.isSyntheticClick(event) { return }
        pressed = bounds.contains(convert(event.locationInWindow, from: nil))
    }

    override func mouseUp(with event: NSEvent) {
        if MenuBarController.isSyntheticClick(event) { return }
        let follow = pressed && bounds.contains(convert(event.locationInWindow, from: nil))
        pressed = false
        if follow {
            onClick?(event, false)
        }
    }

    override func accessibilityPerformPress() -> Bool {
        onClick?(nil, true)
        return true
    }
}

@MainActor
final class ClickableStatusLabel: NSTextField {
    var onClick: ((NSEvent?, Bool) -> Void)?
    private var pressed = false

    static func make() -> ClickableStatusLabel {
        let label = ClickableStatusLabel(frame: .zero)
        label.isEditable = false
        label.isSelectable = false
        label.isBezeled = false
        label.drawsBackground = false
        label.setAccessibilityRole(.button)
        return label
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func isAccessibilityElement() -> Bool { true }

    override func accessibilityRole() -> NSAccessibility.Role? { .button }

    override func mouseDown(with event: NSEvent) {
        if MenuBarController.isSyntheticClick(event) { return }
        pressed = bounds.contains(convert(event.locationInWindow, from: nil))
    }

    override func mouseUp(with event: NSEvent) {
        if MenuBarController.isSyntheticClick(event) { return }
        let follow = pressed && bounds.contains(convert(event.locationInWindow, from: nil))
        pressed = false
        if follow {
            onClick?(event, false)
        }
    }

    override func accessibilityPerformPress() -> Bool {
        onClick?(nil, true)
        return true
    }
}

enum HoverLinkAction: Equatable {
    case installAccessibility
    case showLog
    case openInfo

    var intent: NativeIntent {
        switch self {
        case .installAccessibility: return .installAccessibility
        case .showLog: return .showLog
        case .openInfo: return .openInfo
        }
    }
}

@MainActor
private final class StatusHoverLink: NSButton {
    let linkAction: HoverLinkAction
    private var pressed = false

    init(_ linkAction: HoverLinkAction) {
        self.linkAction = linkAction
        super.init(frame: .zero)
        isBordered = false
        setButtonType(.momentaryPushIn)
        setAccessibilityRole(.link)
    }

    required init?(coder: NSCoder) { nil }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        if MenuBarController.isSyntheticClick(event) { return }
        pressed = isEnabled && contains(event)
        highlight(pressed)
    }

    override func mouseDragged(with event: NSEvent) {
        if MenuBarController.isSyntheticClick(event) { return }
        highlight(pressed && isEnabled && contains(event))
    }

    override func mouseUp(with event: NSEvent) {
        if MenuBarController.isSyntheticClick(event) { return }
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

struct StatusHoverRow: Equatable {
    let label: String
    let value: String
    var linkAction: HoverLinkAction? = nil
    var path: String? = nil
}

@MainActor
final class StatusHoverPanel: NSPanel {
    private static let inset = NSSize(width: 8, height: 5)
    private let captions: [NSTextField]
    private let links = [
        StatusHoverLink(.installAccessibility),
        StatusHoverLink(.showLog),
        StatusHoverLink(.openInfo),
    ]
    private let activate: (NativeIntent) -> Void
    private(set) var rows: [StatusHoverRow] = []
    private var layoutWidth: CGFloat = 0
    private var layoutSize: NSSize = .zero

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    init(rowCount: Int, activate: @escaping (NativeIntent) -> Void) {
        self.activate = activate
        captions = (0..<rowCount).map { _ in NSTextField(wrappingLabelWithString: "") }
        super.init(
            contentRect: .zero,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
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
        if isVisible && !link.isHidden && link.isEnabled {
            activate(link.linkAction.intent)
        }
    }

    func triggerLinkForTesting(_ action: HoverLinkAction) -> Bool {
        guard let link = links.first(where: { $0.linkAction == action }),
              !link.isHidden, link.isEnabled else { return false }
        activate(link.linkAction.intent)
        return true
    }

    func dismiss() {
        for link in links { link.cancelMousePress() }
        orderOut(nil)
    }

    func contains(_ point: NSPoint, below buttonFrame: NSRect) -> Bool {
        let left = min(buttonFrame.minX, frame.minX)
        let right = max(buttonFrame.maxX, frame.maxX)
        let gap = NSRect(
            x: left,
            y: frame.maxY,
            width: right - left,
            height: max(0, buttonFrame.minY - frame.maxY)
        )
        return buttonFrame.contains(point) || gap.contains(point) || frame.contains(point)
    }

    func place(rows: [StatusHoverRow], below buttonFrame: NSRect, in visibleFrame: NSRect) -> Bool {
        let inset = Self.inset
        let maxWidth = min(340, visibleFrame.width - 2 * inset.width)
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
            let present = rows.contains { $0.linkAction == link.linkAction }
            if !present { link.cancelMousePress() }
            link.isHidden = !present
            link.isEnabled = present
        }
        let measured = zip(rows, captions).map { row, caption in
            let link = links.first { $0.linkAction == row.linkAction }
            caption.stringValue = link == nil ? "• \(row.label) \(row.value)" : "• \(row.label)"
            if let link {
                let paragraph = NSMutableParagraphStyle()
                paragraph.alignment = link.linkAction == .showLog ? .right : .left
                paragraph.lineBreakMode = link.linkAction == .showLog ? .byTruncatingHead : .byTruncatingTail
                link.alignment = paragraph.alignment
                link.cell?.lineBreakMode = paragraph.lineBreakMode
                link.attributedTitle = NSAttributedString(string: row.value, attributes: [
                    .font: font,
                    .foregroundColor: NSColor.linkColor,
                    .underlineStyle: NSUnderlineStyle.single.rawValue,
                    .paragraphStyle: paragraph,
                ])
                link.setAccessibilityLabel("\(row.label) \(row.value)")
                link.setAccessibilityHelp(row.path)
                link.toolTip = row.path
            }
            return (
                caption: caption,
                captionWidth: ceil(caption.attributedStringValue.size().width) + 4,
                link: link,
                linkWidth: link.map { ceil($0.attributedTitle.size().width) + 4 } ?? 0
            )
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
                let x = link.linkAction == .showLog ? width - linkWidth : captionWidth
                link.frame = NSRect(x: inset.width + x, y: y, width: linkWidth, height: height)
            }
            y += height
        }
        return NSSize(width: width + 2 * inset.width, height: y + inset.height)
    }
}

@MainActor
final class MenuBarController: NSObject, NSWindowDelegate, NSPopoverDelegate, NSTextFieldDelegate {
    private static let statusWidth = NSStatusItem.squareLength
    private static let idleHoverPollInterval: TimeInterval = 0.25
    private static let hoverPollInterval: TimeInterval = 0.06
    private static let hoverDelay: TimeInterval = 0.65
    private static let popoverWidth: CGFloat = 264
    private static let popoverHeight: CGFloat = 276
    static let syntheticClickTag: Int64 = syntheticClickUserData()
    // macOS automatically sets NSEvent.ModifierFlags.function on F1-F19 and navigation/arrow keys.
    private static let implicitFunctionKeyCodes: Set<UInt16> = [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, // F1-F12
        105, 107, 113, 106, 64, 79, 80, 90,                     // F13-F20
        115, 116, 117, 119, 121,                                // Home, PageUp, FwdDel, End, PageDown
        123, 124, 125, 126,                                     // Arrow keys
    ]

    static func isSyntheticClick(_ event: NSEvent?) -> Bool {
        guard let cgEvent = event?.cgEvent else { return false }
        return cgEvent.getIntegerValueField(.eventSourceUserData) == syntheticClickTag
    }

    static func primaryDisplayHeight() -> CGFloat? {
        NSScreen.screens.first(where: { $0.frame.origin == .zero })?.frame.height
            ?? NSScreen.screens.first?.frame.height
    }

    static func cgScreenRect(for appKitRect: NSRect, primaryScreenHeight: CGFloat) -> NativeScreenRect? {
        guard primaryScreenHeight.isFinite,
              appKitRect.origin.x.isFinite,
              appKitRect.origin.y.isFinite,
              appKitRect.size.width.isFinite,
              appKitRect.size.height.isFinite,
              appKitRect.size.width > 0,
              appKitRect.size.height > 0 else {
            return nil
        }
        return NativeScreenRect(
            x: Double(appKitRect.origin.x),
            y: Double(primaryScreenHeight - (appKitRect.origin.y + appKitRect.size.height)),
            width: Double(appKitRect.size.width),
            height: Double(appKitRect.size.height)
        )
    }

    static func appKitScreenPoint(fromCGPoint cgPoint: NSPoint, primaryScreenHeight: CGFloat) -> NSPoint {
        NSPoint(x: cgPoint.x, y: primaryScreenHeight - cgPoint.y)
    }

    let popover: NSPopover
    let preview = ClickableImageView(frame: NSRect(x: 84, y: 152, width: 96, height: 96))
    let statusLine = ClickableStatusLabel.make()
    let rateLabel = NSTextField(labelWithString: "Clicks per sec:")
    let rateField = NSTextField(frame: NSRect(x: 132, y: 98, width: 78, height: 22))
    let rateStepper = NSStepper(frame: NSRect(x: 214, y: 97, width: 19, height: 24))
    let hotkeyButton = NSButton(frame: NSRect(x: 14, y: 60, width: 236, height: 28))
    let accessibilityButton = NSButton(frame: NSRect(x: 12, y: 244, width: 96, height: 22))
    let infoItem = NSButton(frame: NSRect(x: 232, y: 245, width: 20, height: 20))
    let showLogItem = NSButton(frame: NSRect(x: 14, y: 24, width: 154, height: 24))
    let quitItem = NSButton(frame: NSRect(x: 176, y: 24, width: 74, height: 24))
    let versionLine = NSTextField(labelWithString: "")
    let button: NSButton

    private let item: NSStatusItem?
    private let emit: (NativeIntent) -> Void
    private let terminate: () -> Void
    private let openURL: (URL) -> Bool
    private let displaySurfaces: Bool
    private let pressedMouseButtons: () -> Int
    private let mouseLocation: () -> NSPoint
    private let uptime: () -> TimeInterval
    private let currentEvent: @MainActor () -> NSEvent?
    private let primaryScreenHeightProvider: @MainActor () -> CGFloat?
    private let popupScreenRectOverride: (@MainActor () -> NSRect?)?
    private let statusItemScreenRectOverride: (@MainActor () -> NSRect?)?
    private let orderStatusHover: @MainActor (NSPanel) -> Void
    private let scheduleHoverTimer: @MainActor (Timer) -> Void
    private let images: [String: NSImage]

    private var hasProjection = false
    private var renderedText: [String: String] = [:]
    private var renderedFlags: [String: Bool] = [:]
    private var isCapturingHotkey = false
    private var rateCommittedByReturn = false
    private var hoverTimer: Timer?
    private var hoverStarted: TimeInterval?
    private var hoverQuit = false
    private var captureMonitor: Any?
    private var popoverWindowObservers: [NSObjectProtocol] = []
    private var statusWindowObservers: [NSObjectProtocol] = []
    private var screenParametersObserver: NSObjectProtocol?
    private weak var observedStatusWindow: NSWindow?
    private var lastReportedPopup: NativeScreenRect?
    private var lastReportedStatusItem: NativeScreenRect?
    private var lastSparkleSeq: UInt64 = 0
    private(set) var sparkleBurstCount: Int = 0
    private(set) var lastSparkleLocalPoint: NSPoint?
    private(set) var hoverPanel: StatusHoverPanel?
    private(set) var hoverRows: [StatusHoverRow] = []
    private(set) var menuAnchor: NSRect?
    private(set) var logWindow: NSWindow?
    private(set) var logTextView: NSTextView?

    init(
        assets: URL?,
        displaySurfaces: Bool = true,
        popover suppliedPopover: NSPopover? = nil,
        makeStatusButton: ((CGFloat) -> (NSStatusItem?, NSButton?))? = nil,
        openURL: @escaping (URL) -> Bool = { NSWorkspace.shared.open($0) },
        pressedMouseButtons: @escaping () -> Int = { NSEvent.pressedMouseButtons },
        mouseLocation: @escaping () -> NSPoint = { NSEvent.mouseLocation },
        uptime: @escaping () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
        currentEvent: @escaping @MainActor () -> NSEvent? = { NSApp?.currentEvent },
        primaryScreenHeight: @escaping @MainActor () -> CGFloat? = { MenuBarController.primaryDisplayHeight() },
        popupScreenRect: (@MainActor () -> NSRect?)? = nil,
        statusItemScreenRect: (@MainActor () -> NSRect?)? = nil,
        orderStatusHover: @escaping @MainActor (NSPanel) -> Void = { $0.orderFrontRegardless() },
        scheduleHoverTimer: @escaping @MainActor (Timer) -> Void = { RunLoop.main.add($0, forMode: .common) },
        emit: @escaping (NativeIntent) -> Void,
        terminate: @escaping () -> Void
    ) throws {
        self.emit = emit
        self.terminate = terminate
        self.openURL = openURL
        self.displaySurfaces = displaySurfaces
        self.pressedMouseButtons = pressedMouseButtons
        self.mouseLocation = mouseLocation
        self.uptime = uptime
        self.currentEvent = currentEvent
        self.primaryScreenHeightProvider = primaryScreenHeight
        self.popupScreenRectOverride = popupScreenRect
        self.statusItemScreenRectOverride = statusItemScreenRect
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
                      representation.pixelsWide == pixels,
                      representation.pixelsHigh == pixels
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

        let content = MenuContentView(frame: NSRect(x: 0, y: 0, width: Self.popoverWidth, height: Self.popoverHeight))
        let controller = NSViewController()
        controller.view = content
        popover.contentViewController = controller
        popover.contentSize = content.frame.size
        popover.behavior = .transient
        popover.animates = false
        popover.delegate = self

        preview.imageScaling = .scaleProportionallyDown
        preview.setAccessibilityRole(.button)
        preview.onClick = { [weak self] event, fromAccessibility in
            self?.handlePopupToggleClick(event: event, fromAccessibility: fromAccessibility)
        }

        statusLine.frame = NSRect(x: 14, y: 128, width: Self.popoverWidth - 28, height: 20)
        statusLine.alignment = .center
        statusLine.font = .systemFont(ofSize: 13, weight: .semibold)
        statusLine.setAccessibilityRole(.button)
        statusLine.onClick = { [weak self] event, fromAccessibility in
            self?.handlePopupToggleClick(event: event, fromAccessibility: fromAccessibility)
        }

        rateLabel.frame = NSRect(x: 14, y: 100, width: 112, height: 18)
        rateLabel.font = .systemFont(ofSize: 12, weight: .regular)
        rateLabel.alignment = .right

        rateField.font = .monospacedDigitSystemFont(ofSize: 12, weight: .regular)
        rateField.alignment = .right
        rateField.isEditable = true
        rateField.isSelectable = true
        rateField.delegate = self
        rateField.target = self
        rateField.action = #selector(rateFieldCommitted)

        rateStepper.minValue = 0.0
        rateStepper.maxValue = 200.0
        rateStepper.increment = 0.1
        rateStepper.valueWraps = false
        rateStepper.target = self
        rateStepper.action = #selector(rateStepperChanged)

        hotkeyButton.bezelStyle = .rounded
        hotkeyButton.setButtonType(.momentaryPushIn)
        hotkeyButton.target = self
        hotkeyButton.action = #selector(hotkeyButtonPressed)

        accessibilityButton.bezelStyle = .recessed
        accessibilityButton.controlSize = .small
        accessibilityButton.font = .systemFont(ofSize: 11, weight: .medium)
        accessibilityButton.target = self
        accessibilityButton.action = #selector(installAccessibilityPressed)

        infoItem.isBordered = false
        infoItem.imagePosition = .imageOnly
        infoItem.imageScaling = .scaleProportionallyDown
        guard let infoImage = NSImage(systemSymbolName: "info.circle", accessibilityDescription: nil)?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 15, weight: .bold)) else {
            emit(.rendererFailed)
            throw MenuViewFailure.assetsUnavailable
        }
        infoItem.image = infoImage
        infoItem.contentTintColor = .systemBlue
        infoItem.target = self
        infoItem.action = #selector(showInfo)

        showLogItem.bezelStyle = .rounded
        showLogItem.keyEquivalent = "l"
        showLogItem.target = self
        showLogItem.action = #selector(showLog)

        quitItem.bezelStyle = .rounded
        quitItem.keyEquivalent = "q"
        quitItem.target = self
        quitItem.action = #selector(quit)

        versionLine.frame = NSRect(x: 14, y: 4, width: Self.popoverWidth - 28, height: 12)
        versionLine.font = .monospacedDigitSystemFont(ofSize: 9, weight: .regular)
        versionLine.textColor = .secondaryLabelColor

        for child in [
            accessibilityButton, infoItem, preview, statusLine,
            rateLabel, rateField, rateStepper, hotkeyButton,
            showLogItem, quitItem, versionLine,
        ] {
            content.addSubview(child)
        }

        button.imagePosition = .imageOnly
        button.imageScaling = .scaleProportionallyDown
        button.target = self
        button.action = #selector(statusIconClicked)
        button.sendAction(on: [.leftMouseDown, .rightMouseDown])
        button.toolTip = nil
        button.isEnabled = false

        screenParametersObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.reportUiSurfaces() }
        }

        if images.count != 6 {
            emit(.rendererFailed)
        }
    }

    deinit {
        if let captureMonitor { NSEvent.removeMonitor(captureMonitor) }
        if let screenParametersObserver { NotificationCenter.default.removeObserver(screenParametersObserver) }
        for observer in popoverWindowObservers { NotificationCenter.default.removeObserver(observer) }
        for observer in statusWindowObservers { NotificationCenter.default.removeObserver(observer) }
        hoverTimer?.invalidate()
    }

    // MARK: - Status bar click (ALWAYS stops, NEVER starts)

    @objc func statusIconClicked() {
        activateStatusIcon(checkSynthetic: true)
    }

    private func activateStatusIcon(checkSynthetic: Bool) {
        if checkSynthetic && Self.isSyntheticClick(currentEvent()) { return }
        hideStatusHover()
        emit(.stopFromMenuBar)
        guard hasProjection else { return }
        if popover.isShown {
            popover.performClose(nil)
        } else {
            openMenu()
        }
    }

    // MARK: - Popup preview/status toggle (real clicks & Accessibility only; popover stays open)

    func handlePopupToggleClick(event: NSEvent? = nil, fromAccessibility: Bool = false) {
        if !fromAccessibility {
            let activeEvent = event ?? currentEvent()
            if Self.isSyntheticClick(activeEvent) { return }
        }
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        }
        emit(.toggleFromPopup)
    }

    private func openMenu() {
        guard hasProjection else { return }
        hideStatusHover()
        emit(.queryAccessibility)
        menuAnchor = button.bounds
        ensureStatusWindowObservers()
        if displaySurfaces {
            // Activate the accessory app so local hotkey capture and rateField receive keyboard focus.
            if #available(macOS 14.0, *) {
                NSApplication.shared.activate()
            } else {
                NSApplication.shared.activate(ignoringOtherApps: true)
            }
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            attachPopoverWindowObservers()
        }
        reportUiSurfaces()
    }

    func popoverDidShow(_ notification: Notification) {
        attachPopoverWindowObservers()
        reportUiSurfaces()
    }

    func popoverWillClose(_ notification: Notification) {
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        }
        clearPopupSparkles()
        detachPopoverWindowObservers()
        reportUiSurfaces(forcePopupClosed: true)
    }

    func popoverDidClose(_ notification: Notification) {
        clearPopupSparkles()
        detachPopoverWindowObservers()
        reportUiSurfaces(forcePopupClosed: true)
    }

    // MARK: - CoreGraphics self-surface bounds reporting

    private func attachPopoverWindowObservers() {
        detachPopoverWindowObservers()
        guard let window = popover.contentViewController?.view.window else { return }
        let names: [Notification.Name] = [
            NSWindow.didMoveNotification,
            NSWindow.didResizeNotification,
            NSWindow.didChangeScreenNotification,
        ]
        popoverWindowObservers = names.map { name in
            NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.reportUiSurfaces() }
            }
        }
    }

    private func detachPopoverWindowObservers() {
        for observer in popoverWindowObservers {
            NotificationCenter.default.removeObserver(observer)
        }
        popoverWindowObservers.removeAll()
    }

    private func ensureStatusWindowObservers() {
        let window = button.window
        guard window !== observedStatusWindow else { return }
        for observer in statusWindowObservers {
            NotificationCenter.default.removeObserver(observer)
        }
        statusWindowObservers.removeAll()
        observedStatusWindow = window
        guard let window else { return }
        let names: [Notification.Name] = [
            NSWindow.didMoveNotification,
            NSWindow.didResizeNotification,
            NSWindow.didChangeScreenNotification,
        ]
        statusWindowObservers = names.map { name in
            NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.reportUiSurfaces() }
            }
        }
    }

    func reportUiSurfaces(forcePopupClosed: Bool = false) {
        let screenHeight = primaryScreenHeightProvider()
        let popupAppKitRect: NSRect?
        if forcePopupClosed {
            popupAppKitRect = nil
        } else if let override = popupScreenRectOverride {
            popupAppKitRect = override()
        } else if popover.isShown {
            popupAppKitRect = popover.contentViewController?.view.window?.frame
        } else {
            popupAppKitRect = nil
        }

        let statusAppKitRect: NSRect?
        if let override = statusItemScreenRectOverride {
            statusAppKitRect = override()
        } else if let window = button.window {
            statusAppKitRect = window.convertToScreen(button.convert(button.bounds, to: nil))
        } else {
            statusAppKitRect = nil
        }

        let popupCG = screenHeight.flatMap { height in
            popupAppKitRect.flatMap { Self.cgScreenRect(for: $0, primaryScreenHeight: height) }
        }
        let statusCG = screenHeight.flatMap { height in
            statusAppKitRect.flatMap { Self.cgScreenRect(for: $0, primaryScreenHeight: height) }
        }

        if lastReportedPopup == popupCG && lastReportedStatusItem == statusCG {
            return
        }
        lastReportedPopup = popupCG
        lastReportedStatusItem = statusCG
        emit(.updateUiSurfaces(popup: popupCG, statusItem: statusCG))
    }

    // MARK: - Non-interactive popup sparkle burst animation

    private func clearPopupSparkles() {
        guard let sublayers = popover.contentViewController?.view.layer?.sublayers else { return }
        for layer in sublayers where layer.name == "ai2ac.sparkle" {
            layer.removeAllAnimations()
            layer.removeFromSuperlayer()
        }
    }

    private func triggerPopupSparkle(cgPoint: NSPoint) {
        let open = popover.isShown || (popupScreenRectOverride?() != nil)
        guard open,
              let contentView = popover.contentViewController?.view,
              let screenHeight = primaryScreenHeightProvider() else {
            return
        }
        let screenPoint = Self.appKitScreenPoint(fromCGPoint: cgPoint, primaryScreenHeight: screenHeight)
        let localPoint: NSPoint
        if let window = contentView.window {
            let windowPoint = window.convertPoint(fromScreen: screenPoint)
            localPoint = contentView.convert(windowPoint, from: nil)
        } else if let popupFrame = popupScreenRectOverride?() {
            localPoint = NSPoint(
                x: screenPoint.x - popupFrame.origin.x,
                y: screenPoint.y - popupFrame.origin.y
            )
        } else {
            return
        }
        guard contentView.bounds.insetBy(dx: -8, dy: -8).contains(localPoint) else { return }

        contentView.wantsLayer = true
        guard let hostLayer = contentView.layer else { return }

        let container = CALayer()
        container.name = "ai2ac.sparkle"
        container.bounds = CGRect(x: -20, y: -20, width: 40, height: 40)
        container.position = localPoint
        container.zPosition = 999

        let duration: CFTimeInterval = 0.35

        // Expanding subtle ring
        let ring = CAShapeLayer()
        ring.path = CGPath(ellipseIn: CGRect(x: -14, y: -14, width: 28, height: 28), transform: nil)
        ring.fillColor = nil
        ring.strokeColor = NSColor.systemOrange.withAlphaComponent(0.85).cgColor
        ring.lineWidth = 1.6
        ring.opacity = 0

        let ringScale = CABasicAnimation(keyPath: "transform.scale")
        ringScale.fromValue = 0.25
        ringScale.toValue = 1.15
        let ringFade = CABasicAnimation(keyPath: "opacity")
        ringFade.fromValue = 0.9
        ringFade.toValue = 0.0
        let ringGroup = CAAnimationGroup()
        ringGroup.animations = [ringScale, ringFade]
        ringGroup.duration = duration
        ringGroup.timingFunction = CAMediaTimingFunction(name: .easeOut)
        ringGroup.fillMode = .forwards
        ringGroup.isRemovedOnCompletion = false
        container.addSublayer(ring)

        // 8 radiating burst rays
        let rays = CAShapeLayer()
        let raysPath = CGMutablePath()
        for index in 0..<8 {
            let angle = CGFloat(index) * (.pi / 4.0)
            let cosA = cos(angle)
            let sinA = sin(angle)
            raysPath.move(to: CGPoint(x: cosA * 4.0, y: sinA * 4.0))
            raysPath.addLine(to: CGPoint(x: cosA * 17.0, y: sinA * 17.0))
        }
        rays.path = raysPath
        rays.fillColor = nil
        rays.strokeColor = NSColor.systemYellow.cgColor
        rays.lineWidth = 2.0
        rays.lineCap = .round
        rays.opacity = 0

        let raysScale = CABasicAnimation(keyPath: "transform.scale")
        raysScale.fromValue = 0.35
        raysScale.toValue = 1.15
        let raysTrim = CABasicAnimation(keyPath: "strokeStart")
        raysTrim.fromValue = 0.0
        raysTrim.toValue = 0.72
        let raysFade = CABasicAnimation(keyPath: "opacity")
        raysFade.fromValue = 1.0
        raysFade.toValue = 0.0
        let raysGroup = CAAnimationGroup()
        raysGroup.animations = [raysScale, raysTrim, raysFade]
        raysGroup.duration = duration
        raysGroup.timingFunction = CAMediaTimingFunction(name: .easeOut)
        raysGroup.fillMode = .forwards
        raysGroup.isRemovedOnCompletion = false
        container.addSublayer(rays)

        // Center spark dot
        let core = CAShapeLayer()
        core.path = CGPath(ellipseIn: CGRect(x: -3.0, y: -3.0, width: 6.0, height: 6.0), transform: nil)
        core.fillColor = NSColor.white.withAlphaComponent(0.95).cgColor
        core.opacity = 0
        let coreFade = CABasicAnimation(keyPath: "opacity")
        coreFade.fromValue = 1.0
        coreFade.toValue = 0.0
        coreFade.duration = 0.22
        coreFade.fillMode = .forwards
        coreFade.isRemovedOnCompletion = false
        container.addSublayer(core)

        // Add container and all three animations in one CATransaction, then remove deterministically after duration + 0.05s
        // (avoids Core Animation's 0ms CATransaction.setCompletionBlock quirk on newly attached/offscreen layers; ARCH-2/QUAL-1).
        CATransaction.begin()
        CATransaction.setAnimationDuration(duration)
        hostLayer.addSublayer(container)
        ring.add(ringGroup, forKey: "ringBurst")
        rays.add(raysGroup, forKey: "raysBurst")
        core.add(coreFade, forKey: "coreFade")
        CATransaction.commit()

        DispatchQueue.main.asyncAfter(deadline: .now() + duration + 0.05) { [weak container] in
            container?.removeFromSuperlayer()
        }

        sparkleBurstCount += 1
        lastSparkleLocalPoint = localPoint
    }

    // MARK: - Hover panel

    private func setHoverCadence(_ interval: TimeInterval) {
        guard displaySurfaces, !hoverQuit, hoverTimer?.timeInterval != interval else { return }
        hoverTimer?.invalidate()
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.pollStatusHover() }
        }
        timer.tolerance = interval / 10
        hoverTimer = timer
        scheduleHoverTimer(timer)
    }

    func suspendStatusHoverForQuit() {
        hoverQuit = true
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

    func pollStatusHover() {
        guard !popover.isShown, let window = button.window,
              window.isVisible, !button.isHiddenOrHasHiddenAncestor else {
            hideStatusHover()
            return
        }
        let point = mouseLocation()
        let frame = window.convertToScreen(button.convert(button.bounds, to: nil))
        if let panel = hoverPanel, panel.isVisible {
            guard panel.contains(point, below: frame) else {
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
        presentHoverPanel(below: frame, in: screen.visibleFrame)
    }

    func presentHoverPanel(below buttonFrame: NSRect, in visibleFrame: NSRect) {
        let panel = hoverPanel ?? StatusHoverPanel(rowCount: max(7, hoverRows.count)) { [weak self] intent in
            guard let self else { return }
            self.hideStatusHover()
            self.emit(intent)
        }
        hoverPanel = panel
        if panel.place(rows: hoverRows, below: buttonFrame, in: visibleFrame) {
            if !panel.isVisible {
                orderStatusHover(panel)
                emit(.inspectAccessibility)
            }
        } else {
            hideStatusHover()
        }
    }

    // MARK: - Clicks per sec control (raw input forwarded to Rust; zero Swift clamping/formatting)

    @objc func rateFieldCommitted() {
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        }
        rateCommittedByReturn = true
        emit(.setClicksPerSecInput(raw: rateField.stringValue))
    }

    func controlTextDidEndEditing(_ obj: Notification) {
        if rateCommittedByReturn {
            rateCommittedByReturn = false
            return
        }
        emit(.setClicksPerSecInput(raw: rateField.stringValue))
    }

    @objc func rateStepperChanged() {
        if Self.isSyntheticClick(currentEvent()) { return }
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        }
        emit(.setClicksPerSecStepper(value: rateStepper.doubleValue))
    }

    // MARK: - Hotkey capture control

    @objc func hotkeyButtonPressed() {
        if Self.isSyntheticClick(currentEvent()) { return }
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        } else {
            emit(.beginHotkeyCapture)
        }
    }

    private func startCaptureMonitor() {
        guard captureMonitor == nil else { return }
        captureMonitor = NSEvent.addLocalMonitorForEvents(
            matching: [.flagsChanged, .keyDown, .leftMouseDown, .rightMouseDown, .otherMouseDown]
        ) { [weak self] event in
            let forward = MainActor.assumeIsolated {
                guard let self else { return true }
                return self.handleCaptureEvent(event) != nil
            }
            return forward ? event : nil
        }
    }

    private func stopCaptureMonitor() {
        if let captureMonitor {
            NSEvent.removeMonitor(captureMonitor)
            self.captureMonitor = nil
        }
    }

    @discardableResult
    func handleCaptureEvent(_ event: NSEvent) -> NSEvent? {
        guard isCapturingHotkey else { return event }
        switch event.type {
        case .flagsChanged:
            let flags = event.modifierFlags
            emit(.updateHotkeyModifiers(
                cmd: flags.contains(.command),
                ctrl: flags.contains(.control),
                shift: flags.contains(.shift),
                opt: flags.contains(.option),
                fnKey: flags.contains(.function)
            ))
            return nil
        case .keyDown:
            if event.keyCode == 53 {
                isCapturingHotkey = false
                stopCaptureMonitor()
                emit(.clearHotkeyCapture)
                return nil
            }
            let flags = event.modifierFlags
            // Strip macOS's implicit .function flag on F1-F20 and navigation/arrow keys (ARCH-4/QUAL-7).
            let explicitFn = Self.implicitFunctionKeyCodes.contains(event.keyCode)
                ? false
                : flags.contains(.function)
            let label = Self.keyLabel(for: event.keyCode, characters: event.charactersIgnoringModifiers)
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.commitHotkeyCapture(
                cmd: flags.contains(.command),
                ctrl: flags.contains(.control),
                shift: flags.contains(.shift),
                opt: flags.contains(.option),
                fnKey: explicitFn,
                keyCode: event.keyCode,
                keyLabel: label
            ))
            return nil
        case .leftMouseDown, .rightMouseDown, .otherMouseDown:
            if Self.isSyntheticClick(event) {
                return nil
            }
            let insideHotkeyButton: Bool
            if let window = hotkeyButton.window, event.window === window {
                let pt = hotkeyButton.convert(event.locationInWindow, from: nil)
                insideHotkeyButton = hotkeyButton.bounds.contains(pt)
            } else {
                insideHotkeyButton = false
            }
            if !insideHotkeyButton {
                isCapturingHotkey = false
                stopCaptureMonitor()
                emit(.clearHotkeyCapture)
            }
            return event
        default:
            return event
        }
    }

    static func keyLabel(for keyCode: UInt16, characters: String?) -> String {
        switch keyCode {
        case 36: return "Return"
        case 48: return "Tab"
        case 49: return "Space"
        case 51: return "Delete"
        case 122: return "F1"
        case 120: return "F2"
        case 99: return "F3"
        case 118: return "F4"
        case 96: return "F5"
        case 97: return "F6"
        case 98: return "F7"
        case 100: return "F8"
        case 101: return "F9"
        case 109: return "F10"
        case 103: return "F11"
        case 111: return "F12"
        case 123: return "←"
        case 124: return "→"
        case 125: return "↓"
        case 126: return "↑"
        default:
            if let raw = characters?.trimmingCharacters(in: .whitespacesAndNewlines),
               !raw.isEmpty,
               !raw.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) {
                return raw.uppercased()
            }
            return "Key\(keyCode)"
        }
    }

    // MARK: - Other popover actions

    @objc func installAccessibilityPressed() {
        if Self.isSyntheticClick(currentEvent()) { return }
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        }
        if accessibilityButton.isEnabled {
            emit(.installAccessibility)
        }
    }

    @objc func showInfo() {
        if Self.isSyntheticClick(currentEvent()) { return }
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        }
        emit(.openInfo)
    }

    @objc func showLog() {
        if Self.isSyntheticClick(currentEvent()) { return }
        if isCapturingHotkey {
            isCapturingHotkey = false
            stopCaptureMonitor()
            emit(.clearHotkeyCapture)
        }
        popover.performClose(nil)
        emit(.showLog)
    }

    @objc func quit() {
        if Self.isSyntheticClick(currentEvent()) { return }
        // Clear capture state BEFORE closing popover so popoverWillClose does not emit ClearHotkeyCapture (QUAL-12).
        isCapturingHotkey = false
        stopCaptureMonitor()
        clearPopupSparkles()
        detachPopoverWindowObservers()
        reportUiSurfaces(forcePopupClosed: true)
        suspendStatusHoverForQuit()
        popover.performClose(nil)
        emit(.quit)
    }

    // MARK: - Rust projection rendering (supports full attach + changed-section deltas)

    func render(text: [String: String], flags: [String: Bool]) {
        if flags["terminate"] == true {
            isCapturingHotkey = false
            stopCaptureMonitor()
            detachPopoverWindowObservers()
            suspendStatusHoverForQuit()
            hasProjection = false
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
        if let seqText = text["sparkle_seq"],
           let seq = UInt64(seqText),
           let xText = text["sparkle_x"],
           let yText = text["sparkle_y"],
           let cgX = Double(xText),
           let cgY = Double(yText) {
            if seq != lastSparkleSeq {
                lastSparkleSeq = seq
                triggerPopupSparkle(cgPoint: NSPoint(x: cgX, y: cgY))
            }
            if text.count <= 3 && flags.isEmpty {
                return
            }
        }

        // Merge incoming delta keys on top of the current rendered projection cache.
        for (key, value) in text {
            renderedText[key] = value
        }
        for (key, value) in flags {
            renderedFlags[key] = value
        }
        let openInfoNow = flags["open_info"] == true
        renderedFlags["open_info"] = false

        guard let status = renderedText["status"],
              let asset = renderedText["icon_asset"],
              let previewAsset = renderedText["preview_asset"],
              let toggleHelp = renderedText["toggle_help"],
              let accessible = renderedText["accessibility"],
              let tooltip = renderedText["tooltip"],
              let version = renderedText["version"],
              let rateLabelText = renderedText["rate_label"],
              let rateValue = renderedText["rate_value"],
              let rateTenthsText = renderedText["rate_tenths"],
              let rateTenths = UInt32(rateTenthsText),
              let rateTooltip = renderedText["rate_tooltip"],
              let hotkeyPrefix = renderedText["hotkey_prefix"],
              let hotkeyValue = renderedText["hotkey_value"],
              let accessibilityTitle = renderedText["accessibility_title"],
              let accessibilityHelp = renderedText["accessibility_help"],
              let infoLabel = renderedText["info_label"],
              let infoHelp = renderedText["info_help"],
              let infoUrl = renderedText["info_url"],
              let showLog = renderedText["show_log"],
              let quit = renderedText["quit"],
              let openMenu = renderedText["open_menu"],
              let hoverClickingLabel = renderedText["hover_clicking_label"],
              let hoverClickingValue = renderedText["hover_clicking_value"],
              let hoverAccessibilityLabel = renderedText["hover_accessibility_label"],
              let hoverAccessibilityValue = renderedText["hover_accessibility_value"],
              let hoverHotkeyLabel = renderedText["hover_hotkey_label"],
              let hoverHotkeyValue = renderedText["hover_hotkey_value"],
              let hoverRateLabel = renderedText["hover_rate_label"],
              let hoverRateValue = renderedText["hover_rate_value"],
              let hoverLogLabel = renderedText["hover_log_label"],
              let hoverVersionLabel = renderedText["hover_version_label"],
              let hoverSiteLabel = renderedText["hover_site_label"],
              let quitEnabled = renderedFlags["quit_enabled"],
              let installed = renderedFlags["accessibility_installed"],
              let capturing = renderedFlags["hotkey_capturing"],
              let hotkeyItalic = renderedFlags["hotkey_italic"]
        else {
            emit(.rendererFailed)
            return
        }
        let actionable = renderedFlags["accessibility_actionable"] ?? !installed

        guard let image = images[asset], let largeImage = images[previewAsset] else {
            emit(.rendererFailed)
            return
        }

        if button.image !== image { button.image = image }
        if preview.image !== largeImage { preview.image = largeImage }
        preview.toolTip = toggleHelp
        preview.setAccessibilityLabel(status)
        preview.setAccessibilityHelp(toggleHelp)

        statusLine.stringValue = status
        statusLine.toolTip = tooltip
        statusLine.setAccessibilityLabel(status)
        statusLine.setAccessibilityHelp(toggleHelp)
        versionLine.stringValue = version

        rateLabel.stringValue = rateLabelText
        rateLabel.toolTip = rateTooltip
        if rateField.currentEditor() == nil {
            rateField.stringValue = rateValue
        }
        rateField.toolTip = rateTooltip
        rateStepper.doubleValue = Double(rateTenths) / 10.0
        rateStepper.toolTip = rateTooltip

        let attributedHotkey = NSMutableAttributedString(
            string: hotkeyPrefix,
            attributes: [.font: NSFont.systemFont(ofSize: 12, weight: .regular)]
        )
        let valueFont: NSFont = hotkeyItalic
            ? NSFontManager.shared.convert(NSFont.systemFont(ofSize: 12), toHaveTrait: .italicFontMask)
            : NSFont.systemFont(ofSize: 12, weight: .semibold)
        attributedHotkey.append(NSAttributedString(
            string: hotkeyValue,
            attributes: [
                .font: valueFont,
                .foregroundColor: hotkeyItalic ? NSColor.secondaryLabelColor : NSColor.labelColor,
            ]
        ))
        hotkeyButton.attributedTitle = attributedHotkey
        hotkeyButton.setAccessibilityLabel("\(hotkeyPrefix)\(hotkeyValue)")

        isCapturingHotkey = capturing
        if capturing {
            startCaptureMonitor()
        } else {
            stopCaptureMonitor()
        }

        accessibilityButton.title = accessibilityTitle
        accessibilityButton.toolTip = accessibilityHelp
        accessibilityButton.setAccessibilityLabel(accessibilityTitle)
        accessibilityButton.setAccessibilityHelp(accessibilityHelp)
        accessibilityButton.isEnabled = actionable
        accessibilityButton.contentTintColor = installed ? .systemGreen : .systemBlue

        infoItem.setAccessibilityLabel(infoLabel)
        infoItem.setAccessibilityHelp(infoHelp)
        infoItem.toolTip = infoHelp

        showLogItem.title = showLog
        quitItem.title = quit
        quitItem.isEnabled = quitEnabled

        let hoverLogValue = renderedText["hover_log_value"].flatMap { $0.isEmpty ? nil : $0 } ?? showLog
        let hoverLogPath = renderedText["hover_log_path"].flatMap { $0.isEmpty ? nil : $0 }

        hoverRows = [
            StatusHoverRow(label: hoverClickingLabel, value: hoverClickingValue),
            StatusHoverRow(
                label: hoverAccessibilityLabel,
                value: hoverAccessibilityValue,
                linkAction: actionable ? .installAccessibility : nil
            ),
            StatusHoverRow(label: hoverHotkeyLabel, value: hoverHotkeyValue),
            StatusHoverRow(label: hoverRateLabel, value: hoverRateValue),
            StatusHoverRow(
                label: hoverLogLabel,
                value: hoverLogValue,
                linkAction: .showLog,
                path: hoverLogPath
            ),
            StatusHoverRow(label: hoverVersionLabel, value: version),
            StatusHoverRow(label: hoverSiteLabel, value: infoUrl, linkAction: .openInfo),
        ]

        hasProjection = true
        button.isEnabled = true
        ensureStatusWindowObservers()
        reportUiSurfaces()
        button.setAccessibilityLabel(accessible)
        button.setAccessibilityValue(status)
        button.setAccessibilityHelp(tooltip)
        button.setAccessibilityCustomActions([
            NSAccessibilityCustomAction(name: openMenu, handler: { [weak self] in
                guard let self else { return false }
                self.activateStatusIcon(checkSynthetic: false)
                return true
            }),
        ])

        if quitEnabled && hoverTimer == nil {
            setHoverCadence(Self.idleHoverPollInterval)
        } else if !quitEnabled {
            stopStatusHover()
        }

        if openInfoNow {
            guard let url = URL(string: infoUrl), url.scheme == "https" else {
                emit(.infoFailed)
                return
            }
            emit(openURL(url) ? .infoOpened : .infoFailed)
        }
    }

    // MARK: - Read-only log window

    private func hideLog() {
        logWindow?.orderOut(nil)
        logTextView?.string = ""
    }

    private func presentLog(title: String, body: String, notice: String?) {
        if logWindow == nil {
            let window = EscapeCloseWindow(
                contentRect: NSRect(x: 0, y: 0, width: 640, height: 420),
                styleMask: [.titled, .closable, .resizable],
                backing: .buffered,
                defer: false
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
            return false
        }
        return true
    }
}
// end MenuBarController.swift
