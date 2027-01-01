@bdd_plugins_mocked_io @linux @macos @windows
Feature: WASM plugins with deterministic mocked I/O across all operating systems
  DevOps, browser, snippet, quicklink, OS system, and Accessibility plugins run
  deterministically against fixture stubs and permission states on Linux, macOS,
  and Windows.

  Scenario: DevOps plugins run deterministically against exec stubs
    Given a fixture with DevOps exec stubs and isolated kubeconfig
    When I launch Spark
    And I search for "dk "
    Then the launcher shows text "api-gateway"
    And the launcher shows text "postgres-db"
    When I search for "k8s "
    Then the launcher shows text "checkout-api-7f9b"
    When I search for "top "
    Then launcher result "worker-cpu-hot" appears before "cache-mem-heavy"
    When I cycle the Tab ring forward
    Then launcher result "cache-mem-heavy" appears before "worker-cpu-hot"
    When I search for "port "
    Then the launcher shows text "3000"
    And the launcher shows text "node-dev"

  Scenario: Browser tabs, Web Clipper, Snippets, and Quicklinks work with fixtures
    Given a fixture with browser tabs, snippets, and quicklinks
    When I launch Spark
    And I search for "tab "
    Then the launcher shows text "Draki Docs"
    And the launcher shows text "Active"
    When I search for "clip "
    Then the launcher shows text "Draki Docs"
    And the launcher shows text "Removed utm_source"
    When I search for "doc serde"
    Then the launcher shows text "https://docs.rs/serde"
    When I search for "snip welcome"
    Then the launcher shows text "Welcome Greeting"
    When I activate the selected launcher item
    And I fill snippet field 0 with "Ada"
    Then the snippet preview shows "Hello Ada, welcome to Spark!"

  Scenario: OS System live inline toggles and AX Window Switcher, Manager, and Menu Bar work cross-platform
    Given a macOS fixture with OS System stubs and granted Accessibility
    When I launch Spark
    And I search for "sys "
    Then the launcher shows text "Dark Mode"
    And the launcher shows node "spark-inline-toggle"
    When I click the inline toggle for "Dark Mode"
    Then the launcher shows text "Dark Mode on"
    When I search for "win "
    Then the launcher shows text "draki-spark — Code"
    And the launcher shows text "Terminal — zsh"
    When I search for "wm left"
    Then the launcher shows text "Left Half"
    When I search for "menu "
    Then the launcher shows text "Save All"
    And the launcher shows text "Command Palette"

  Scenario: Missing OS permission shows pre-flight guidance card before waking plugin
    Given a macOS fixture with missing Accessibility permission
    When I launch Spark
    And I search for "wm "
    Then the launcher shows text "Accessibility"
    And the launcher hides text "Left Half"
