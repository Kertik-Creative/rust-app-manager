import AppKit
import MacAppManagerCore

final class MainWindowController: NSWindowController, NSSearchFieldDelegate {
    let controller: AppController
    private var activeView: NavView = .allApps
    private var logExpanded = false
    private var searchQuery = ""
    private var iconCache: [String: NSImage] = [:]
    private var missingIcons: Set<String> = []
    private var cardStatusLabels: [String: NSTextField] = [:]
    private var reloadScheduled = false

    private let sidebarStack = NSStackView()
    private let navButtons: [NavView: NSButton] = {
        var dict: [NavView: NSButton] = [:]
        for v in NavView.allCases {
            let btn = NSButton(title: v.rawValue, target: nil, action: nil)
            btn.bezelStyle = .rounded
            btn.isBordered = false
            btn.alignment = .left
            btn.font = NSFont.systemFont(ofSize: 13, weight: .medium)
            btn.wantsLayer = true
            btn.layer?.cornerRadius = 6
            dict[v] = btn
        }
        return dict
    }()

    private let titleLabel = NSTextField(labelWithString: "All Apps")
    private let searchField = NSSearchField()
    private let addRepoButton = NSButton(title: "+ GitHub Repo", target: nil, action: nil)
    private let updateAllButton = NSButton(title: "Update All", target: nil, action: nil)
    private let refreshButton = NSButton(title: "Refresh", target: nil, action: nil)
    private let bannerLabel = NSTextField(labelWithString: "")
    private let contentScroll = NSScrollView()
    private let contentStack = NSStackView()
    private let drawerStatusLabel = NSTextField(labelWithString: "Recent activity")
    private let drawerProgress = NSProgressIndicator()
    private let cancelButton = NSButton(title: "Cancel", target: nil, action: nil)
    private let logToggleButton = NSButton(title: "Log ▴", target: nil, action: nil)
    private let logScroll = NSScrollView()
    private let logTextView = NSTextView()

    init(controller: AppController) {
        self.controller = controller
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 980, height: 680),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.title = "Mac App Manager"
        window.titlebarAppearsTransparent = true
        window.minSize = NSSize(width: 760, height: 500)
        window.center()
        super.init(window: window)
        buildUI()
        controller.onChange = { [weak self] in self?.scheduleReloadUI() }
        controller.onStatusUpdate = { [weak self] appId, status in
            self?.applyInlineStatusUpdate(appId: appId, status: status)
        }
        reloadUI()
    }

    private func scheduleReloadUI() {
        guard !reloadScheduled else { return }
        reloadScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.reloadScheduled = false
            self.reloadUI()
        }
    }

    private func applyInlineStatusUpdate(appId: String, status: AppStatus) {
        guard case .running(_, let label, _) = status else {
            scheduleReloadUI()
            return
        }
        if let lbl = cardStatusLabels[appId] {
            lbl.stringValue = label
            lbl.textColor = .controlAccentColor
        }
    }

    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    private func buildUI() {
        guard let root = window?.contentView else { return }
        root.wantsLayer = true

        // Translucent macOS sidebar.
        let sidebar = NSVisualEffectView()
        sidebar.material = .sidebar
        sidebar.blendingMode = .behindWindow
        sidebar.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(sidebar)

        let brandLabel = NSTextField(labelWithString: "Mac App Manager")
        brandLabel.font = NSFont.systemFont(ofSize: 13, weight: .semibold)
        brandLabel.translatesAutoresizingMaskIntoConstraints = false
        sidebar.addSubview(brandLabel)

        sidebarStack.orientation = .vertical
        sidebarStack.alignment = .leading
        sidebarStack.spacing = 4
        sidebarStack.translatesAutoresizingMaskIntoConstraints = false
        sidebar.addSubview(sidebarStack)

        for view in [NavView.allApps, .installed, .updates, .discover, .drivers, .crashes] {
            if let btn = navButtons[view] {
                btn.target = self
                btn.action = #selector(navClicked(_:))
                btn.tag = NavView.allCases.firstIndex(of: view) ?? 0
                sidebarStack.addArrangedSubview(btn)
                btn.widthAnchor.constraint(equalTo: sidebarStack.widthAnchor).isActive = true
                btn.heightAnchor.constraint(equalToConstant: 32).isActive = true
            }
        }
        if let settingsBtn = navButtons[.settings] {
            settingsBtn.target = self
            settingsBtn.action = #selector(navClicked(_:))
            settingsBtn.tag = NavView.allCases.firstIndex(of: .settings) ?? 4
            settingsBtn.translatesAutoresizingMaskIntoConstraints = false
            sidebar.addSubview(settingsBtn)
            NSLayoutConstraint.activate([
                settingsBtn.leadingAnchor.constraint(equalTo: sidebar.leadingAnchor, constant: 12),
                settingsBtn.trailingAnchor.constraint(equalTo: sidebar.trailingAnchor, constant: -12),
                settingsBtn.bottomAnchor.constraint(equalTo: sidebar.bottomAnchor, constant: -16),
                settingsBtn.heightAnchor.constraint(equalToConstant: 32),
            ])
        }

        // Main content column.
        let mainCol = NSView()
        mainCol.translatesAutoresizingMaskIntoConstraints = false
        root.addSubview(mainCol)

        titleLabel.font = NSFont.systemFont(ofSize: 22, weight: .bold)
        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(titleLabel)

        searchField.placeholderString = "Filter apps..."
        searchField.target = self
        searchField.action = #selector(searchSubmitted(_:))
        searchField.delegate = self
        searchField.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(searchField)

        addRepoButton.bezelStyle = .rounded
        addRepoButton.target = self
        addRepoButton.action = #selector(addRepoClicked(_:))
        addRepoButton.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(addRepoButton)

        updateAllButton.bezelStyle = .rounded
        updateAllButton.bezelColor = .controlAccentColor
        updateAllButton.contentTintColor = .white
        updateAllButton.target = self
        updateAllButton.action = #selector(updateAllClicked(_:))
        updateAllButton.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(updateAllButton)

        refreshButton.bezelStyle = .rounded
        refreshButton.target = self
        refreshButton.action = #selector(refreshClicked(_:))
        refreshButton.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(refreshButton)

        bannerLabel.font = NSFont.systemFont(ofSize: 12)
        bannerLabel.textColor = .secondaryLabelColor
        bannerLabel.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(bannerLabel)

        contentStack.orientation = .vertical
        contentStack.alignment = .leading
        contentStack.spacing = 10
        contentStack.edgeInsets = NSEdgeInsets(top: 10, left: 20, bottom: 16, right: 20)
        contentStack.translatesAutoresizingMaskIntoConstraints = false

        let docView = FlippedView()
        docView.translatesAutoresizingMaskIntoConstraints = false
        docView.addSubview(contentStack)
        contentScroll.documentView = docView
        contentScroll.hasVerticalScroller = true
        contentScroll.drawsBackground = false
        contentScroll.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(contentScroll)

        // Bottom drawer.
        let drawer = NSView()
        drawer.wantsLayer = true
        drawer.layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
        drawer.translatesAutoresizingMaskIntoConstraints = false
        mainCol.addSubview(drawer)

        drawerStatusLabel.font = NSFont.systemFont(ofSize: 12, weight: .medium)
        drawerStatusLabel.translatesAutoresizingMaskIntoConstraints = false
        drawer.addSubview(drawerStatusLabel)

        drawerProgress.isIndeterminate = true
        drawerProgress.style = .bar
        drawerProgress.translatesAutoresizingMaskIntoConstraints = false
        drawer.addSubview(drawerProgress)

        cancelButton.bezelStyle = .rounded
        cancelButton.target = self
        cancelButton.action = #selector(cancelClicked(_:))
        cancelButton.translatesAutoresizingMaskIntoConstraints = false
        drawer.addSubview(cancelButton)

        logToggleButton.bezelStyle = .rounded
        logToggleButton.target = self
        logToggleButton.action = #selector(toggleLogClicked(_:))
        logToggleButton.translatesAutoresizingMaskIntoConstraints = false
        drawer.addSubview(logToggleButton)

        logTextView.isEditable = false
        logTextView.font = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
        logScroll.documentView = logTextView
        logScroll.hasVerticalScroller = true
        logScroll.translatesAutoresizingMaskIntoConstraints = false
        logScroll.isHidden = true
        mainCol.addSubview(logScroll)

        NSLayoutConstraint.activate([
            sidebar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            sidebar.topAnchor.constraint(equalTo: root.topAnchor),
            sidebar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            sidebar.widthAnchor.constraint(equalToConstant: 210),

            brandLabel.leadingAnchor.constraint(equalTo: sidebar.leadingAnchor, constant: 18),
            brandLabel.topAnchor.constraint(equalTo: sidebar.topAnchor, constant: 38),

            sidebarStack.leadingAnchor.constraint(equalTo: sidebar.leadingAnchor, constant: 12),
            sidebarStack.trailingAnchor.constraint(equalTo: sidebar.trailingAnchor, constant: -12),
            sidebarStack.topAnchor.constraint(equalTo: brandLabel.bottomAnchor, constant: 18),

            mainCol.leadingAnchor.constraint(equalTo: sidebar.trailingAnchor),
            mainCol.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            mainCol.topAnchor.constraint(equalTo: root.topAnchor),
            mainCol.bottomAnchor.constraint(equalTo: root.bottomAnchor),

            titleLabel.leadingAnchor.constraint(equalTo: mainCol.leadingAnchor, constant: 20),
            titleLabel.topAnchor.constraint(equalTo: mainCol.topAnchor, constant: 30),

            refreshButton.trailingAnchor.constraint(equalTo: mainCol.trailingAnchor, constant: -20),
            refreshButton.centerYAnchor.constraint(equalTo: titleLabel.centerYAnchor),

            updateAllButton.trailingAnchor.constraint(equalTo: refreshButton.leadingAnchor, constant: -8),
            updateAllButton.centerYAnchor.constraint(equalTo: titleLabel.centerYAnchor),

            addRepoButton.trailingAnchor.constraint(equalTo: updateAllButton.leadingAnchor, constant: -8),
            addRepoButton.centerYAnchor.constraint(equalTo: titleLabel.centerYAnchor),

            searchField.trailingAnchor.constraint(equalTo: addRepoButton.leadingAnchor, constant: -8),
            searchField.centerYAnchor.constraint(equalTo: titleLabel.centerYAnchor),
            searchField.widthAnchor.constraint(equalToConstant: 200),

            bannerLabel.leadingAnchor.constraint(equalTo: mainCol.leadingAnchor, constant: 20),
            bannerLabel.trailingAnchor.constraint(equalTo: mainCol.trailingAnchor, constant: -20),
            bannerLabel.topAnchor.constraint(equalTo: titleLabel.bottomAnchor, constant: 8),

            contentScroll.leadingAnchor.constraint(equalTo: mainCol.leadingAnchor),
            contentScroll.trailingAnchor.constraint(equalTo: mainCol.trailingAnchor),
            contentScroll.topAnchor.constraint(equalTo: bannerLabel.bottomAnchor, constant: 8),
            contentScroll.bottomAnchor.constraint(equalTo: logScroll.topAnchor),

            docView.widthAnchor.constraint(equalTo: contentScroll.widthAnchor),
            contentStack.leadingAnchor.constraint(equalTo: docView.leadingAnchor),
            contentStack.trailingAnchor.constraint(equalTo: docView.trailingAnchor),
            contentStack.topAnchor.constraint(equalTo: docView.topAnchor),
            contentStack.bottomAnchor.constraint(equalTo: docView.bottomAnchor),

            logScroll.leadingAnchor.constraint(equalTo: mainCol.leadingAnchor, constant: 16),
            logScroll.trailingAnchor.constraint(equalTo: mainCol.trailingAnchor, constant: -16),
            logScroll.bottomAnchor.constraint(equalTo: drawer.topAnchor),
            logScroll.heightAnchor.constraint(equalToConstant: 0),

            drawer.leadingAnchor.constraint(equalTo: mainCol.leadingAnchor),
            drawer.trailingAnchor.constraint(equalTo: mainCol.trailingAnchor),
            drawer.bottomAnchor.constraint(equalTo: mainCol.bottomAnchor),
            drawer.heightAnchor.constraint(equalToConstant: 44),

            drawerStatusLabel.leadingAnchor.constraint(equalTo: drawer.leadingAnchor, constant: 16),
            drawerStatusLabel.centerYAnchor.constraint(equalTo: drawer.centerYAnchor),

            logToggleButton.trailingAnchor.constraint(equalTo: drawer.trailingAnchor, constant: -16),
            logToggleButton.centerYAnchor.constraint(equalTo: drawer.centerYAnchor),

            cancelButton.trailingAnchor.constraint(equalTo: logToggleButton.leadingAnchor, constant: -8),
            cancelButton.centerYAnchor.constraint(equalTo: drawer.centerYAnchor),

            drawerProgress.trailingAnchor.constraint(equalTo: cancelButton.leadingAnchor, constant: -12),
            drawerProgress.centerYAnchor.constraint(equalTo: drawer.centerYAnchor),
            drawerProgress.widthAnchor.constraint(equalToConstant: 140),
        ])
    }

    func focusSearch() {
        window?.makeFirstResponder(searchField)
    }

    func triggerRefresh() {
        controller.startRefresh(force: true)
    }

    @objc private func navClicked(_ sender: NSButton) {
        activeView = NavView.allCases[sender.tag]
        reloadUI()
    }

    @objc private func refreshClicked(_ sender: Any?) {
        controller.startRefresh(force: true)
    }

    @objc private func updateAllClicked(_ sender: Any?) {
        controller.updateAll()
    }

    @objc private func cancelClicked(_ sender: Any?) {
        controller.cancelPending()
    }

    @objc private func toggleLogClicked(_ sender: Any?) {
        logExpanded.toggle()
        logScroll.isHidden = !logExpanded
        logToggleButton.title = logExpanded ? "Log ▾" : "Log ▴"
        for c in logScroll.constraints where c.firstAttribute == .height {
            c.constant = logExpanded ? 140 : 0
        }
        reloadUI()
    }

    @objc private func addRepoClicked(_ sender: Any?) {
        let alert = NSAlert()
        alert.messageText = "Add GitHub Release Repo"
        alert.informativeText = "Enter owner/repo (e.g. Kertik-Creative/my-app):"
        let input = NSTextField(frame: NSRect(x: 0, y: 0, width: 320, height: 24))
        alert.accessoryView = input
        alert.addButton(withTitle: "Add")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn {
            if !controller.addCustomGitHub(repoSpec: input.stringValue) {
                let err = NSAlert()
                err.messageText = "Invalid Repository"
                err.informativeText = "Please enter a valid GitHub repository like owner/repo."
                err.runModal()
            }
        }
    }

    @objc private func searchSubmitted(_ sender: NSSearchField) {
        searchQuery = sender.stringValue
        if activeView == .discover {
            controller.searchHomebrew(query: searchQuery)
        } else {
            reloadUI()
        }
    }

    func controlTextDidChange(_ obj: Notification) {
        if let field = obj.object as? NSSearchField {
            searchQuery = field.stringValue
            if activeView != .discover {
                reloadUI()
            }
        }
    }

    private func reloadUI() {
        titleLabel.stringValue = activeView.rawValue
        let updCount = controller.updatesCount
        for (view, btn) in navButtons {
            let isSelected = view == activeView
            btn.layer?.backgroundColor = isSelected ? NSColor.controlAccentColor.withAlphaComponent(0.18).cgColor : NSColor.clear.cgColor
            btn.contentTintColor = isSelected ? .controlAccentColor : .labelColor
            if view == .updates && updCount > 0 {
                btn.title = "  Updates (\(updCount))"
            } else if view == .drivers && !controller.systemUpdates.isEmpty {
                btn.title = "  Drivers & System (\(controller.systemUpdates.count))"
            } else if view == .crashes && !controller.crashReports.isEmpty {
                btn.title = "  Crash Reports (\(controller.crashReports.count))"
            } else {
                btn.title = "  \(view.rawValue)"
            }
        }

        addRepoButton.isHidden = (activeView != .discover)
        updateAllButton.isHidden = (updCount == 0 || activeView == .settings)
        searchField.isHidden = (activeView == .settings)
        searchField.placeholderString = activeView == .discover ? "Search Homebrew (Return)..." : "Filter apps (⌘F)..."
        refreshButton.title = controller.isRefreshing ? "Checking..." : "Refresh"
        refreshButton.isEnabled = !controller.isRefreshing
        bannerLabel.stringValue = controller.bannerMessage ?? ""

        // Drawer status.
        if let active = controller.queue.active {
            let extra = controller.queue.pendingCount > 0 ? " (+\(controller.queue.pendingCount) queued)" : ""
            drawerStatusLabel.stringValue = "\(active.kind.gerund) \(active.appName)\(extra)"
            drawerProgress.isHidden = false
            drawerProgress.startAnimation(nil)
            cancelButton.isHidden = false
        } else {
            drawerStatusLabel.stringValue = controller.queue.pendingCount > 0 ? "\(controller.queue.pendingCount) job(s) paused" : "Recent activity"
            drawerProgress.isHidden = true
            drawerProgress.stopAnimation(nil)
            cancelButton.isHidden = controller.queue.pendingCount == 0
        }
        logTextView.string = controller.logs.joined(separator: "\n")
        if logExpanded {
            logTextView.scrollToEndOfDocument(nil)
        }

        // Rebuild cards.
        cardStatusLabels.removeAll(keepingCapacity: true)
        for sub in contentStack.arrangedSubviews {
            contentStack.removeArrangedSubview(sub)
            sub.removeFromSuperview()
        }

        if activeView == .settings {
            buildSettingsView()
            return
        }
        if activeView == .drivers {
            buildDriversView()
            return
        }
        if activeView == .crashes {
            buildCrashesView()
            return
        }

        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let filtered = controller.items.filter { item in
            let matchesView: Bool
            switch activeView {
            case .allApps: matchesView = true
            case .installed: matchesView = item.status.isInstalled
            case .updates: matchesView = item.status.hasUpdate
            case .discover: matchesView = !item.status.isInstalled
            case .drivers, .crashes, .settings: matchesView = false
            }
            let matchesQuery = q.isEmpty
                || item.catalog.macDisplayName.lowercased().contains(q)
                || item.catalog.tagline.lowercased().contains(q)
                || item.catalog.category.lowercased().contains(q)
            return matchesView && matchesQuery
        }

        for item in filtered {
            let card = makeAppCard(item)
            contentStack.addArrangedSubview(card)
            card.widthAnchor.constraint(equalTo: contentStack.widthAnchor, constant: -40).isActive = true
        }

        if activeView == .discover {
            let tip = NSTextField(labelWithString: controller.brewSearching ? "Searching Homebrew..." : (controller.brewSearchError ?? "Homebrew Search Results (press Return above to search):"))
            tip.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
            tip.textColor = .secondaryLabelColor
            contentStack.addArrangedSubview(tip)

            for pkg in controller.brewSearchResults {
                let row = makeBrewSearchRow(pkg)
                contentStack.addArrangedSubview(row)
                row.widthAnchor.constraint(equalTo: contentStack.widthAnchor, constant: -40).isActive = true
            }
        } else if filtered.isEmpty {
            let msg = activeView == .updates ? "All managed apps are up to date." : "No apps match the current view."
            let empty = NSTextField(labelWithString: msg)
            empty.textColor = .secondaryLabelColor
            contentStack.addArrangedSubview(empty)
        }
    }

    private func makeAppCard(_ item: AppItem) -> NSView {
        let card = NSView()
        card.wantsLayer = true
        card.layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
        card.layer?.cornerRadius = 10
        card.layer?.borderWidth = 1
        card.layer?.borderColor = NSColor.separatorColor.cgColor
        card.heightAnchor.constraint(equalToConstant: 78).isActive = true

        let badge: NSView
        let cachedIconURL = controller.paths.iconsDir.appendingPathComponent("\(item.id).png")
        if let bundle = item.installedBundle {
            let cacheKey = "bundle:\(bundle.url.path)"
            let icon: NSImage
            if let hit = iconCache[cacheKey] {
                icon = hit
            } else {
                let loaded = NSWorkspace.shared.icon(forFile: bundle.url.path)
                loaded.size = NSSize(width: 46, height: 46)
                iconCache[cacheKey] = loaded
                icon = loaded
            }
            let iconView = NSImageView()
            iconView.image = icon
            iconView.imageScaling = .scaleProportionallyUpOrDown
            iconView.translatesAutoresizingMaskIntoConstraints = false
            badge = iconView
        } else if let remoteImg = loadCachedRemoteIcon(id: item.id, url: cachedIconURL) {
            let iconView = NSImageView()
            iconView.image = remoteImg
            iconView.imageScaling = .scaleProportionallyUpOrDown
            iconView.translatesAutoresizingMaskIntoConstraints = false
            badge = iconView
        } else {
            let lbl = NSTextField(labelWithString: item.catalog.effectiveBadge)
            lbl.alignment = .center
            lbl.font = NSFont.systemFont(ofSize: 16, weight: .bold)
            lbl.textColor = .white
            lbl.wantsLayer = true
            lbl.layer?.backgroundColor = colorFromHex(item.catalog.accent).cgColor
            lbl.layer?.cornerRadius = 10
            lbl.translatesAutoresizingMaskIntoConstraints = false
            badge = lbl
        }
        card.addSubview(badge)

        let sourceTag: String
        if item.catalog.isGitHub {
            sourceTag = "GitHub"
        } else if controller.brewPath != nil {
            sourceTag = "Homebrew"
        } else if let info = item.catalog.brewIdentifier,
                  controller.portPath != nil,
                  MacPorts.mappedPortName(for: item.id, formula: info.isCask ? nil : info.name) != nil {
            sourceTag = "MacPorts"
        } else if let info = item.catalog.brewIdentifier,
                  controller.cargoPath != nil,
                  CargoPackages.mappedCrateName(for: item.id, formula: info.isCask ? nil : info.name) != nil {
            sourceTag = "Cargo"
        } else if item.id == "git" {
            sourceTag = "Apple CLT"
        } else if item.catalog.directMacDownload != nil {
            sourceTag = "Direct"
        } else {
            sourceTag = "Homebrew"
        }
        let grade = computeGrade(for: item)
        let title = NSTextField(labelWithString: "\(item.catalog.macDisplayName)  ·  \(sourceTag)  ·  \(item.catalog.category)")
        title.font = NSFont.systemFont(ofSize: 14, weight: .semibold)
        title.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(title)

        let gradePill = NSTextField(labelWithString: grade.letter)
        gradePill.alignment = .center
        gradePill.font = NSFont.systemFont(ofSize: 11, weight: .bold)
        gradePill.textColor = .white
        gradePill.wantsLayer = true
        gradePill.layer?.backgroundColor = colorFromHex(grade.hexColor).cgColor
        gradePill.layer?.cornerRadius = 4
        gradePill.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(gradePill)

        let desc = NSTextField(labelWithString: item.catalog.tagline)
        desc.font = NSFont.systemFont(ofSize: 12)
        desc.textColor = .secondaryLabelColor
        desc.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(desc)

        let statusText: String
        let statusColor: NSColor
        switch item.status {
        case .unknown: (statusText, statusColor) = ("Checking status...", .secondaryLabelColor)
        case .notInstalled: (statusText, statusColor) = (item.latestRelease.map { "Not installed · Latest \($0.tagName)" } ?? "Not installed", .secondaryLabelColor)
        case .installed(let v, let unk):
            (statusText, statusColor) = unk ? ("Installed (unknown version)", .systemOrange) : ("Installed\(v.map { " · \($0)" } ?? "")", .systemGreen)
        case .updateAvailable(let cur, let avail):
            (statusText, statusColor) = ("Update available · \(cur) → \(avail)", .controlAccentColor)
        case .queued(let k): (statusText, statusColor) = ("Queued (\(k.gerund))", .systemOrange)
        case .running(_, let lbl, _): (statusText, statusColor) = (lbl, .controlAccentColor)
        case .failed(let err): (statusText, statusColor) = ("Error: \(err)", .systemRed)
        }

        let statusLabel = NSTextField(labelWithString: statusText)
        statusLabel.font = NSFont.systemFont(ofSize: 11.5, weight: .medium)
        statusLabel.textColor = statusColor
        statusLabel.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(statusLabel)
        cardStatusLabels[item.id] = statusLabel

        let primaryTitle: String
        switch item.status {
        case .updateAvailable: primaryTitle = "Update"
        case .installed: primaryTitle = "Open"
        case .queued: primaryTitle = "Queued"
        case .running: primaryTitle = "Working..."
        default: primaryTitle = "Install"
        }

        let primary = ClosureButton(title: primaryTitle) { [weak self] in
            guard let self = self else { return }
            switch item.status {
            case .updateAvailable: self.controller.enqueue(appId: item.id, kind: .update, fromBatch: false)
            case .installed: self.controller.openApp(item)
            case .queued, .running: break
            default: self.controller.enqueue(appId: item.id, kind: .install, fromBatch: false)
            }
        }
        primary.bezelStyle = .rounded
        if item.status.hasUpdate || !item.status.isInstalled {
            primary.bezelColor = .controlAccentColor
            primary.contentTintColor = .white
        }
        primary.isEnabled = !item.status.isBusy
        primary.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(primary)

        let overflow = ClosureButton(title: "⋯") { [weak self] in
            guard let self = self else { return }
            let menu = NSMenu()
            if item.installedBundle != nil {
                menu.addItem(withClosure("Open") { self.controller.openApp(item) })
                menu.addItem(withClosure("Reveal in Finder") { self.controller.revealInFinder(item) })
            }
            if item.status.hasUpdate {
                menu.addItem(withClosure("Update") { self.controller.enqueue(appId: item.id, kind: .update, fromBatch: false) })
            }
            menu.addItem(withClosure("Reinstall / Update") { self.controller.enqueue(appId: item.id, kind: .install, fromBatch: false) })
            if let url = URL(string: item.catalog.homepage), !item.catalog.homepage.isEmpty {
                menu.addItem(withClosure("Open Homepage / Releases") { NSWorkspace.shared.open(url) })
            }
            menu.addItem(withClosure("Grade Breakdown...") {
                let g = self.computeGrade(for: item)
                let alert = NSAlert()
                alert.messageText = "\(item.catalog.macDisplayName): \(g.letter) (\(g.score)/100)"
                alert.informativeText = g.reasons.joined(separator: "\n")
                alert.runModal()
            })
            if item.status.isInstalled {
                menu.addItem(.separator())
                menu.addItem(withClosure("Uninstall") {
                    self.controller.enqueue(appId: item.id, kind: .uninstall, fromBatch: false)
                })
            }
            if item.isCustom {
                menu.addItem(.separator())
                menu.addItem(withClosure("Remove from List") {
                    self.controller.removeCustom(appId: item.id)
                })
            }
            if let event = NSApp.currentEvent {
                NSMenu.popUpContextMenu(menu, with: event, for: card)
            }
        }
        overflow.bezelStyle = .rounded
        overflow.translatesAutoresizingMaskIntoConstraints = false
        card.addSubview(overflow)

        NSLayoutConstraint.activate([
            badge.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 14),
            badge.centerYAnchor.constraint(equalTo: card.centerYAnchor),
            badge.widthAnchor.constraint(equalToConstant: 46),
            badge.heightAnchor.constraint(equalToConstant: 46),

            title.leadingAnchor.constraint(equalTo: badge.trailingAnchor, constant: 14),
            title.topAnchor.constraint(equalTo: card.topAnchor, constant: 12),

            gradePill.leadingAnchor.constraint(equalTo: title.trailingAnchor, constant: 8),
            gradePill.centerYAnchor.constraint(equalTo: title.centerYAnchor),
            gradePill.widthAnchor.constraint(equalToConstant: 28),
            gradePill.heightAnchor.constraint(equalToConstant: 18),

            desc.leadingAnchor.constraint(equalTo: title.leadingAnchor),
            desc.topAnchor.constraint(equalTo: title.bottomAnchor, constant: 2),

            statusLabel.leadingAnchor.constraint(equalTo: title.leadingAnchor),
            statusLabel.topAnchor.constraint(equalTo: desc.bottomAnchor, constant: 2),

            overflow.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -14),
            overflow.centerYAnchor.constraint(equalTo: card.centerYAnchor),
            overflow.widthAnchor.constraint(equalToConstant: 36),

            primary.trailingAnchor.constraint(equalTo: overflow.leadingAnchor, constant: -8),
            primary.centerYAnchor.constraint(equalTo: card.centerYAnchor),
            primary.widthAnchor.constraint(equalToConstant: 88),
        ])
        return card
    }

    private func loadCachedRemoteIcon(id: String, url: URL) -> NSImage? {
        let key = "remote:\(id)"
        if let hit = iconCache[key] {
            return hit
        }
        if missingIcons.contains(key) {
            return nil
        }
        guard FileManager.default.fileExists(atPath: url.path),
              let img = NSImage(contentsOf: url) else {
            missingIcons.insert(key)
            return nil
        }
        img.size = NSSize(width: 46, height: 46)
        iconCache[key] = img
        return img
    }

    private func computeGrade(for item: AppItem) -> AppGrade {
        let isInstalled = item.status.isInstalled
        let unknownVer: Bool
        if case .installed(_, let u) = item.status { unknownVer = u } else { unknownVer = false }
        let isFailed: Bool
        if case .failed = item.status { isFailed = true } else { isFailed = false }
        let brewInfo = item.catalog.brewIdentifier
        let hasAltPkg = brewInfo.map { info in
            (controller.portPath != nil && MacPorts.mappedPortName(for: item.id, formula: info.isCask ? nil : info.name) != nil)
                || (controller.cargoPath != nil && CargoPackages.mappedCrateName(for: item.id, formula: info.isCask ? nil : info.name) != nil)
        } ?? false
        let hasReleaseOrPkg = item.latestRelease != nil || item.catalog.directMacDownload != nil || (controller.brewPath != nil && item.catalog.isHomebrew) || hasAltPkg
        let supportsWaitPid: Bool
        if case .githubRelease(let gh) = item.catalog.source { supportsWaitPid = gh.macosSupportsWaitPid } else { supportsWaitPid = false }
        return AppGrading.compute(
            isInstalled: isInstalled,
            unknownVersion: unknownVer,
            hasUpdate: item.status.hasUpdate,
            isFailed: isFailed,
            hasReleaseOrPackage: hasReleaseOrPkg,
            hasSHA256: item.latestRelease?.sha256 != nil,
            isManagedPackage: (controller.brewPath != nil && item.catalog.isHomebrew) || hasAltPkg,
            hasIcon: item.catalog.iconURL?.hasPrefix("https://") == true,
            hasHomepage: !item.catalog.homepage.isEmpty,
            supportsWaitPid: supportsWaitPid,
            gradeOverride: item.catalog.gradeOverride,
            gradeNote: item.catalog.gradeNote
        )
    }

    private func makeBrewSearchRow(_ pkg: BrewPackage) -> NSView {
        let row = NSView()
        row.wantsLayer = true
        row.layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
        row.layer?.cornerRadius = 8
        row.heightAnchor.constraint(equalToConstant: 44).isActive = true

        let lbl = NSTextField(labelWithString: "\(pkg.name)  ·  \(pkg.isCask ? "cask" : "formula")")
        lbl.font = NSFont.systemFont(ofSize: 13, weight: .medium)
        lbl.translatesAutoresizingMaskIntoConstraints = false
        row.addSubview(lbl)

        let btn = ClosureButton(title: "Install") { [weak self] in
            self?.controller.addAndInstallBrew(pkg)
            self?.activeView = .allApps
            self?.reloadUI()
        }
        btn.bezelStyle = .rounded
        btn.bezelColor = .controlAccentColor
        btn.contentTintColor = .white
        btn.translatesAutoresizingMaskIntoConstraints = false
        row.addSubview(btn)

        NSLayoutConstraint.activate([
            lbl.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 14),
            lbl.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            btn.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
            btn.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            btn.widthAnchor.constraint(equalToConstant: 80),
        ])
        return row
    }

    private func buildCrashesView() {
        let intro = NSTextField(labelWithString: "Automatic crash reports from Kertik apps (panic hooks and macOS DiagnosticReports). Home paths are redacted before sharing.")
        intro.textColor = .secondaryLabelColor
        contentStack.addArrangedSubview(intro)

        let actions = NSStackView()
        actions.orientation = .horizontal
        actions.spacing = 8
        let rescanBtn = ClosureButton(title: "Rescan Crash Logs") { [weak self] in
            self?.controller.refreshCrashReports()
        }
        rescanBtn.bezelStyle = .rounded
        rescanBtn.bezelColor = .controlAccentColor
        rescanBtn.contentTintColor = .white
        actions.addArrangedSubview(rescanBtn)

        let openDirBtn = ClosureButton(title: "Open Crash Folder") {
            let dir = CrashReporter.sharedCrashDir()
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            NSWorkspace.shared.open(dir)
        }
        openDirBtn.bezelStyle = .rounded
        actions.addArrangedSubview(openDirBtn)
        contentStack.addArrangedSubview(actions)

        if controller.crashReports.isEmpty {
            let okLbl = NSTextField(labelWithString: "No crash reports found for your Kertik apps.")
            okLbl.textColor = .secondaryLabelColor
            contentStack.addArrangedSubview(okLbl)
            return
        }

        for entry in controller.crashReports {
            let row = NSView()
            row.wantsLayer = true
            row.layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
            row.layer?.cornerRadius = 8
            row.layer?.borderWidth = 1
            row.layer?.borderColor = NSColor.separatorColor.withAlphaComponent(0.35).cgColor
            row.heightAnchor.constraint(equalToConstant: 74).isActive = true

            let title = NSTextField(labelWithString: "\(entry.appName) v\(entry.version)  ·  \(entry.source.rawValue)")
            title.font = NSFont.systemFont(ofSize: 13.5, weight: .semibold)
            title.translatesAutoresizingMaskIntoConstraints = false
            row.addSubview(title)

            let sub = NSTextField(labelWithString: "\(entry.timestamp)  —  \(entry.summary)")
            sub.font = NSFont.systemFont(ofSize: 11.5)
            sub.textColor = .secondaryLabelColor
            sub.lineBreakMode = .byTruncatingTail
            sub.translatesAutoresizingMaskIntoConstraints = false
            row.addSubview(sub)

            let btnStack = NSStackView()
            btnStack.orientation = .horizontal
            btnStack.spacing = 6
            btnStack.translatesAutoresizingMaskIntoConstraints = false
            btnStack.addArrangedSubview(ClosureButton(title: "View") { [weak self] in
                let alert = NSAlert()
                alert.messageText = "\(entry.appName) Crash Report"
                let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 520, height: 260))
                let tv = NSTextView(frame: scroll.bounds)
                tv.isEditable = false
                tv.font = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
                tv.string = entry.fullMarkdown
                scroll.documentView = tv
                scroll.hasVerticalScroller = true
                alert.accessoryView = scroll
                alert.addButton(withTitle: "Close")
                if let win = self?.window {
                    alert.beginSheetModal(for: win)
                } else {
                    alert.runModal()
                }
            })
            btnStack.addArrangedSubview(ClosureButton(title: "Copy") { [weak self] in
                self?.controller.copyCrashReport(entry)
            })
            let reportBtn = ClosureButton(title: "Report") { [weak self] in
                self?.controller.reportCrashOnGitHub(entry)
            }
            reportBtn.bezelColor = .controlAccentColor
            reportBtn.contentTintColor = .white
            btnStack.addArrangedSubview(reportBtn)
            btnStack.addArrangedSubview(ClosureButton(title: "Delete") { [weak self] in
                self?.controller.deleteCrashReport(entry)
            })
            row.addSubview(btnStack)

            contentStack.addArrangedSubview(row)
            row.widthAnchor.constraint(equalTo: contentStack.widthAnchor, constant: -40).isActive = true

            NSLayoutConstraint.activate([
                title.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 14),
                title.topAnchor.constraint(equalTo: row.topAnchor, constant: 14),
                title.trailingAnchor.constraint(lessThanOrEqualTo: btnStack.leadingAnchor, constant: -12),
                sub.leadingAnchor.constraint(equalTo: title.leadingAnchor),
                sub.topAnchor.constraint(equalTo: title.bottomAnchor, constant: 4),
                sub.trailingAnchor.constraint(lessThanOrEqualTo: btnStack.leadingAnchor, constant: -12),
                btnStack.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
                btnStack.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            ])
        }
    }

    private func buildDriversView() {
        let intro = NSTextField(labelWithString: "On macOS, hardware drivers, firmware, and OS updates are delivered through Apple Software Update.")
        intro.textColor = .secondaryLabelColor
        contentStack.addArrangedSubview(intro)

        let actions = NSStackView()
        actions.orientation = .horizontal
        actions.spacing = 8
        let scanBtn = ClosureButton(title: controller.scanningSystemUpdates ? "Scanning..." : "Check Software Update") { [weak self] in
            self?.controller.scanSystemUpdates()
        }
        scanBtn.bezelStyle = .rounded
        scanBtn.bezelColor = .controlAccentColor
        scanBtn.contentTintColor = .white
        scanBtn.isEnabled = !controller.scanningSystemUpdates
        actions.addArrangedSubview(scanBtn)

        let openBtn = ClosureButton(title: "Open System Settings") { [weak self] in
            self?.controller.openSystemSoftwareUpdate()
        }
        openBtn.bezelStyle = .rounded
        actions.addArrangedSubview(openBtn)
        contentStack.addArrangedSubview(actions)

        if let err = controller.systemUpdatesError {
            let errLbl = NSTextField(labelWithString: "Error: \(err)")
            errLbl.textColor = .systemRed
            contentStack.addArrangedSubview(errLbl)
        } else if controller.systemUpdates.isEmpty {
            let okLbl = NSTextField(labelWithString: controller.scanningSystemUpdates ? "Checking Apple Software Update..." : "No pending driver or system updates found. Click Check Software Update to scan again.")
            okLbl.textColor = .secondaryLabelColor
            contentStack.addArrangedSubview(okLbl)
        } else {
            for upd in controller.systemUpdates {
                let row = NSView()
                row.wantsLayer = true
                row.layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
                row.layer?.cornerRadius = 8
                row.layer?.borderWidth = 1
                row.layer?.borderColor = NSColor.separatorColor.cgColor
                row.heightAnchor.constraint(equalToConstant: 64).isActive = true

                let t = NSTextField(labelWithString: upd.title)
                t.font = NSFont.systemFont(ofSize: 13.5, weight: .semibold)
                t.translatesAutoresizingMaskIntoConstraints = false
                row.addSubview(t)

                let sub = NSTextField(labelWithString: "v\(upd.version)  ·  \(upd.size)\(upd.requiresRestart ? "  ·  Restart required" : "")")
                sub.font = NSFont.systemFont(ofSize: 11.5)
                sub.textColor = .secondaryLabelColor
                sub.translatesAutoresizingMaskIntoConstraints = false
                row.addSubview(sub)

                let openRowBtn = ClosureButton(title: "Open Settings") { [weak self] in
                    self?.controller.openSystemSoftwareUpdate()
                }
                openRowBtn.bezelStyle = .rounded
                openRowBtn.translatesAutoresizingMaskIntoConstraints = false
                row.addSubview(openRowBtn)

                NSLayoutConstraint.activate([
                    t.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 14),
                    t.topAnchor.constraint(equalTo: row.topAnchor, constant: 12),
                    sub.leadingAnchor.constraint(equalTo: t.leadingAnchor),
                    sub.topAnchor.constraint(equalTo: t.bottomAnchor, constant: 3),
                    openRowBtn.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
                    openRowBtn.centerYAnchor.constraint(equalTo: row.centerYAnchor),
                ])
                contentStack.addArrangedSubview(row)
                row.widthAnchor.constraint(equalTo: contentStack.widthAnchor, constant: -40).isActive = true
            }
        }
    }

    private func buildSettingsView() {
        let urlLabel = NSTextField(labelWithString: "GitHub Catalog URL (catalog.json)")
        urlLabel.font = NSFont.systemFont(ofSize: 14, weight: .semibold)
        contentStack.addArrangedSubview(urlLabel)

        let urlVal = NSTextField(string: controller.config.catalogURL)
        urlVal.widthAnchor.constraint(greaterThanOrEqualToConstant: 520).isActive = true
        contentStack.addArrangedSubview(urlVal)

        let btnRow = NSStackView()
        btnRow.orientation = .horizontal
        btnRow.spacing = 8
        btnRow.addArrangedSubview(ClosureButton(title: "Save & Refresh") { [weak self] in
            let v = urlVal.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            if v.hasPrefix("https://") || v.hasPrefix("http://") { self?.controller.setCatalogURL(v) }
        })
        btnRow.addArrangedSubview(ClosureButton(title: "Reset Default") { [weak self] in
            self?.controller.setCatalogURL(defaultCatalogURLString)
        })
        btnRow.addArrangedSubview(ClosureButton(title: "Open Data Folder") { [weak self] in
            guard let dir = self?.controller.paths.dataDir else { return }
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            NSWorkspace.shared.open(dir)
        })
        contentStack.addArrangedSubview(btnRow)

        let backendStack = NSStackView()
        backendStack.orientation = .vertical
        backendStack.alignment = .leading
        backendStack.spacing = 4
        let backendHeader = NSTextField(labelWithString: "Package Backends (Intel & Apple Silicon)")
        backendHeader.font = NSFont.boldSystemFont(ofSize: 12)
        backendStack.addArrangedSubview(backendHeader)

        let lines: [String] = [
            "Homebrew: \(controller.brewPath ?? "Not installed (Apple Silicon / older Intel)")",
            "MacPorts: \(controller.portPath ?? "Not installed (recommended Intel Mac alternative)")",
            "Cargo (crates.io): \(controller.cargoPath ?? "Not installed")",
            "Direct HTTPS (.dmg/.zip/.pkg): Enabled",
        ]
        for line in lines {
            let lbl = NSTextField(labelWithString: line)
            lbl.textColor = .secondaryLabelColor
            backendStack.addArrangedSubview(lbl)
        }
        if controller.portPath == nil {
            backendStack.addArrangedSubview(ClosureButton(title: "Download MacPorts (macports.org)...") {
                if let url = URL(string: "https://www.macports.org/install.php") {
                    NSWorkspace.shared.open(url)
                }
            })
        }
        contentStack.addArrangedSubview(backendStack)
    }
}

private final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

private final class ClosureButton: NSButton {
    private let handler: () -> Void
    init(title: String, handler: @escaping () -> Void) {
        self.handler = handler
        super.init(frame: .zero)
        self.title = title
        self.target = self
        self.action = #selector(runHandler)
    }
    required init?(coder: NSCoder) { fatalError() }
    @objc private func runHandler() { handler() }
}

private final class ClosureMenuItem: NSMenuItem {
    private let handler: () -> Void
    init(title: String, handler: @escaping () -> Void) {
        self.handler = handler
        super.init(title: title, action: #selector(runHandler), keyEquivalent: "")
        self.target = self
    }
    required init(coder: NSCoder) { fatalError() }
    @objc private func runHandler() { handler() }
}

private func withClosure(_ title: String, handler: @escaping () -> Void) -> NSMenuItem {
    ClosureMenuItem(title: title, handler: handler)
}

private func colorFromHex(_ raw: String) -> NSColor {
    let hex = raw.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "#", with: "")
    guard hex.count == 6, let rgb = UInt32(hex, radix: 16) else { return .controlAccentColor }
    let r = CGFloat((rgb >> 16) & 0xFF) / 255.0
    let g = CGFloat((rgb >> 8) & 0xFF) / 255.0
    let b = CGFloat(rgb & 0xFF) / 255.0
    return NSColor(srgbRed: r, green: g, blue: b, alpha: 1.0)
}
