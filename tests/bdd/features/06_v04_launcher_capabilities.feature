@linux @macos @windows
Feature: v0.4 stacked context switcher, cross-OS preview/drawer shortcuts, rich non-file previews, and zh-CN localization
  Spark v0.4 layers directory context tools into a stacked Tab/Shift+Tab switcher
  with clickable sibling pills, toggles the Action Drawer and Split Preview via
  CmdOrCtrl+K and CmdOrCtrl+P with tiered Escape dismissal, renders rich non-file
  detail previews with universal close controls, and switches external zh-CN
  catalogs without raw translation keys.

  @bdd_files_and_grep
  Scenario: Stacked context tool switcher cycles via Tab and Shift+Tab and switches on pill click
    Given a directory ring workspace with Cargo manifest and Rust sources
    When I launch Spark
    And I browse the scenario workspace directory
    Then the stacked context switcher lists tools "Files, Live Grep, Package Registry"
    And the active stacked context tool is "Files"
    When I cycle the Tab ring forward
    Then the active stacked context tool is "Live Grep"
    When I cycle the Tab ring backward
    Then the active stacked context tool is "Files"
    When I click context tool pill "Package Registry"
    Then the active stacked context tool is "Package Registry"
    And the launcher shows text "Cargo.toml has no registry dependencies"
    When I click the context tool cycle button
    Then the active stacked context tool is "Files"

  @bdd_vim_marks_drawer
  Scenario: Cross-OS CmdOrCtrl+K action drawer and CmdOrCtrl+P split preview dismiss via tiered Escape
    Given a non-Vim fixture with seeded clipboard and workspace notes
    When I launch Spark
    Then the launcher hides node "spark-vim-mode"
    When I search for "cb "
    Then the launcher shows text "fn deploy_gate()"
    And the launcher hides node "spark-preview-pane"
    When I toggle the split preview with the keyboard shortcut
    Then the launcher shows node "spark-preview-pane"
    When I toggle the split preview with the keyboard shortcut
    Then the launcher hides node "spark-preview-pane"
    When I toggle the split preview with the keyboard shortcut
    And I toggle the action drawer with the keyboard shortcut
    Then the action drawer is open
    When I toggle the action drawer with the keyboard shortcut
    Then the action drawer is closed while the split preview remains open
    When I toggle the action drawer with the keyboard shortcut
    Then the action drawer is open
    When I press Escape in the launcher
    Then the action drawer is closed while the split preview remains open
    When I press Escape in the launcher
    Then the split preview is closed while the active trigger remains open
    When I press Escape in the launcher
    Then the active trigger is cleared while the launcher remains open

  @bdd_core_search
  Scenario: Rich non-file split preview renders clipboard and snippet details and closes universally
    Given a fixture with multiline clipboard and template snippet previews
    When I launch Spark
    And I search for "cb "
    And I open the split preview from the footer button
    Then the rich detail preview shows body text "v0.4 rich preview"
    And the rich detail preview shows stat "lines"
    When I close the split preview via the preview header button
    Then the launcher hides node "spark-preview-pane"
    And the launcher shows text "fn deploy_check()"
    When I search for "snip release"
    Then the launcher shows text "Release Checklist"
    When I open the split preview from the footer button
    Then the rich detail preview shows body text "Verify cross-OS BDD"
    And the rich detail preview shows body text "Ship artifact"
    When I close the split preview via the footer close button
    Then the launcher hides node "spark-preview-pane"
    And the launcher shows text "Release Checklist"
    When I search for "jwt eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkFkYSJ9.sig"
    Then the launcher shows node "spark-rich-text-preview"
    When I close the split preview via the preview header button
    Then the launcher hides node "spark-preview-pane"

  @bdd_settings_and_sync
  Scenario: External zh-CN localization switches across Settings tabs and launcher without raw keys
    Given a fixture with Settings plugins, permissions, marks, snippets, and quicklinks
    When I launch Spark
    And I open the Settings window
    And I switch Settings language to "zh-CN"
    Then preference "locale" is persisted as "zh-CN"
    And the Settings window shows text "外观"
    And the Settings window shows text "开机自启"
    And no visible UI window contains broken i18n keys
    When I open Settings tab "hotkeys"
    Then the Settings window shows text "启动器快捷键"
    And no visible UI window contains broken i18n keys
    When I open Settings tab "plugins"
    Then the Settings window shows text "核心"
    And no visible UI window contains broken i18n keys
    When I open Settings tab "snippets"
    Then the Settings window shows text "新建片段"
    And no visible UI window contains broken i18n keys
    When I open Settings tab "quicklinks"
    Then the Settings window shows text "新建快速链接"
    And no visible UI window contains broken i18n keys
    When I open Settings tab "marks"
    Then the Settings window shows text "全局单字母标记"
    And no visible UI window contains broken i18n keys
    When I open Settings tab "sync"
    Then the Settings window shows text "WebDAV 配置同步"
    And no visible UI window contains broken i18n keys
    When I open Settings tab "help"
    Then the Settings window shows text "46 篇文档"
    And the Settings window shows text "内置功能"
    And no visible UI window contains broken i18n keys
    When I close Settings via Escape
    Then the Settings window is closed and the launcher is ready
    And the launcher shows text "操作"
    When I search for "gg rust"
    Then the trigger pill shows "谷歌"
    And no visible UI window contains broken i18n keys
