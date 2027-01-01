@bdd_plugins_and_wasm
Feature: Built-in plugins and WASM components
  Plugin actions run the real built-in registry and the compiled wasm32-wasip2 components.

  Scenario: AI model pinning persists the default model across commands
    When Spark searches for "gpt"
    Then the first result title is "ChatGPT · GPT-5" with badge "Default"
    When Spark searches for "grok"
    Then the first result title is "Grok 4.7"
    When Spark searches for "gpt @claude hello"
    Then the first result title contains "Claude" and "hello"
    And the first result opens a url containing "https://claude.ai/new?q=hello"
    When Spark executes plugin "ai" action "set_default_model" with payload "o3"
    Then the action toast is "Default AI model set to ChatGPT · o3"
    When Spark searches for "gpt"
    Then the first result title is "ChatGPT · o3" with badge "Default"

  Scenario: GitHub repo jump exposes the clone command
    When Spark searches for "gh rust-lang/rust"
    Then a result titled "rust-lang/rust" copies "git clone https://github.com/rust-lang/rust.git"

  Scenario: Emoji, DevTools, and Translate components answer their triggers
    When Spark searches for "em 火箭"
    Then the first result title contains "🚀" and "Rocket"
    When Spark searches for "dev b64 hello"
    Then a result titled "aGVsbG8=" copies "aGVsbG8="
    When Spark searches for "dev uuid"
    Then a devtools result copies a uuid
    When Spark searches for "tr hello"
    Then a result titled "Open in Google Translate" opens a url containing "text=hello"

  Scenario: OS appearance search and snippet placeholder expansion
    When Spark searches for "dark mode"
    Then the Dark Mode control is available on macOS
    When Spark searches for "case hello_world"
    Then a result titled "helloWorld" copies "helloWorld"
    When Spark searches for "snip date"
    Then the Date snippet is expanded
    When Spark executes plugin "snippets" action "expand" with payload "date"
    Then the action copies a calendar date

  Scenario: Disabling a WASM or builtin plugin removes it and does no work
    When Spark disables plugin "ai"
    And Spark searches for "gpt @claude hello"
    Then no result id starts with "ai:"
    And data file "ai/kv.json" does not exist
    When Spark disables plugin "snippets"
    And Spark searches for "snip date"
    Then no result id starts with "snippets:"
    And config file "snippets.json" does not exist
