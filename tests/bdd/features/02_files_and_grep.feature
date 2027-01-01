@bdd_files_and_grep @linux @macos @windows
Feature: File browsing, live grep, and clipboard history
  Spark browses local directories with split previews and file buffering,
  searches code with Live Grep toggles and a directory Tab ring, and filters
  seeded clipboard history deterministically.

  Scenario: Directory browsing, split preview, and file buffer staging
    Given a browseable workspace with a docs folder and source files
    When I launch Spark
    And I browse the scenario workspace directory
    Then the first launcher result is "docs"
    And the directory preview lists "guide.md"
    And path actions are visible in the footer
    When I select the next launcher item
    Then the launcher shows node "spark-code-preview"
    When I stage the selected file into the file buffer
    Then the buffer pill shows "1 buffered"
    When I search for "buf "
    Then the launcher shows text "alpha.rs"

  Scenario: Live Grep path pill, instant toggles, highlighted preview, and Tab ring
    Given a Live Grep workspace with mixed-case Rust needles
    When I launch Spark
    And I search for "rg "
    Then the context path pill contains "work"
    When I search for "rg AlphaNeedle"
    Then the grep preview highlights "AlphaNeedle"
    And the launcher displays 2 results
    When I toggle Live Grep flag 0
    Then the launcher displays 1 results
    When I cycle the Tab ring forward
    Then the trigger pill shows "Files"
    When I cycle the Tab ring backward
    Then the trigger pill shows "Live Grep"

  Scenario: Clipboard history search displays seeded clips deterministically
    Given a fixture with seeded clipboard entries:
      | entry                   |
      | deploy-token-alpha-42   |
      | quarterly-roadmap-notes |
    When I launch Spark
    And I search for "cb "
    Then the launcher shows text "deploy-token-alpha-42"
    And the launcher shows text "quarterly-roadmap-notes"
    When I search for "cb roadmap"
    Then the launcher shows text "quarterly-roadmap-notes"
    And the launcher hides text "deploy-token-alpha-42"
