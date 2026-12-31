@bdd_files_and_clipboard
Feature: Files and clipboard history
  Directory browsing and clipboard history use the real filesystem and SQLite store.

  Scenario: Live path browsing lists directories first with tab autocomplete and path actions
    Given a Spark browse fixture
    When Spark browses that fixture
    Then browse results list directories before files
    And the directory "AlphaDir" autocompletes with a trailing slash and offers reveal and copy path

  Scenario: Previewing a folder lists child entries and previewing a code file produces syntax-highlighted markdown
    Given a Spark browse fixture
    When Spark previews fixture entry "AlphaDir"
    Then directory preview lists "SubFolder" before "child.rs"
    When Spark previews fixture entry "sample.rs"
    Then code preview uses language "rust" and contains "println!"

  Scenario: Clipboard history records, deduplicates, and searches through cb
    When Spark records clipboard text "spark-clip-one"
    Then the clipboard clip was recorded
    When Spark records clipboard text "spark-clip-one"
    Then the clipboard clip was recorded
    When Spark records clipboard text "spark-clip-two"
    Then the clipboard clip was recorded
    Then clipboard history for "cb spark-clip" starts with "spark-clip-two" then "spark-clip-one"
    And clipboard history for "cb spark-clip-one" has 1 rows

  Scenario: Clipboard skips blank clips and password managers
    When Spark records clipboard text "   "
    Then the clipboard clip was skipped
    When Spark records clipboard text "secret-body" from "1Password"
    Then the clipboard clip was skipped
    When Spark records clipboard text "secret-body" from "Bitwarden"
    Then the clipboard clip was skipped
    And clipboard history for "cb secret-body" has 0 rows

  Scenario: Pinning a clip sorts it first even after newer clips
    When Spark records clipboard text "pinned-clip"
    And Spark records clipboard text "newer-clip"
    And Spark pins the clipboard result "pinned-clip"
    And Spark records clipboard text "newest-clip"
    And Spark searches for "cb"
    Then the first clipboard result is pinned "pinned-clip"
