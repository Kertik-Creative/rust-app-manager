import Foundation

public enum JobKind: String, Sendable {
    case install
    case update
    case uninstall

    public var gerund: String {
        switch self {
        case .install: return "Installing"
        case .update: return "Updating"
        case .uninstall: return "Uninstalling"
        }
    }
}

public struct QueuedJob: Equatable, Sendable {
    public let appId: String
    public let appName: String
    public let kind: JobKind
    public let fromBatch: Bool
    public let isSelfUpdate: Bool

    public init(appId: String, appName: String, kind: JobKind, fromBatch: Bool, isSelfUpdate: Bool) {
        self.appId = appId
        self.appName = appName
        self.kind = kind
        self.fromBatch = fromBatch
        self.isSelfUpdate = isSelfUpdate
    }
}

public struct JobQueue: Sendable {
    private var pending: [QueuedJob] = []
    public private(set) var active: QueuedJob? = nil
    public private(set) var batchFailures: Int = 0
    public var skippedRunning: [String] = []

    public init() {}

    public var pendingCount: Int { pending.count }
    public var isIdle: Bool { active == nil && pending.isEmpty }
    public func contains(_ appId: String) -> Bool {
        active?.appId == appId || pending.contains(where: { $0.appId == appId })
    }

    @discardableResult
    public mutating func enqueue(_ job: QueuedJob) -> Bool {
        if active?.appId == job.appId || pending.contains(where: { $0.appId == job.appId }) {
            return false
        }
        if job.isSelfUpdate {
            pending.append(job)
        } else if let idx = pending.firstIndex(where: \.isSelfUpdate) {
            pending.insert(job, at: idx)
        } else {
            pending.append(job)
        }
        return true
    }

    public mutating func popNext() -> QueuedJob? {
        guard !pending.isEmpty else { return nil }
        let next = pending.removeFirst()
        active = next
        return next
    }

    @discardableResult
    public mutating func finishActive(failed: Bool) -> QueuedJob? {
        guard let finished = active else { return nil }
        active = nil
        if failed && finished.fromBatch {
            batchFailures += 1
        }
        return finished
    }

    public var shouldPauseSelfUpdate: Bool {
        batchFailures > 0 && pending.first.map { $0.isSelfUpdate && $0.fromBatch } == true
    }

    public mutating func cancelPending() -> [QueuedJob] {
        let removed = pending
        pending.removeAll()
        return removed
    }

    public mutating func resetBatchStatsIfIdle() {
        if isIdle {
            batchFailures = 0
            skippedRunning.removeAll()
        }
    }
}
