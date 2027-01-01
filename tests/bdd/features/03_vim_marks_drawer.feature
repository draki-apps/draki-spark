@bdd_vim_marks_drawer @linux @macos @windows
Feature: Vim Normal mode, global single-letter marks, and Action Drawer
  Spark provides Vim Normal mode with Leap badges, Harpoon-style single-letter
  marks pinned to query-bar chips and apostrophe jump, and a filterable
  CmdOrCtrl+K Action Drawer.

  Scenario: Vim Normal mode navigation, directory h/l drill-down, and right-pane leap
    Given a Vim-enabled workspace with a nested folder and source file
    When I launch Spark
    And I browse the scenario workspace directory
    And I enter Vim Normal mode
    Then Vim Normal mode shows Leap badges without duplicate Option-digit badges
    And the first launcher result is "sub_alpha"
    And the directory preview lists "nested.txt"
    When I press Normal key "j"
    Then the launcher shows node "spark-code-preview"
    When I press Normal key "k"
    Then the directory preview lists "nested.txt"
    When I press Normal key "l"
    Then the first launcher result is "nested.txt"
    And the launcher hides text "beta.rs"
    When I press Normal key "h"
    Then the first launcher result is "sub_alpha"
    And the launcher shows text "beta.rs"
    When I press Normal key "t"
    Then the first launcher result is "nested.txt"
    And the launcher shows node "spark-code-preview"

  Scenario: Global single-letter marks pin, stacked query-bar chips, and apostrophe jump
    Given a Vim-enabled workspace with a seeded mark on slot "a"
    When I launch Spark
    Then the query bar displays mark chips "a"
    When I browse the scenario workspace directory
    And I pin the selected item to mark slot "w"
    Then the launcher shows text "Pinned"
    When I clear the launcher query
    Then the query bar displays mark chips "a,w"
    When I enter Vim Normal mode
    And I press Normal key "'"
    Then the launcher shows node "spark-mark-mode"
    And the launcher shows text "AlphaDir"
    And the launcher shows text "work_sub"
    When I press Normal key "w"
    Then the launcher shows text "sub_marker.txt"
    When I search for "mk alpha"
    Then the launcher shows text "AlphaDir"
    When I clear the launcher query
    And I click mark chip "a"
    Then the launcher shows text "alpha_marker.txt"

  Scenario: Action drawer opens via CmdOrCtrl+K with filtering and Vim navigation
    Given a Vim-enabled workspace with a nested folder and source file
    When I launch Spark
    And I browse the scenario workspace directory
    And I enter Vim Normal mode
    And I open the action drawer with the keyboard shortcut
    Then the action drawer is open
    When I enter Vim Normal mode inside the action drawer
    And I move down and up inside the action drawer
    When I filter the action drawer by "Copy"
    Then the action drawer lists an action containing "Copy"
    When I enter Vim Normal mode inside the action drawer
    And I press Escape inside the action drawer
    Then the action drawer is closed while the launcher remains open
