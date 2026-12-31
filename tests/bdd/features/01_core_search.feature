@bdd_core_search
Feature: Core web search and calculator
  Spark routes keyword triggers through the compiled engine, including percent-encoding,
  Numbat evaluation, empty-result web fallback, and persisted core toggles.

  Scenario: Google and DuckDuckGo triggers percent-encode the query
    When Spark searches for "gg a b&c"
    Then the trigger badge kind is "web_google" with keyword "gg" and accent "#4285F4"
    And the first result opens "https://www.google.com/search?q=a+b%26c"
    When Spark searches for "ddg privacy"
    Then the trigger badge kind is "web_duck_duck_go" with keyword "ddg" and accent "#DE5833"
    And the first result opens "https://duckduckgo.com/?q=privacy"

  Scenario: Numbat evaluates arithmetic, unit conversion, and hex and binary literals
    When Spark searches for "2+2"
    Then a calculator result contains "4"
    When Spark searches for "10 km to miles"
    Then a calculator result contains "mi"
    When Spark searches for "0x10"
    Then a calculator result contains "16"
    When Spark searches for "0b1010"
    Then a calculator result contains "10"

  Scenario: Unmatched text falls back to web search
    When Spark searches for "§"
    Then a Google fallback encodes "%C2%A7"

  Scenario: Disabling web search or the calculator removes their results
    When Spark disables plugin "web-search"
    And Spark searches for "gg rust"
    Then the trigger badge is absent
    And no result opens a url containing "google.com/search"
    When Spark disables plugin "calculator"
    And Spark searches for "2+2"
    Then no result has kind "calculator"
