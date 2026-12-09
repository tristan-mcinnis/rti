import RTICore
import XCTest

/// Pins the single `AssistantAction` catalogue that the ✦ menu, command palette,
/// global hotkeys, and ⌘⏎ remap all project from. Before this, the same action
/// was described in four separate registries that drifted; these assertions are
/// the guard that the one catalogue stays coherent.
final class AssistantActionTests: XCTestCase {

    func test_catalogue_idsAreUniqueAndExpected() {
        let ids = AssistantAction.all.map(\.id)
        XCTAssertEqual(Set(ids).count, ids.count, "ids must be unique")
        XCTAssertEqual(
            Set(ids),
            ["assist", "answerLatest", "sayNext", "followups", "keyTensions", "probe", "themes", "saidVsDone", "recap", "quickRecap", "closeLoop"]
        )
    }

    func test_byID_resolvesAndMissesCleanly() {
        XCTAssertEqual(AssistantAction.byID("recap")?.label, "Recap")
        XCTAssertNil(AssistantAction.byID("nope"))
    }

    func test_everyAction_hasNonEmptyLabelPaletteTitleSymbol() {
        for a in AssistantAction.all {
            XCTAssertFalse(a.label.isEmpty, "\(a.id) label")
            XCTAssertFalse(a.paletteTitle.isEmpty, "\(a.id) paletteTitle")
            XCTAssertFalse(a.symbol.isEmpty, "\(a.id) symbol")
        }
    }

    func test_hotkeyDisplays_matchTheKnownBindings() {
        let expected: [String: String] = [
            "sayNext": "⌘⌥S", "followups": "⌘⌥F", "keyTensions": "⌘⌥T",
            "probe": "⌘⌥U", "themes": "⌘⌥E", "recap": "⌘⌥R",
            "answerLatest": "⌘⌥Q",
        ]
        for (id, hint) in expected {
            XCTAssertEqual(AssistantAction.byID(id)?.hotkey?.display, hint, "hotkey for \(id)")
        }
        XCTAssertNil(AssistantAction.byID("assist")?.hotkey, "assist has no standalone hotkey")
        XCTAssertNil(AssistantAction.byID("quickRecap")?.hotkey, "quick recap rides the ⌘⏎ primary bind")
    }

    func test_quickRecap_isTheShippedPrimaryAction() {
        // The default ⌘⏎ binding is Quick recap (5 minutes, brief), not Assist.
        let quick = AssistantAction.byID("quickRecap")
        XCTAssertEqual(quick?.label, "Quick recap")
        XCTAssertEqual(quick?.paletteTitle, "Quick Recap (last 5 min)")
        XCTAssertTrue(quick?.primaryEligible ?? false)
    }

    // MARK: - Primary-action migration

    func test_migration_movesOnlyTheOldShippedDefaults() {
        let quick = PrimaryActionMigration.quickRecapID
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: nil, alreadyMigrated: false), quick)
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: "assist", alreadyMigrated: false), quick)
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: "answerLatest", alreadyMigrated: false), quick)
        // An explicit choice of anything else is kept.
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: "recap", alreadyMigrated: false), "recap")
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: "summary", alreadyMigrated: false), "summary")
    }

    func test_migration_runsOnceAndNeverRevertsALaterChoice() {
        let quick = PrimaryActionMigration.quickRecapID
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: "assist", alreadyMigrated: true), "assist")
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: "answerLatest", alreadyMigrated: true), "answerLatest")
        XCTAssertEqual(PrimaryActionMigration.resolve(stored: nil, alreadyMigrated: true), quick)
    }

    func test_primaryEligible_preservesOrderAndExcludesMeetingClose() {
        XCTAssertEqual(
            AssistantAction.primaryEligibleActions.map(\.id),
            AssistantAction.all.map(\.id).filter { $0 != "closeLoop" }
        )
        let close = AssistantAction.byID("closeLoop")
        XCTAssertEqual(close?.label, "Close the loop")
        XCTAssertNil(close?.hotkey)
    }

    func test_hotkeyDisplay_includesShiftInConventionalOrder() {
        let hk = ActionHotkey(key: "X", modifiers: [.command, .option, .shift])
        XCTAssertEqual(hk.display, "⌘⌥⇧X")
    }
}
