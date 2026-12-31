"""Thin steps for hotkeys, empty-state ranking, and activation latching."""

from __future__ import annotations

from behave import then, when


@when("Spark reads hotkey status")
def step_read_hotkey(context) -> None:
    context.cli_driver.read_hotkeys()


@then("the default hotkey is Alt+Space with the platform clipboard hotkey enabled")
def step_default_hotkey(context) -> None:
    context.cli_driver.require_default_hotkey()


@when('Spark sets the hotkey to {string}')
def step_set_hotkey(context, shortcut: str) -> None:
    context.cli_driver.set_hotkey(shortcut)


@when('Spark sets plugin {string} hotkey to {string} enabled')
def step_set_plugin_hotkey(context, plugin_id: str, shortcut: str) -> None:
    context.cli_driver.set_plugin_hotkey(plugin_id, shortcut, enabled=True)


@then('the active hotkey is {string} and onboarding is finished')
def step_hotkey_finished(context, shortcut: str) -> None:
    context.cli_driver.require_active_hotkey(shortcut, onboarding=False)


@then('plugin {string} hotkey is {string} and enabled')
def step_plugin_hotkey(context, plugin_id: str, shortcut: str) -> None:
    context.cli_driver.require_plugin_hotkey(plugin_id, shortcut, enabled=True)


@when('Spark searches the focused empty state from {string}')
def step_focused(context, app_name: str) -> None:
    context.cli_driver.search("", focused=True, frontmost_app=app_name)


@when("Spark searches the unfocused empty state")
def step_unfocused(context) -> None:
    context.cli_driver.search("")


@then('row {int} is {string} with badge {string}')
def step_row_badge(context, index: int, title: str, badge: str) -> None:
    context.cli_driver.require_row(index, title, badge)


@then('row {int} is {string}')
def step_row(context, index: int, title: str) -> None:
    context.cli_driver.require_row(index, title)


@then('the status hint is {string}')
def step_hint(context, hint: str) -> None:
    context.cli_driver.require_status_hint(hint)


@then("the status hint counts the quick actions")
def step_quick(context) -> None:
    context.cli_driver.require_quick_action_hint()


@when('Spark latches the last result for query {string}')
def step_latch(context, query: str) -> None:
    context.cli_driver.latch_last(query)


@then("the first result is the latched choice")
def step_latched(context) -> None:
    context.cli_driver.require_latched_first()


@when('Spark inspects spotlight fixture {string}')
def step_inspect(context, name: str) -> None:
    context.cli_driver.inspect_fixture(name)


@then('spotlight enabled is {string} and input source conflict is {string}')
def step_spotlight(context, enabled: str, conflict: str) -> None:
    context.cli_driver.require_spotlight(enabled=enabled == "true", conflict=conflict == "true")
