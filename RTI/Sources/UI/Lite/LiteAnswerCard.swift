import HouseDesign
import RTICore
import SwiftUI

/// RTI Lite's docked right-hand panel: full-height Chat and (when Auto or a
/// guide applies) Live help side by side with the transcript. Nothing floats
/// over the transcript or shifts its scroll margins.
struct LiteSidePanel: View {
    @Binding var selectedTab: LiteSideTab
    let helpApplies: Bool
    let callType: CallType
    let autoOn: Bool
    var isActive: Bool = true

    private let llm = LLMController.shared

    private var effectiveTab: LiteSideTab {
        helpApplies ? selectedTab : .chat
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            HouseDivider()
            if effectiveTab == .help {
                LiveAssistRailHost(callType: callType, autoOn: autoOn)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                chatPane
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(House.ColorToken.surface)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(effectiveTab.rawValue)
        .accessibilityIdentifier("rti-lite-side-panel")
    }

    private var header: some View {
        HStack(spacing: House.Spacing.xs) {
            if helpApplies {
                HStack(spacing: House.Spacing.xxs) {
                    tabButton(.help)
                    tabButton(.chat)
                }
            } else {
                Text("Chat")
                    .font(House.TypeToken.label)
                    .foregroundStyle(House.ColorToken.textPrimary)
            }
            Spacer(minLength: 0)
            if effectiveTab == .chat, llm.streaming {
                Text("Answering…")
                    .font(House.TypeToken.meta)
                    .foregroundStyle(House.ColorToken.accent)
            }
        }
        .padding(.horizontal, House.Spacing.md)
        .frame(height: House.Control.row)
    }

    private func tabButton(_ tab: LiteSideTab) -> some View {
        let selected = effectiveTab == tab
        return Button {
            selectedTab = tab
        } label: {
            Text(tab.rawValue)
                .font(House.TypeToken.meta.weight(selected ? .semibold : .regular))
                .foregroundStyle(selected ? House.ColorToken.textPrimary : House.ColorToken.textSecondary)
                .padding(.horizontal, House.Spacing.sm)
                .frame(height: House.Control.chip)
                .background(
                    RoundedRectangle(cornerRadius: House.Radius.sm, style: .continuous)
                        .fill(selected ? House.ColorToken.selectionFill : Color.clear)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(tab == .chat ? "rti-lite-tab-chat" : "rti-lite-tab-help")
    }

    private var chatPane: some View {
        VStack(spacing: 0) {
            ResponseView(
                entries: llm.entries,
                streaming: llm.streaming,
                error: llm.lastError,
                errorIsAuth: llm.lastErrorIsAuth
            )
            .padding(.horizontal, House.Spacing.md)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)

            AssistantInputView(availableHeight: LiteLayout.askBarRoom)
                .disabled(!isActive)
                .padding(House.Spacing.xs)
        }
        .accessibilityIdentifier("rti-lite-chat")
    }
}
