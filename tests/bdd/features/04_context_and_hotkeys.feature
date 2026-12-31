@bdd_context_and_hotkeys
Feature: Context ranking and hotkeys
  Hotkey files and empty-state ranking come from the real setup manager and engine.

  Scenario: Default hotkey is Alt+Space and the clipboard hotkey is enabled
    When Spark reads hotkey status
    Then the default hotkey is Alt+Space with the platform clipboard hotkey enabled

  Scenario: Custom hotkey and plugin hotkey changes persist across commands
    When Spark sets the hotkey to "Ctrl+Shift+Space"
    And Spark sets plugin "snippets" hotkey to "Alt+S" enabled
    And Spark reads hotkey status
    Then the active hotkey is "Ctrl+Shift+Space" and onboarding is finished
    And plugin "snippets" hotkey is "Alt+S" and enabled

  Scenario: Focused empty state promotes clipboard and snippets with no snippet I/O
    When Spark searches the focused empty state from "Notes"
    Then row 1 is "Clipboard History" with badge "→ Paste"
    And row 2 is "Snippets"
    And the status hint is "Text input focused · Press → or ↵ for Clipboard History"
    And config file "snippets.json" does not exist

  Scenario: Unfocused empty state leads with AI, web search, and file browsing
    When Spark searches the unfocused empty state
    Then row 1 is "AI Chat"
    And row 2 is "Web Search"
    And row 3 is "Browse Files"
    And the status hint counts the quick actions

  Scenario: Activation latching boosts a repeated emoji choice
    When Spark searches for "em smile"
    And Spark latches the last result for query "em smile"
    And Spark searches for "em smile"
    Then the first result is the latched choice

  Scenario: Spotlight plist parsing reports conflicts without touching macOS settings
    When Spark inspects spotlight fixture "disabled-with-input-conflict"
    Then spotlight enabled is "false" and input source conflict is "true"
    When Spark inspects spotlight fixture "control-space-not-conflict"
    Then spotlight enabled is "false" and input source conflict is "false"
