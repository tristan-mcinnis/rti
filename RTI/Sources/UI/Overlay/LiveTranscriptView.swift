import AppKit
import RTICore
import SwiftUI
import HouseDesign

// MARK: - The list

/// The live transcript as a calm reading column: no box per speaker, one
/// quiet label per turn of one speaker (`LiveTranscriptPresentation.turns`),
/// the mic wearer's turns on the right in a soft bubble, everyone else as plain text on the left. Interim
/// words appear in lighter ink in their speaker's current run.
///
/// The Core projection shares its frozen history and replaces only its live
/// tail. Stable row IDs and revisions let the lazy list skip unchanged runs.
struct LiveTranscriptList: View, Equatable {
    let turns: LiveTranscriptPresentation.LiveTurns
    let revision: Int
    var isActive = true
    var sessionID: String?
    var following: Bool = LiveTranscriptList.startsFollowing
    var onFollowingChanged: ((Bool) -> Void)?

    /// Render proofs start scrolled away from the latest line to show the
    /// "Jump to latest" control; the app always starts following.
    static var startsFollowing = true

    @State private var scrollAnchor = TranscriptScrollAnchor()

    private var followingBinding: Binding<Bool> {
        Binding(get: { following }, set: { onFollowingChanged?($0) })
    }

    private func setFollowing(_ value: Bool) {
        onFollowingChanged?(value)
    }

    private struct FollowUpdate: Equatable {
        let revision: Int
        let isActive: Bool
        let sessionID: String?
    }

    private var followUpdate: FollowUpdate {
        FollowUpdate(revision: revision, isActive: isActive, sessionID: sessionID)
    }

    /// The owner advances the revision whenever it replaces the snapshot.
    /// Raw arrivals while hidden therefore skip even the historical ID diff.
    nonisolated static func == (lhs: LiveTranscriptList, rhs: LiveTranscriptList) -> Bool {
        lhs.revision == rhs.revision
            && lhs.isActive == rhs.isActive
            && lhs.sessionID == rhs.sessionID
            && lhs.following == rhs.following
    }


    var body: some View {
        ScrollViewReader { proxy in
            ZStack(alignment: .bottom) {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: House.Spacing.sm) {
                        ForEach(turns) { turn in
                            TranscriptRunView(turn: turn)
                                .equatable()
                                .simultaneousGesture(TapGesture().onEnded {
                                    if !turn.isNote { ResearchCodebookController.shared.selectedOffset = turn.startMs }
                                })
                        }
                    }
                    .padding(.top, House.Spacing.xxs)
                    .padding(.bottom, House.Spacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(TranscriptScrollTracking(following: followingBinding, isActive: isActive, anchor: scrollAnchor))
                }
                .scrollContentBackground(.hidden)
                // Room for the fade above the first line, outside the scroll layout.
                .contentMargins(.top, House.Spacing.lg - House.Spacing.xxs, for: .scrollContent)
                // Lines leaving the top fade out instead of cutting at the edge.
                .mask {
                    VStack(spacing: 0) {
                        LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom)
                            .frame(height: House.Spacing.sm)
                        Color.black
                    }
                }
                .accessibilityIdentifier("rti-live-transcript")
                .focusable()
                .onKeyPress("s") {
                    guard isActive, ResearchCodebookController.shared.location != nil, SessionCoordinator.shared.isRunning else { return .ignored }
                    Task { await ResearchCodebookController.shared.star() }
                    return .handled
                }
                .onChange(of: ResearchCodebookController.shared.pendingJump, initial: true) { _, offset in
                    guard isActive, let offset, let turn = turns.last(where: { ($0.startMs ?? Int.max) <= offset }) else { return }
                    setFollowing(false)
                    scrollAnchor.clear()
                    proxy.scrollTo(turn.id, anchor: .center)
                    ResearchCodebookController.shared.pendingJump = nil
                }
                // Activation, a new session and a new snapshot can arrive in one
                // frame. Resolve their follow policy once before issuing a scroll.
                .onChange(of: followUpdate, initial: true) { previous, current in
                    if previous.sessionID != current.sessionID {
                        setFollowing(true)
                        scrollAnchor.clear()
                    }
                    if current.isActive, let offset = ResearchCodebookController.shared.pendingJump,
                       let turn = turns.last(where: { ($0.startMs ?? Int.max) <= offset }) {
                        setFollowing(false)
                        scrollAnchor.clear()
                        proxy.scrollTo(turn.id, anchor: .center)
                        ResearchCodebookController.shared.pendingJump = nil
                    } else if current.isActive, following {
                        scrollToLatest(proxy)
                    } else if current.isActive, !following {
                        scrollAnchor.restoreAfterLayout()
                    }
                }

                if !following {
                    JumpToLatestButton {
                        setFollowing(true)
                        scrollAnchor.clear()
                        scrollToLatest(proxy)
                    }
                    .padding(.bottom, House.Spacing.sm)
                }
            }
        }
    }

    private func scrollToLatest(_ proxy: ScrollViewProxy) {
        if let last = turns.last { proxy.scrollTo(last.id, anchor: .bottom) }
    }
}

/// Holds a browsing reader's distance from the top of the AppKit scroll
/// document in O(1) without SwiftUI scroll-position bindings or per-row
/// geometry observers (which caused a 100% CPU layout feedback loop).
@MainActor
private final class TranscriptScrollAnchor {
    weak var scrollView: NSScrollView?
    private var topOffset: CGFloat?
    private var isRestoring = false

    func recordFromUserScroll() {
        guard !isRestoring, let scrollView, let document = scrollView.documentView else { return }
        let visible = scrollView.documentVisibleRect
        guard visible.height > 0 else { return }
        topOffset = document.isFlipped ? visible.minY : (document.bounds.maxY - visible.maxY)
    }

    func clear() {
        topOffset = nil
    }

    func restoreAfterLayout() {
        guard topOffset != nil else { return }
        RunLoop.main.perform { [weak self] in
            MainActor.assumeIsolated { self?.restoreNow() }
        }
    }

    func restoreNow() {
        guard !isRestoring, let topOffset, let scrollView, let document = scrollView.documentView else { return }
        let clip = scrollView.contentView
        let visibleHeight = clip.bounds.height
        guard visibleHeight > 0 else { return }
        let maxY = max(0, document.bounds.height - visibleHeight)
        let targetY = document.isFlipped
            ? min(max(0, topOffset), maxY)
            : min(max(0, document.bounds.maxY - visibleHeight - topOffset), maxY)
        guard abs(clip.bounds.origin.y - targetY) > 0.5 else { return }
        isRestoring = true
        clip.scroll(to: NSPoint(x: clip.bounds.origin.x, y: targetY))
        scrollView.reflectScrolledClipView(clip)
        isRestoring = false
    }
}

/// Observe the existing SwiftUI scroll view through its AppKit seam. This
/// keeps user scroll intent distinct from content growth on macOS 14 too.
extension View {
    func trackReaderFollowing(_ following: Binding<Bool>) -> some View {
        background(TranscriptScrollTracking(following: following, isActive: true, anchor: nil))
    }
}

private struct TranscriptScrollTracking: NSViewRepresentable {
    @Binding var following: Bool
    let isActive: Bool
    let anchor: TranscriptScrollAnchor?

    func makeNSView(context: Context) -> TranscriptScrollTrackingView {
        TranscriptScrollTrackingView()
    }

    func updateNSView(_ view: TranscriptScrollTrackingView, context: Context) {
        view.isActive = isActive
        view.isFollowing = following
        view.anchor = anchor
        view.onFollowingChange = { value in
            if following != value { following = value }
        }
        view.connectIfNeeded()
    }

    static func dismantleNSView(_ view: TranscriptScrollTrackingView, coordinator: ()) {
        view.disconnect()
    }
}

private final class TranscriptScrollTrackingView: NSView {
    var isActive = true
    var isFollowing = true
    var anchor: TranscriptScrollAnchor? {
        didSet { anchor?.scrollView = scrollView }
    }
    var onFollowingChange: ((Bool) -> Void)?
    private weak var scrollView: NSScrollView?
    private var userScrolling = false

    override func viewDidMoveToSuperview() {
        super.viewDidMoveToSuperview()
        if superview == nil { disconnect() } else { connectIfNeeded() }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil { disconnect() } else { connectIfNeeded() }
    }

    override func layout() {
        super.layout()
        connectIfNeeded()
    }

    func connectIfNeeded() {
        guard let enclosing = enclosingScrollView else {
            DispatchQueue.main.async { [weak self] in
                guard let self, self.scrollView == nil, self.superview != nil else { return }
                self.connectIfNeeded()
            }
            return
        }
        guard enclosing !== scrollView else { return }
        disconnect()
        scrollView = enclosing
        anchor?.scrollView = enclosing
        enclosing.contentView.postsBoundsChangedNotifications = true
        let center = NotificationCenter.default
        // AppKit posts these on the main thread during native scrolling.
        center.addObserver(self, selector: #selector(boundsChanged), name: NSView.boundsDidChangeNotification, object: enclosing.contentView)
        center.addObserver(self, selector: #selector(scrollStarted), name: NSScrollView.willStartLiveScrollNotification, object: enclosing)
        center.addObserver(self, selector: #selector(scrollChanged), name: NSScrollView.didLiveScrollNotification, object: enclosing)
        center.addObserver(self, selector: #selector(scrollEnded), name: NSScrollView.didEndLiveScrollNotification, object: enclosing)
    }

    func disconnect() {
        NotificationCenter.default.removeObserver(self)
        scrollView = nil
        userScrolling = false
    }

    @objc private func scrollStarted(_ notification: Notification) { userScrolling = true }

    @objc private func scrollChanged(_ notification: Notification) { reportScroll(userDriven: userScrolling) }

    @objc private func scrollEnded(_ notification: Notification) {
        reportScroll(userDriven: userScrolling)
        userScrolling = false
    }

    @objc private func boundsChanged(_ notification: Notification) {
        if userScrolling {
            reportScroll(userDriven: true)
        } else if isActive, !isFollowing {
            // SwiftUI's ScrollView can reset the clip origin during a LazyVStack
            // update; snap it back to the reader's top offset without mutating
            // any SwiftUI state.
            anchor?.restoreNow()
        }
    }

    private func reportScroll(userDriven: Bool) {
        guard isActive, userDriven, let scrollView, let document = scrollView.documentView else { return }
        let visible = scrollView.documentVisibleRect
        guard visible.height > 0 else { return }
        let atBottom = document.isFlipped
            ? visible.maxY >= document.bounds.maxY - House.Spacing.xl
            : visible.minY <= document.bounds.minY + House.Spacing.xl
        if atBottom {
            anchor?.clear()
        } else {
            anchor?.recordFromUserScroll()
        }
        onFollowingChange?(atBottom)
    }
}

private struct JumpToLatestButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: House.Spacing.xxs) {
                Image(systemName: "arrow.down")
                    .font(House.TypeToken.caption.weight(.semibold))
                Text("Jump to live")
                    .font(House.TypeToken.meta)
            }
            .foregroundStyle(House.ColorToken.textPrimary)
            .padding(.horizontal, House.Spacing.sm)
            .frame(height: House.Control.chip)
            .background(Capsule().fill(House.ColorToken.surfaceRaised))
            .overlay(Capsule().strokeBorder(House.ColorToken.stroke, lineWidth: House.hairline))
            .houseShadow(House.Shadow.card)
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .help("Scroll to the latest line and keep following")
        .accessibilityLabel("Jump to live")
        .accessibilityIdentifier("rti-transcript-jump-latest")
        .background(AppKitIdentifier("rti-transcript-jump-latest"))
    }
}

/// Render tests cannot see SwiftUI identifiers, so this names the control's frame in AppKit.
private struct AppKitIdentifier: NSViewRepresentable {
    let identifier: String

    init(_ identifier: String) { self.identifier = identifier }

    func makeNSView(context: Context) -> NSView {
        let view = PassThroughView()
        view.identifier = NSUserInterfaceItemIdentifier(identifier)
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {}

    private final class PassThroughView: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

// MARK: - One turn

/// One turn: the name in the speaker's colour with the time on the right,
/// then the text across the reading width. Everyone, the mic wearer too,
/// reads down one left edge, so the eye never jumps sides. A note: a glyph
/// label and secondary ink.
private struct TranscriptRunView: View, Equatable {
    let turn: LiveTranscriptPresentation.Turn

    private var isNote: Bool { turn.isNote }

    var body: some View {
        VStack(alignment: .leading, spacing: House.Spacing.xxs) {
            // Interim text the pipeline did not attribute has no label.
            if isNote && turn.text.hasPrefix("/") {
                Divider()
                Text(String(turn.text.dropFirst()))
                    .font(House.TypeToken.label)
                    .accessibilityAddTraits(.isHeader)
            } else {
                // A continuation block of a long turn carries no label.
                if !turn.speakerId.isEmpty, !turn.isContinuation { header }
                texts
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var header: some View {
        HStack(spacing: House.Spacing.xs) {
            if isNote {
                Image(systemName: "note.text")
                    .font(House.TypeToken.caption)
                    .foregroundStyle(House.ColorToken.textTertiary)
                    .accessibilityHidden(true)
                Text(turn.speakerLabel)
                    .font(House.TypeToken.label)
                    .foregroundStyle(House.ColorToken.textSecondary)
            } else {
                SpeakerNameControl(speakerId: turn.speakerId, label: turn.speakerLabel,
                                   color: SpeakerLabels.chipColor(for: turn.speakerId))
            }
            if let startMs = turn.startMs {
                Text(TimeFormat.elapsedMs(startMs))
                    .font(House.TypeToken.meta)
                    .monospacedDigit()
                    .foregroundStyle(House.ColorToken.textTertiary)
            }
        }
    }

    private var texts: some View {
        VStack(alignment: .leading, spacing: House.Spacing.xxs) {
            // Boundaries come from all visible words. Marking a span final
            // changes only its ink; it cannot introduce a paragraph break.
            VStack(alignment: .leading, spacing: House.Spacing.sm) {
                ForEach(Array(turn.paragraphs.enumerated()), id: \.offset) { _, spans in
                    TranscriptParagraphView(spans: spans, isNote: isNote)
                        .equatable()
                }
            }
            if !turn.translation.isEmpty {
                Text(turn.translation)
                    .font(House.TypeToken.bodySmall)
                    .italic()
                    .lineSpacing(RTIDesign.Font.bodySmallLineSpacing)
                    .foregroundStyle(House.ColorToken.textSecondary)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

private struct TranscriptParagraphView: View, Equatable {
    let spans: [LiveTranscriptPresentation.Span]
    let isNote: Bool

    private var finalInk: Color {
        isNote ? House.ColorToken.textSecondary : House.ColorToken.textPrimary
    }

    var body: some View {
        spans.reduce(Text("")) { text, span in
            text + Text(span.text).foregroundStyle(span.isFinal ? finalInk : House.ColorToken.textTertiary)
        }
        .font(House.TypeToken.body)
        .lineSpacing(House.Spacing.xxs)
        .textSelection(.enabled)
        .fixedSize(horizontal: false, vertical: true)
    }
}

// MARK: - Speaker name

/// The speaker's name in the speaker's colour. Click to name the speaker: with a
/// confirmed calendar meeting, a menu offers its invitees first; otherwise
/// (or from "Type a name…") an inline field takes the name. Return commits to
/// `SpeakerNameStore`, so the live view and the archive both use it; Escape
/// cancels.
private struct SpeakerNameControl: View {
    let speakerId: String
    let label: String
    let color: Color

    private let names = SpeakerNameStore.shared
    @State private var editing = false
    @State private var pickerOpen = false
    @State private var draft = ""
    @FocusState private var fieldFocused: Bool

    var body: some View {
        if editing {
            TextField("Name", text: $draft)
                .textFieldStyle(.plain)
                .font(House.TypeToken.label.weight(.semibold))
                .foregroundStyle(House.ColorToken.textPrimary)
                .frame(width: House.Layout.chatRail - House.Spacing.xxxl)
                .focused($fieldFocused)
                .onSubmit {
                    names.rename(speakerId, to: draft)
                    editing = false
                }
                .onExitCommand { editing = false }
                .onAppear { fieldFocused = true }
        } else {
            // A plain button per row avoids mounting an AppKit Menu/NSPopUpButton
            // (and its AutoLayout constraints) for every turn in LazyVStack.
            Button(action: handleTap) { nameText }
                .buttonStyle(.plain)
                .help("Click to name this speaker")
                .popover(isPresented: $pickerOpen, arrowEdge: .bottom) {
                    SpeakerNamePickerPopover(
                        speakerId: speakerId,
                        onTypeName: {
                            pickerOpen = false
                            startEditing()
                        },
                        onClose: { pickerOpen = false }
                    )
                }
        }
    }

    private func handleTap() {
        let choices = LiveTranscriptPresentation.nameChoices(
            attendees: MeetingContextStore.shared.calendarMeeting?.attendees ?? [],
            names: names.names,
            for: speakerId
        )
        let showGuideRole = GuideSessionController.shared.isActive && speakerId.hasPrefix("remote_")
        if choices.isEmpty && !showGuideRole {
            startEditing()
        } else {
            pickerOpen = true
        }
    }

    private var readerLabel: String {
        let leg = SpeakerEvidence.leg(for: speakerId)
        if let name = names.names[speakerId], !name.isEmpty { return name + " · " + leg }
        if label == "Them" || speakerId == "self" || speakerId == "remote" { return leg }
        return leg + " · " + label + " (unverified)"
    }

    private var nameText: some View {
        Text(readerLabel)
            .font(House.TypeToken.label.weight(.semibold))
            .foregroundStyle(color)
            .lineLimit(1)
            .truncationMode(.tail)
            .fixedSize(horizontal: true, vertical: false)
            .contentShape(Rectangle())
    }

    private func startEditing() {
        draft = names.name(for: speakerId) ?? ""
        editing = true
    }
}

private struct SpeakerNamePickerPopover: View {
    let speakerId: String
    let onTypeName: () -> Void
    let onClose: () -> Void

    private let names = SpeakerNameStore.shared
    private let meeting = MeetingContextStore.shared
    private let guide = GuideSessionController.shared

    var body: some View {
        let choices = LiveTranscriptPresentation.nameChoices(
            attendees: meeting.calendarMeeting?.attendees ?? [],
            names: names.names,
            for: speakerId
        )
        let showGuideRole = guide.isActive && speakerId.hasPrefix("remote_")
        VStack(alignment: .leading, spacing: House.Spacing.xxs) {
            ForEach(choices, id: \.self) { name in
                popoverRow(name) {
                    names.rename(speakerId, to: name)
                    onClose()
                }
            }
            if !choices.isEmpty { HouseDivider() }
            if showGuideRole {
                GuideSpeakerMenu(
                    roster: guide.roster,
                    assignment: names.guideAssignments[speakerId] ?? GuideSpeakerAssignment(),
                    select: {
                        names.assign($0, to: speakerId)
                        onClose()
                    }
                )
                HouseDivider()
            }
            popoverRow("Type a name…", action: onTypeName)
            if names.name(for: speakerId) != nil {
                popoverRow("Clear name") {
                    names.rename(speakerId, to: "")
                    onClose()
                }
            }
        }
        .padding(House.Spacing.xs)
        .frame(minWidth: 180)
    }

    private func popoverRow(_ title: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(House.TypeToken.bodySmall)
                .foregroundStyle(House.ColorToken.textPrimary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, House.Spacing.xs)
                .padding(.vertical, House.Spacing.xxs)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
