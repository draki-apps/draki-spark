@bdd_core_search @linux @macos @windows
Feature: Core search, calculator, and utility previews
  Spark ranks installed applications ahead of workspace files, morphs web
  trigger pills, evaluates live Numbat expressions, and renders rich utility
  previews directly inside the launcher window.

  Scenario: App priority beats files and web triggers morph pills
    Given a fixture with desktop apps and workspace files
    When I launch Spark
    And I search for "Terminal"
    Then the first launcher result is "Terminal"
    And the launcher shows text "terminal-notes.md"
    When I search for "gg rust"
    Then the trigger pill shows "Google"
    And the launcher shows text "rust"
    When I search for "ddg privacy"
    Then the trigger pill shows "DuckDuckGo"
    And the launcher shows text "privacy"

  Scenario: Calculator evaluates arithmetic, units, and hex literals in real time
    Given a clean Spark fixture
    When I launch Spark
    And I search for "2^10 + 18"
    Then the launcher shows text "1042"
    When I search for "100 km to miles"
    Then the launcher shows text "62.137"
    When I search for "0xff"
    Then the launcher shows text "255"

  Scenario: Color, Hash, Case, Emoji, JWT, and QR render in-window previews
    Given a clean Spark fixture
    When I launch Spark
    And I search for "color #38bdf8"
    Then the launcher shows node "spark-color-swatch"
    And the launcher shows text "#38BDF8"
    When I search for "hash hello"
    Then the launcher shows text "2cf24dba"
    When I search for "case hello_world"
    Then the launcher shows text "helloWorld"
    And the launcher shows text "HelloWorld"
    When I search for "em rocket"
    Then the launcher shows text "🚀"
    When I search for "jwt eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkFkYSJ9.sig"
    Then the launcher shows text "HS256"
    And the launcher shows text "1234567890"
    When I search for "qr https://draki.dev"
    Then the launcher shows text "QR Code · draki.dev"
    When I activate the selected launcher item
    Then the preview pane renders an in-window image with no extra popup window
