"""Thin steps for core web-search and calculator scenarios."""

from __future__ import annotations

from behave import then, when


@when("Spark searches for {string}")
def step_search(context, query: str) -> None:
    context.cli_driver.search(query)


@then("the trigger badge kind is {string} with keyword {string} and accent {string}")
def step_trigger(context, kind: str, keyword: str, accent: str) -> None:
    context.cli_driver.require_trigger(kind=kind, keyword=keyword, accent=accent)


@then("the trigger badge is absent")
def step_badge_absent(context) -> None:
    context.cli_driver.require_badge_absent()


@then("the first result opens {string}")
def step_first_url(context, url: str) -> None:
    context.cli_driver.require_first_open_url(url)


@then("a calculator result contains {string}")
def step_calculator(context, text: str) -> None:
    context.cli_driver.require_calculator_contains(text)


@then("no result has kind {string}")
def step_no_kind(context, kind: str) -> None:
    context.cli_driver.require_no_kind(kind)


@then("no result opens a url containing {string}")
def step_no_url(context, snippet: str) -> None:
    context.cli_driver.require_no_url_containing(snippet)


@then("a Google fallback encodes {string}")
def step_fallback(context, encoded: str) -> None:
    context.cli_driver.require_google_fallback(encoded)


@when("Spark disables plugin {string}")
def step_disable(context, plugin_id: str) -> None:
    context.cli_driver.disable_plugin(plugin_id)
