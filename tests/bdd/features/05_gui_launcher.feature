@bdd_gui_launcher @linux @macos @windows
Feature: GPUI launcher
  The desktop window is the compiled spark binary, recorded through Draki DevTools.

  Scenario: Launcher morphs the Google and DuckDuckGo pills
    When the Spark launcher is on screen
    And the user types "gg rust" into the launcher
    Then the launcher shows the "Google" pill
    And the launcher shows text "Search Google for rust"
    When the user types "ddg privacy" into the launcher
    Then the launcher shows the "DuckDuckGo" pill
    And the launcher shows text "Search DuckDuckGo for privacy"

  Scenario: Launcher switches to AI chat and file browsing
    When the Spark launcher is on screen
    And the user types "gpt @grok hello" into the launcher
    Then the launcher shows the "AI Chat" pill
    And the launcher shows text "Grok"
    When the user types "/" into the launcher
    Then the launcher shows the "Files" pill
    And the path preview offers Reveal and Copy Path

  Scenario: Launcher settings toggles theme and a plugin then closes
    When the Spark launcher is on screen
    And the user opens launcher settings
    Then the launcher shows text "Settings"
    When the user chooses the light theme and the dark theme
    And the user opens settings tab "spark-tab-plugins"
    And the user toggles the "Calculator & Units" plugin off and on
    And the user presses Escape
    Then launcher settings are closed
