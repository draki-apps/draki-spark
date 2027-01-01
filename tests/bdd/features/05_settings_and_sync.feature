@bdd_settings_and_sync @linux @macos @windows
Feature: Borderless CSD Settings, live i18n, management tabs, and WebDAV sync
  The multi-window Settings surface switches theme, live bilingual i18n, and
  Vim mode, manages plugins, permissions, marks, snippets, and quicklinks, and
  round-trips encrypted-safe WebDAV config sync against an ephemeral mock server.

  Scenario: Borderless CSD Settings toggles theme, live bilingual i18n, and Vim mode
    Given a clean Spark fixture
    When I launch Spark
    Then the launcher shows node "spark-vim-mode"
    When I open the Settings window
    And I switch Settings theme to "light"
    Then preference "theme" is persisted as "light"
    When I switch Settings theme to "dark"
    Then preference "theme" is persisted as "dark"
    When I switch Settings language to "zh-CN"
    Then the Settings window shows text "外观"
    And the launcher shows text "操作"
    When I switch Settings language to "en"
    Then the Settings window shows text "Appearance"
    And the launcher shows text "Actions"
    When I toggle Vim mode in Settings
    And I close Settings via Escape
    Then the Settings window is closed and the launcher is ready
    And the launcher hides node "spark-vim-mode"

  Scenario: Settings manages Plugins, Permissions, Marks, Snippets, and Quicklinks
    Given a fixture with Settings plugins, permissions, marks, snippets, and quicklinks
    When I launch Spark
    And I open the Settings window
    And I open Settings tab "plugins"
    Then the Settings window shows text "exec"
    When I toggle plugin "Calculator & Units" OFF and back ON
    And I open Settings tab "permissions"
    Then Settings permission "Accessibility" has status "granted"
    And Settings permission "Screen Recording" has status "missing"
    When I open Settings tab "marks"
    Then Settings marks list shows slots "a,b"
    When I delete mark slot "a" in Settings
    Then Settings marks list shows slots "b"
    When I open Settings tab "snippets"
    Then the Settings window shows text "Daily Standup"
    When I open Settings tab "quicklinks"
    Then the Settings window shows text "Crates IO"

  Scenario: Settings WebDAV push and pull sync round-trips against local MockHttpServer
    Given a local WebDAV mock server with user "alice" and password "s3cr3t-pw"
    When I launch Spark
    And I open the Settings window
    And I configure WebDAV sync in Settings
    And I push WebDAV config
    Then the mock WebDAV server receives a config PUT
    And the Settings window shows text "Pushed"
    When I pull WebDAV config
    Then the Settings window shows text "Pulled"
    And the WebDAV password never appears in any visible UI text
