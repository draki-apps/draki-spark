"""Thin steps for built-in plugins and WASM components."""

from __future__ import annotations

from behave import then, when


@then("the first result title is {string} with badge {string}")
def step_title_badge(context, title: str, badge: str) -> None:
    context.cli_driver.require_first_title(title, badge=badge)


@then("the first result title is {string}")
def step_title(context, title: str) -> None:
    context.cli_driver.require_first_title(title)


@then("the first result title contains {string} and {string}")
def step_contains(context, first: str, second: str) -> None:
    context.cli_driver.require_first_title_contains(first, second)


@then("the first result opens a url containing {string}")
def step_url_contains(context, snippet: str) -> None:
    context.cli_driver.require_first_url_contains(snippet)


@when("Spark executes plugin {string} action {string} with payload {string}")
def step_execute(context, plugin_id: str, action_id: str, payload: str) -> None:
    context.cli_driver.execute(plugin_id, action_id, payload)


@then("the action toast is {string}")
def step_toast(context, toast: str) -> None:
    context.cli_driver.require_toast(toast)


@then("a result titled {string} copies {string}")
def step_copy(context, title: str, text: str) -> None:
    context.cli_driver.require_titled_copy(title, text)


@then("a devtools result copies a uuid")
def step_uuid(context) -> None:
    context.cli_driver.require_uuid_copy()


@then("a result titled {string} opens a url containing {string}")
def step_titled_url(context, title: str, snippet: str) -> None:
    context.cli_driver.require_titled_open_url_contains(title, snippet)


@then("a result titled {string} executes plugin {string} action {string} payload {string}")
def step_executes(context, title: str, plugin_id: str, action_id: str, payload: str) -> None:
    context.cli_driver.require_plugin_action(title, plugin_id, action_id, payload)


@then("the Dark Mode control is available on macOS")
def step_dark_mode_control(context) -> None:
    context.cli_driver.require_dark_mode_control_on_macos()


@then("the Date snippet is expanded")
def step_date_snippet(context) -> None:
    context.cli_driver.require_date_snippet()


@then("the action copies a calendar date")
def step_action_date(context) -> None:
    context.cli_driver.require_action_date()


@then("no result id starts with {string}")
def step_no_prefix(context, prefix: str) -> None:
    context.cli_driver.require_no_id_prefix(prefix)


@then("config file {string} does not exist")
def step_no_config(context, relative: str) -> None:
    context.cli_driver.require_absent(relative, config_dir=True)


@then("data file {string} does not exist")
def step_no_data(context, relative: str) -> None:
    context.cli_driver.require_absent(relative, config_dir=False)
